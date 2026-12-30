// Paylaşım bağlantıları: `vynz://` adresleri, herkese açık https bağlantıları ve sistemde
// `vynz://` işleyicisi olarak kayıt.
//
// Bağlantı biçimi (ikisi de aynı hedefi taşır):
//   vynz://track/<videoId>      https://<SHARE_BASE>/t/<videoId>
//   vynz://playlist/<listId>    https://<SHARE_BASE>/p/<listId>
//   vynz://album/<browseId>     https://<SHARE_BASE>/a/<browseId>
// https sayfası (Cloudflare Worker, `share-page/`) Vynz'i `vynz://` ile açmayı dener, olmazsa
// indirme ve YouTube Music bağlantısı gösterir.
//
// Dışarıdan gelen her bağlantı güvenilmezdir: yalnız kimlik karakterleri kabul edilir, dosya yolu
// ya da başka bir eylem yoktur. Bağlantı yalnız çalar ya da bir liste sayfası açar.

/// Paylaşım sayfasının kökü. `VYNZ_SHARE_BASE` testte geçersiz kılar.
const SHARE_BASE: &str = "https://vynz.space";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Track(String),
    Playlist(String),
    Album(String),
    Auth { token: String, provider: String, name: String, state: String },
}

pub fn base() -> String {
    std::env::var("VYNZ_SHARE_BASE")
        .ok()
        .filter(|b| b.starts_with("https://") || b.starts_with("http://127.0.0.1"))
        .unwrap_or_else(|| SHARE_BASE.to_string())
        .trim_end_matches('/')
        .to_string()
}

fn id_chars(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// YouTube video kimliği: tam 11 karakter.
pub fn valid_video(s: &str) -> bool {
    s.len() == 11 && id_chars(s)
}

/// YouTube liste kimliği (PL…, OLAK5uy_…, RD…, VL…): 10–80 karakter.
pub fn valid_playlist(s: &str) -> bool {
    (10..=80).contains(&s.len()) && id_chars(s)
}

/// YouTube Music albüm kimliği: MPREb_…
pub fn valid_album(s: &str) -> bool {
    s.starts_with("MPREb_") && (12..=64).contains(&s.len()) && id_chars(s)
}

impl Target {
    fn checked(self) -> Option<Target> {
        let ok = match &self {
            Target::Track(id) => valid_video(id),
            Target::Playlist(id) => valid_playlist(id),
            Target::Album(id) => valid_album(id),
            Target::Auth { token, provider, .. } => {
                token.starts_with("vynz_")
                    && (20..=120).contains(&token.len())
                    && id_chars(token)
                    && matches!(provider.as_str(), "google" | "discord")
            }
        };
        ok.then_some(self)
    }

    pub fn uri(&self) -> String {
        match self {
            Target::Track(id) => format!("vynz://track/{id}"),
            Target::Playlist(id) => format!("vynz://playlist/{id}"),
            Target::Album(id) => format!("vynz://album/{id}"),
            // Tarayıcının açtığı ikinci süreç bağlantıyı çalışan Vynz'e bununla iletir: kod ve ad kaybolmamalı.
            Target::Auth { token, provider, name, state } => {
                format!("vynz://auth?token={token}&provider={provider}&name={}&state={}", pct_encode(name), pct_encode(state))
            }
        }
    }

    pub fn link(&self) -> String {
        let b = base();
        match self {
            Target::Track(id) => format!("{b}/t/{id}"),
            Target::Playlist(id) => format!("{b}/p/{id}"),
            Target::Album(id) => format!("{b}/a/{id}"),
            Target::Auth { .. } => b,
        }
    }

    /// Discord embed kenar rengi (`?c=RRGGBB`) ile paylaşım bağlantısı.
    pub fn link_with_color(&self, rgb: Option<(u8, u8, u8)>) -> String {
        let base = self.link();
        match rgb {
            Some((r, g, b)) => format!("{base}?c={r:02x}{g:02x}{b:02x}"),
            None => base,
        }
    }
}

fn pct_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Sorgu dizgesinden bir değer (`v=`, `list=`).
fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let q = url.split_once('?')?.1.split('#').next()?;
    q.split('&').find_map(|kv| kv.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
}

/// `vynz://…`, paylaşım sayfası ya da YouTube / YouTube Music bağlantısından hedef.
pub fn parse(input: &str) -> Option<Target> {
    let s = input.trim();
    // Giriş bağlantısı yüzde-kodlu görünen adı da taşır (Unicode adlarda uzun olabilir).
    let limit = if s.get(..11).is_some_and(|p| p.eq_ignore_ascii_case("vynz://auth")) { 1024 } else { 400 };
    if s.len() > limit || s.chars().any(char::is_whitespace) {
        return None;
    }
    // Windows'ta tarayıcılar özel şemaya bölü ekleyebilir (`vynz://auth/?…`), büyük harf de gelebilir.
    let lower = s.get(..12).map(str::to_ascii_lowercase).unwrap_or_default();
    if lower == "vynz://auth?" || (lower == "vynz://auth/" && s[12..].starts_with('?')) {
        let token = query(s, "token")?.to_string();
        let provider = query(s, "provider").unwrap_or("").to_string();
        let name = query(s, "name").map(pct_decode).unwrap_or_default();
        let state = query(s, "state").unwrap_or("").to_string();
        return Target::Auth { token, provider, name, state }.checked();
    }
    // vynz://track/ID ya da paylaşım sayfası https://…/t/ID
    let path = if let Some(r) = s.strip_prefix("vynz://") {
        Some(r)
    } else {
        let b = base();
        s.strip_prefix(b.as_str()).and_then(|r| r.strip_prefix('/'))
    };
    if let Some(p) = path {
        let p = p.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
        let (kind, id) = p.split_once('/')?;
        let t = match kind {
            "track" | "t" => Target::Track(id.into()),
            "playlist" | "p" => Target::Playlist(id.into()),
            "album" | "a" => Target::Album(id.into()),
            _ => return None,
        };
        return t.checked();
    }
    let rest = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://"))?;
    let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    if host == "youtu.be" {
        let id = tail.split(['?', '#', '/']).next()?;
        return Target::Track(id.into()).checked();
    }
    if !matches!(host.as_str(), "music.youtube.com" | "www.youtube.com" | "youtube.com" | "m.youtube.com") {
        return None;
    }
    let route = tail.split(['?', '#']).next().unwrap_or("");
    match route.trim_end_matches('/') {
        "watch" => {
            let v = query(s, "v")?;
            Target::Track(v.into()).checked()
        }
        "playlist" => Target::Playlist(query(s, "list")?.into()).checked(),
        r => {
            if let Some(id) = r.strip_prefix("browse/") {
                return Target::Album(id.into()).checked();
            }
            if let Some(id) = r.strip_prefix("shorts/") {
                return Target::Track(id.into()).checked();
            }
            None
        }
    }
}

/// Komut satırında verilen ilk paylaşım adresi (`vynz vynz://track/…`) ve sayfanın
/// tek kullanımlık açılış kodu (`?n=…`, paylaşım sekmesinin kendini kapatması için).
pub fn from_args() -> Option<(Target, Option<String>)> {
    std::env::args().skip(1).find_map(|a| parse(&a).map(|t| (t, nonce(&a))))
}

/// Paylaşım sayfasının eklediği açılış kodu; yalnız URL-güvenli 16–64 karakter.
pub fn nonce(url: &str) -> Option<String> {
    let n = query(url.trim(), "n")?;
    ((16..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| n.to_string())
}

/// Bağlantı Vynz'de açıldı: paylaşım sayfası bunu görünce sekmesini kapatır. Arka planda, sessiz.
pub fn confirm_opened(n: String) {
    std::thread::spawn(move || {
        let agent: ureq::Agent = vynz_core::net::agent(ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(8)))
            .http_status_as_error(false)
            .build());
        let _ = agent.post(&format!("{}/api/opened/{n}", base())).send_empty();
    });
}

// ---------- Pano ----------

/// Uygulama boyunca yaşayan pano nesnesi. Linux'ta pano sahibi süreçtir.
fn with_clipboard<T>(f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Result<T, String> {
    use std::sync::{Mutex, OnceLock};
    static CB: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();
    let m = CB.get_or_init(|| Mutex::new(None));
    let mut g = m.lock().map_err(|e| e.to_string())?;
    if g.is_none() {
        *g = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
    }
    f(g.as_mut().unwrap()).map_err(|e| e.to_string())
}

/// Metni panoya koy.
pub fn copy(text: &str) -> Result<(), String> {
    with_clipboard(|c| c.set_text(text.to_string()))
}

/// RGBA görseli panoya koy (B13A alıntı kartı).
pub fn copy_image(width: usize, height: usize, rgba: Vec<u8>) -> Result<(), String> {
    use std::borrow::Cow;
    let img = arboard::ImageData { width, height, bytes: Cow::Owned(rgba) };
    with_clipboard(|c| c.set_image(img))
}

/// Panodaki metni oku.
pub fn paste() -> Result<String, String> {
    with_clipboard(|c| c.get_text())
}

// ---------- Sistemde `vynz://` işleyicisi ----------

/// `vynz://` adreslerini bu kopyaya yönlendir. Yalnız kullanıcı düzeyinde (yönetici izni yok);
/// geliştirici derlemesi `VYNZ_REGISTER=1` olmadan dokunmaz. Kayıt zaten doğruysa bir şey yazmaz.
pub fn register_handler() {
    if crate::updater::is_dev_build() && std::env::var_os("VYNZ_REGISTER").is_none() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if let Err(e) = imp::register(&exe) {
        eprintln!("vynz:// kaydı: {e}");
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::Path;

    const FILE: &str = "vynz-url.desktop";

    /// Masaüstü girdisi kuralı: çift tırnak içinde " ` $ \ kaçırılır.
    fn quote(p: &str) -> String {
        let mut s = String::from("\"");
        for c in p.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                s.push('\\');
            }
            s.push(c);
        }
        s.push('"');
        // Exec içinde % özel: %% olarak yazılır.
        s.replace('%', "%%")
    }

    pub fn entry(exe: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=Vynz\nExec={} %u\nIcon=vynz\nTerminal=false\nNoDisplay=true\nMimeType=x-scheme-handler/vynz;\n",
            quote(exe)
        )
    }

    pub fn register(exe: &Path) -> Result<(), String> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
            .ok_or("ev dizini yok")?;
        let dir = data.join("applications");
        let path = dir.join(FILE);
        let want = entry(&exe.to_string_lossy());
        let same = std::fs::read_to_string(&path).is_ok_and(|c| c == want);
        let default_ok = std::process::Command::new("xdg-mime")
            .args(["query", "default", "x-scheme-handler/vynz"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == FILE);
        if same && default_ok {
            return Ok(());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(&path, want).map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("update-desktop-database").arg(&dir).status();
        match std::process::Command::new("xdg-mime").args(["default", FILE, "x-scheme-handler/vynz"]).status() {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("xdg-mime çıkış kodu {s}")),
            Err(e) => Err(format!("xdg-mime çalışmadı: {e}")),
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn get(key: &str, name: Option<&str>) -> Option<String> {
        let k = wide(key);
        let n = name.map(wide);
        let np = n.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null());
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), np, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
        if r.is_err() {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
    }

    fn set(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
        let k = wide(key);
        let n = name.map(wide);
        let np = n.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null());
        let v = wide(value);
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), np, REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32) };
        if r.is_err() {
            return Err(format!("{key}: {r:?}"));
        }
        Ok(())
    }

    pub fn register(exe: &Path) -> Result<(), String> {
        let exe = exe.to_string_lossy();
        let cmd = format!("\"{exe}\" \"%1\"");
        let root = r"Software\Classes\vynz";
        let cmd_key = format!(r"{root}\shell\open\command");
        if get(&cmd_key, None).as_deref() == Some(cmd.as_str()) {
            return Ok(());
        }
        set(root, None, "URL:Vynz")?;
        set(root, Some("URL Protocol"), "")?;
        set(&format!(r"{root}\DefaultIcon"), None, &format!("\"{exe}\",0"))?;
        set(&cmd_key, None, &cmd)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod imp {
    pub fn register(_exe: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vynz_and_share_links() {
        assert_eq!(parse("vynz://track/dQw4w9WgXcQ"), Some(Target::Track("dQw4w9WgXcQ".into())));
        assert_eq!(parse("vynz://track/dQw4w9WgXcQ/"), Some(Target::Track("dQw4w9WgXcQ".into())));
        assert_eq!(parse(&format!("{}/t/dQw4w9WgXcQ?x=1", base())), Some(Target::Track("dQw4w9WgXcQ".into())));
        assert_eq!(parse("vynz://playlist/PLabcdefghij123"), Some(Target::Playlist("PLabcdefghij123".into())));
        assert_eq!(parse("vynz://album/MPREb_abcdefgh12"), Some(Target::Album("MPREb_abcdefgh12".into())));
    }

    #[test]
    fn reads_open_nonce() {
        let u = "vynz://track/dQw4w9WgXcQ?n=AbC_dEf-1234567890xy";
        assert_eq!(parse(u), Some(Target::Track("dQw4w9WgXcQ".into())));
        assert_eq!(nonce(u).as_deref(), Some("AbC_dEf-1234567890xy"));
        assert_eq!(nonce("vynz://track/dQw4w9WgXcQ?n=short"), None);
        assert_eq!(nonce("vynz://track/dQw4w9WgXcQ?n=bad%20chars%3Cscript%3E1234"), None);
    }

    #[test]
    fn parses_auth_links_from_windows_browsers() {
        let tok = "vynz_abcdefghijklmnopqrstuvwxyz012345";
        for u in [
            format!("vynz://auth?token={tok}&provider=google"),
            format!("vynz://auth/?token={tok}&provider=discord"),
            format!("VYNZ://auth/?token={tok}&provider=google&name={}", "%C5%9F".repeat(60)),
        ] {
            assert!(matches!(parse(&u), Some(Target::Auth { .. })), "{u}");
        }
        let u = format!("vynz://auth/?token={tok}&provider=google&name=A&state=abc123");
        assert!(matches!(parse(&u), Some(Target::Auth { state, .. }) if state == "abc123"));
        // İkinci süreçten çalışan Vynz'e iletim: ad ve giriş kodu aynen geçer.
        let t = parse(&format!("vynz://auth?token={tok}&provider=discord&name=%C5%9E+%26%3D%25&state=abc123")).unwrap();
        assert!(matches!(&t, Target::Auth { name, .. } if name == "Ş &=%"));
        assert_eq!(parse(&t.uri()), Some(t));
    }

    #[test]
    fn parses_youtube_links() {
        assert_eq!(parse("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RDAMVM"), Some(Target::Track("dQw4w9WgXcQ".into())));
        assert_eq!(parse("https://youtu.be/dQw4w9WgXcQ?si=abc"), Some(Target::Track("dQw4w9WgXcQ".into())));
        assert_eq!(parse("https://www.youtube.com/playlist?list=PLabcdefghij123"), Some(Target::Playlist("PLabcdefghij123".into())));
        assert_eq!(parse("https://music.youtube.com/browse/MPREb_abcdefgh12"), Some(Target::Album("MPREb_abcdefgh12".into())));
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            "vynz://track/short",
            "vynz://track/dQw4w9WgXc;",
            "vynz://track/../../etc/passwd",
            "vynz://open/dQw4w9WgXcQ",
            "vynz://album/PLabcdefghij123",
            "https://evil.example/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com.evil.example/watch?v=dQw4w9WgXcQ",
            "vynz://track/dQw4w9WgXcQ extra",
            "file:///etc/passwd",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn link_roundtrip() {
        for t in [Target::Track("dQw4w9WgXcQ".into()), Target::Playlist("PLabcdefghij123".into()), Target::Album("MPREb_abcdefgh12".into())] {
            assert_eq!(parse(&t.link()), Some(t.clone()));
            assert_eq!(parse(&t.uri()), Some(t));
        }
    }

    /// Elle: `XDG_DATA_HOME=/tmp/x XDG_CONFIG_HOME=/tmp/y cargo test register_writes -- --ignored`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn register_writes_entry_and_default() {
        assert!(std::env::var("XDG_CONFIG_HOME").is_ok_and(|v| v.starts_with("/tmp")), "yalıtılmış XDG_CONFIG_HOME gerekli");
        imp::register(std::path::Path::new("/opt/vynz/vynz")).unwrap();
        let out = std::process::Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/vynz"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "vynz-url.desktop");
        // İkinci çağrı bir şey değiştirmez
        imp::register(std::path::Path::new("/opt/vynz/vynz")).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_quotes_exe() {
        let e = imp::entry("/opt/My $App/vynz");
        assert!(e.contains("Exec=\"/opt/My \\$App/vynz\" %u"), "{e}");
    }
}
