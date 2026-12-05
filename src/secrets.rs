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
pub fn usable() -> bool {
    static USABLE: OnceLock<bool> = OnceLock::new();
    *USABLE.get_or_init(|| cfg!(any(target_os = "linux", target_os = "windows")) && lookup(crate::resolve::OAUTH_SECRET).is_ok())
}

/// Bellekten ve kasadan sil.
pub fn delete(name: &str) {
    if let Ok(mut m) = memory().lock() {
        m.insert(name.to_string(), None);
    }
    wipe(name);
}
