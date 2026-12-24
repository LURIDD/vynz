//! Sırlar (yapıştırılan YTM çerezi) işletim sistemi kasasında: Windows Kimlik Bilgisi
//! Yöneticisi, Linux'ta Secret Service (GNOME Keyring / KWallet). Diske yalnız "kasada" işareti yazılır.
//!
//! Kasa yoksa (Linux'ta Secret Service çalışmıyor) sır yalnız bu oturum için bellekte kalır.
//! Windows Kimlik Bilgisi Yöneticisi tek kayıtta ~2,5 KB tuttuğu için uzun değerler parçalanır.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const SERVICE: &str = "vynz";
/// Parça boyu (karakter); çerez başlığı ASCII, UTF-16'da bile 2,5 KB altında kalır.
const CHUNK: usize = 1000;

/// Bellek önbelleği: `Some` değer, `None` "kasada kesin yok" (her dinlemede D-Bus'a gitmemek için).
fn memory() -> &'static Mutex<HashMap<String, Option<String>>> {
    static M: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, name).map_err(|e| e.to_string())
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn store(name: &str, value: &str) -> Result<(), String> {
    let chars: Vec<char> = value.chars().collect();
    let parts: Vec<String> = chars.chunks(CHUNK).map(|c| c.iter().collect()).collect();
    for (i, part) in parts.iter().enumerate() {
        entry(&format!("{name}.{i}"))?.set_password(part).map_err(|e| e.to_string())?;
    }
    // Baş kayıt parça sayısını tutar; en son yazılır ki yarım kayıt okunmasın.
    entry(name)?.set_password(&parts.len().to_string()).map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn store(_name: &str, _value: &str) -> Result<(), String> {
    Err("bu sistemde kasa desteği yok".into())
}

/// `Ok(None)`: kasada kayıt yok. `Err`: kasa okunamadı (kilitli, servis yok…), kayıt olabilir.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn load(name: &str) -> Result<Option<String>, String> {
    let read = |n: &str| -> Result<Option<String>, String> {
        match entry(n)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    };
    let Some(head) = read(name)? else { return Ok(None) };
    let n: usize = head.trim().parse().map_err(|_| "bozuk kayıt".to_string())?;
    let mut out = String::new();
    for i in 0..n {
        out.push_str(&read(&format!("{name}.{i}"))?.ok_or("eksik parça")?);
    }
    Ok(Some(out))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn load(_name: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn wipe(name: &str) {
    let n: usize = entry(name)
        .ok()
        .and_then(|e| e.get_password().ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    if let Ok(e) = entry(name) {
        let _ = e.delete_credential();
    }
    for i in 0..n.max(8) {
        if let Ok(e) = entry(&format!("{name}.{i}")) {
            let _ = e.delete_credential();
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn wipe(_name: &str) {}

/// Sırrı kasaya yaz. Kasa yoksa `Err` döner ama değer bu oturum için bellekte kalır.
pub fn set(name: &str, value: &str) -> Result<(), String> {
    if let Ok(mut m) = memory().lock() {
        m.insert(name.to_string(), Some(value.to_string()));
    }
    store(name, value)
}

/// Önce bellekten, yoksa kasadan oku. Kasa okunamazsa `None` ama sonuç önbelleğe alınmaz
/// (sonra yeniden denenir). İlk okumayı açılışta arka planda yap: Linux'ta D-Bus çağrısıdır.
pub fn get(name: &str) -> Option<String> {
    if !usable() {
        // Kasa yok: yalnız bu oturumda belleğe konanlar (her çağrıda kasaya gidip beklemesin).
        return cached(name);
    }
    lookup(name).ok().flatten()
}

/// Yalnız bellek önbelleği (kasaya gitmez; ana iş parçacığı için).
pub fn cached(name: &str) -> Option<String> {
    memory().lock().ok().and_then(|m| m.get(name).cloned().flatten())
}

/// `Ok(None)` yalnız kasada kaydın kesin olmadığı durumda; kilitli/erişilemeyen kasa `Err`.
pub fn lookup(name: &str) -> Result<Option<String>, String> {
    if let Some(v) = memory().lock().ok().and_then(|m| m.get(name).cloned()) {
        return Ok(v);
    }
    let v = load(name)?;
    if let Ok(mut m) = memory().lock() {
        m.insert(name.to_string(), v.clone());
    }
    Ok(v)
}

/// Kasa bu sistemde çalışıyor mu (Linux'ta Secret Service ayakta mı)? Sonuç ilk okumada önbelleğe girer.
///
/// Yoklama ayrı iş parçacığında bir kez yapılır; çağıran en fazla `PROBE_WAIT` bekler. Secret Service
/// hiç yanıt vermezse (çökük/boş D-Bus oturumu) arayüz donmaz: o ana kadar kasa yok sayılır, yanıt
/// sonradan gelirse sonraki çağrılar onu kullanır.
pub fn usable() -> bool {
    use std::sync::Condvar;
    use std::time::{Duration, Instant};
    const PROBE_WAIT: Duration = Duration::from_secs(8);
    if !cfg!(any(target_os = "linux", target_os = "windows")) {
        return false;
    }
    static PROBE: OnceLock<(Mutex<Option<bool>>, Condvar, Instant)> = OnceLock::new();
    let mut first = false;
    let probe = PROBE.get_or_init(|| {
        first = true;
        (Mutex::new(None), Condvar::new(), Instant::now())
    });
    if first {
        std::thread::spawn(|| {
            let ok = lookup(crate::resolve::OAUTH_SECRET).is_ok();
            if let Some((m, c, _)) = PROBE.get() {
                if let Ok(mut g) = m.lock() {
                    *g = Some(ok);
                }
                c.notify_all();
            }
        });
    }
    let (m, c, started) = probe;
    let Ok(mut g) = m.lock() else { return false };
    while g.is_none() {
        let left = PROBE_WAIT.saturating_sub(started.elapsed());
        if left.is_zero() {
            return false;
        }
        g = match c.wait_timeout(g, left) {
            Ok((g, _)) => g,
            Err(_) => return false,
        };
    }
    g.unwrap_or(false)
}

/// Bellekten ve kasadan sil.
pub fn delete(name: &str) {
    if let Ok(mut m) = memory().lock() {
        m.insert(name.to_string(), None);
    }
    wipe(name);
}
