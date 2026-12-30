//! Ortak HTTP bağlantısı: el sıkışma paketlerinin ilk baytı ayrı TCP paketinde gider.
//!
//! GoodbyeDPI (Türkiye paketinin varsayılanı `-5 --set-ttl 5`) TLS paketini ilk baytlarından
//! (`16 03 01` / `16 03 03`) tanıyıp önüne sahte bir istek ekler ve sahtenin 5 durak sonra
//! kaybolmasını bekler. YouTube'un ses ve kapak sunucuları servis sağlayıcının içinde, daha yakında
//! olabilir: sahte istek sunucuya varır, bağlantı kopar (F13: kapak gelmez, şarkı atlanır).
//! Tarayıcılar QUIC kullandığı için etkilenmez. İlk bayt ayrı gidince paket tanınmaz.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::OnceLock;
use std::time::Duration;

use ureq::config::Config;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectProxyConnector, ConnectionDetails, Connector, NextTimeout, RustlsConnector, TcpConnector, Transport,
};
use ureq::{Agent, Error};

/// TLS el sıkışma kaydının ilk baytı.
const HANDSHAKE: u8 = 0x16;

/// Paket el sıkışma kaydıyla başlıyorsa ilk bayttan sonra bölünmeli.
fn splits(data: &[u8]) -> bool {
    data.len() > 1 && data[0] == HANDSHAKE
}

/// `data`yı yazar; el sıkışma kaydıysa ilk baytını ayrı gönderir (yuvada `TCP_NODELAY` açık olmalı).
pub fn write_split(w: &mut impl Write, data: &[u8]) -> io::Result<()> {
    if splits(data) {
        w.write_all(&data[..1])?;
        w.flush()?;
        w.write_all(&data[1..])
    } else {
        w.write_all(data)
    }
}

/// Verilen ayarlarla bağlantı havuzu. Vynz'de `ureq::get` ve `Config → Agent` yerine hep bu kullanılır.
pub fn agent(config: Config) -> Agent {
    let connector = ().chain(ConnectProxyConnector::default()).chain(TcpConnector::default()).chain(SplitConnector).chain(RustlsConnector::default());
    Agent::with_parts(config, connector, DefaultResolver::default())
}

/// Kapak ve ses dosyaları için paylaşılan havuz: bağlantı yeniden kullanılır, takılan sunucu
/// işi sonsuza dek bekletmez. Gövde sınırı yok; hız sınırlı arka plan indirmesi uzun sürebilir.
pub fn files() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        agent(
            Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_recv_response(Some(Duration::from_secs(20)))
                .build(),
        )
    })
}

// ---------------------------------------------------------------- Yerel aracı

/// mpv, Python yardımcısı ve deno kendi bağlantılarını açar; onların paketini de bölebilmek için
/// yalnız bu makineden erişilen küçük bir CONNECT aracısı. Şifre çözmez, baytları olduğu gibi taşır.
///
/// GoodbyeDPI yalnız Windows'ta olduğundan aracı da yalnız orada açılır (`VYNZ_RELAY=1` ile her
/// yerde, `VYNZ_RELAY=0` ile hiçbir yerde). Kullanıcı ortamda vekil sunucu tanımladıysa ona dokunulmaz.
pub fn relay() -> Option<&'static str> {
    static URL: OnceLock<Option<String>> = OnceLock::new();
    URL.get_or_init(|| {
        let on = match std::env::var("VYNZ_RELAY").as_deref() {
            Ok("0") => false,
            Ok("1") => true,
            _ => cfg!(windows),
        };
        let own = ["https_proxy", "HTTPS_PROXY", "http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"]
            .iter()
            .any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()));
        if !on || own {
            return None;
        }
        start_relay().inspect_err(|e| eprintln!("yerel aracı açılamadı: {e}")).ok()
    })
    .as_deref()
}

fn start_relay() -> io::Result<String> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", l.local_addr()?);
    std::thread::Builder::new().name("relay".into()).spawn(move || {
        for c in l.incoming() {
            match c {
                Ok(c) => {
                    let _ = std::thread::Builder::new().name("relay-c".into()).spawn(move || {
                        let _ = serve(c);
                    });
                }
                // Dosya tanıtıcısı bitmesi gibi geçici durumda boş dönüp işlemciyi yakma.
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    })?;
    Ok(url)
}

/// `CONNECT sunucu:443` satırından hedef; başka istek ya da kapı kabul edilmez.
fn connect_target(head: &str) -> Option<(String, u16)> {
    let mut p = head.lines().next()?.split_whitespace();
    if p.next()? != "CONNECT" {
        return None;
    }
    let (host, port) = p.next()?.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (port == "443" && !host.is_empty()).then(|| (host.to_string(), 443))
}

/// Adresleri sırayla dener: ölü bir IPv6 adresi, çalışan IPv4'ü uzun süre bekletmesin.
fn dial(host: &str, port: u16) -> io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    let mut last = io::Error::new(io::ErrorKind::NotFound, "adres yok");
    for (i, a) in addrs.iter().enumerate() {
        let wait = if i + 1 == addrs.len() { 8 } else { 2 };
        match TcpStream::connect_timeout(a, Duration::from_secs(wait)) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn serve(mut client: TcpStream) -> io::Result<()> {
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(Duration::from_secs(10)))?;
    // İstek başlığı bayt bayt okunur ki ardından gelen veri yutulmasın (başlık ~100 bayt).
    let mut head = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 8192 || client.read(&mut b)? == 0 {
            return Ok(());
        }
        head.push(b[0]);
    }
    let Some((host, port)) = connect_target(&String::from_utf8_lossy(&head)) else {
        return client.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let server = match dial(&host, port) {
        Ok(s) => s,
        Err(_) => return client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
    };
    server.set_nodelay(true)?;
    client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    // Duraklatılan şarkıda bağlantı uzun süre boş durabilir: okuma sınırı kalksın.
    client.set_read_timeout(None)?;
    let (c2, s2) = (client.try_clone()?, server.try_clone()?);
    let down = std::thread::Builder::new().name("relay-d".into()).spawn(move || pump(s2, c2))?;
    pump(client, server);
    let _ = down.join();
    Ok(())
}

/// Bir yönü taşır; bitince karşı tarafa "bitti" der. Yazma başarısızsa okuma yönü de kapanır.
fn pump(mut from: TcpStream, mut to: TcpStream) {
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) => {
                let _ = to.shutdown(Shutdown::Write);
                return;
            }
            Ok(n) => {
                if write_split(&mut to, &buf[..n]).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}

#[derive(Debug)]
struct SplitConnector;

impl<In: Transport> Connector<In> for SplitConnector {
    type Out = Split<In>;

    fn connect(&self, _: &ConnectionDetails, chained: Option<In>) -> Result<Option<Self::Out>, Error> {
        Ok(chained.map(Split))
    }
}

#[derive(Debug)]
struct Split<T>(T);

impl<T: Transport> Transport for Split<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.0.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        if !splits(&self.0.buffers().output()[..amount]) {
            return self.0.transmit_output(amount, timeout);
        }
        // Gönderim tamponu her çağrıda baştan okunur: ilk bayttan sonra kalanı başa kaydır.
        self.0.transmit_output(1, timeout)?;
        self.0.buffers().output().copy_within(1..amount, 0);
        self.0.transmit_output(amount - 1, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        self.0.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.0.is_open()
    }

    fn is_tls(&self) -> bool {
        self.0.is_tls()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Her `write` çağrısını ayrı kaydeder.
    #[derive(Default)]
    struct Rec(Vec<Vec<u8>>);
    impl Write for Rec {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.push(b.to_vec());
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn only_handshake_is_split() {
        let mut r = Rec::default();
        write_split(&mut r, &[0x16, 3, 1, 9]).unwrap();
        write_split(&mut r, &[0x17, 3, 3, 9]).unwrap();
        write_split(&mut r, &[0x16]).unwrap();
        assert_eq!(r.0, vec![vec![0x16], vec![3, 1, 9], vec![0x17, 3, 3, 9], vec![0x16]]);
    }

    /// Gerçek bir TLS isteğinde ilk paket tek bayt olmalı, kalanı bozulmadan gelmeli.
    #[test]
    fn client_hello_leaves_in_two_packets() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://localhost:{}/", l.local_addr().unwrap().port());
        let t = std::thread::spawn(move || {
            let cfg = Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(3))).build();
            agent(cfg).get(&url).call().is_err()
        });
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut head = [0u8; 1];
        s.read_exact(&mut head).unwrap();
        assert_eq!(head[0], HANDSHAKE);
        let mut rest = [0u8; 4];
        s.read_exact(&mut rest).unwrap();
        // Kayıt sürümü 03 01, uzunluk ve ardından o kadar bayt: içerik kaymamış.
        assert_eq!(rest[..2], [3, 1]);
        let len = u16::from_be_bytes([rest[2], rest[3]]) as usize;
        let mut body = vec![0u8; len];
        s.read_exact(&mut body).unwrap();
        assert_eq!(body[0], 1, "ClientHello");
        drop(s);
        assert!(t.join().unwrap());
    }

    #[test]
    fn relay_accepts_only_connect_443() {
        assert_eq!(connect_target("CONNECT a.b:443 HTTP/1.1\r\n"), Some(("a.b".into(), 443)));
        assert_eq!(connect_target("CONNECT [2a00::1]:443 HTTP/1.1"), Some(("2a00::1".into(), 443)));
        assert_eq!(connect_target("CONNECT a.b:25 HTTP/1.1"), None);
        assert_eq!(connect_target("GET http://a.b/ HTTP/1.1"), None);
        assert_eq!(connect_target(""), None);
        let url = start_relay().unwrap();
        let mut s = TcpStream::connect(url.trim_start_matches("http://")).unwrap();
        s.write_all(b"GET http://127.0.0.1/ HTTP/1.1\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 405"), "{out}");
    }

    /// İki yön de eksiksiz taşınır ve biri kapanınca öbürü de biter.
    #[test]
    fn pump_carries_all_and_closes() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let pair = || (TcpStream::connect(l.local_addr().unwrap()).unwrap(), l.accept().unwrap().0);
        let ((mut a, a2), (b, mut b2)) = (pair(), pair());
        let t = std::thread::spawn(move || pump(a2, b));
        let data: Vec<u8> = (0..200_000u32).map(|i| if i == 0 { 0x16 } else { i as u8 }).collect();
        let sent = data.clone();
        let w = std::thread::spawn(move || {
            a.write_all(&sent).unwrap();
            a.shutdown(Shutdown::Write).unwrap();
            a
        });
        let mut got = Vec::new();
        b2.read_to_end(&mut got).unwrap();
        assert!(got == data);
        t.join().unwrap();
        drop(w.join().unwrap());
    }

    /// Gerçek ağ: hem havuz hem aracı üzerinden. `cargo test -p vynz-core net:: -- --ignored`
    #[test]
    #[ignore]
    fn live_direct_and_relay() {
        let p = start_relay().unwrap();
        for h in ["https://i.ytimg.com/generate_204", "https://music.youtube.com/generate_204"] {
            assert_eq!(files().get(h).call().unwrap().status().as_u16(), 204);
            let cfg = Agent::config_builder().proxy(Some(ureq::Proxy::new(&p).unwrap())).build();
            assert_eq!(Agent::new_with_config(cfg).get(h).call().unwrap().status().as_u16(), 204);
        }
    }
}
