// Platformdan bağımsız uygulama klasörleri (Linux'ta XDG, Windows'ta AppData).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn write_atomic_impl(path: &Path, bytes: &[u8], secret: bool) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(".{file_name}.{}-{seq}.tmp", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    let _ = secret;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Dosyayı yarım bırakmadan yazar (geçici dosya + atomik rename).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_impl(path, bytes, false)
}

/// Hassas dosyayı (`0o600`) yarım bırakmadan atomik yazar.
pub fn write_atomic_secret(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_impl(path, bytes, true)
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

/// Yapılandırma klasörü: Linux'ta `$XDG_CONFIG_HOME/vynz` (~/.config/vynz), Windows'ta `%APPDATA%\vynz`.
pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home_dir().join(".config")).join("vynz")
}

/// Kalıcı veri klasörü: Linux'ta `$XDG_DATA_HOME/vynz` (~/.local/share/vynz), Windows'ta `%LOCALAPPDATA%\vynz`.
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| home_dir().join(".local/share")).join("vynz")
}

/// Önbellek klasörü: Linux'ta `$XDG_CACHE_HOME/vynz` (~/.cache/vynz), Windows'ta `%LOCALAPPDATA%\vynz`.
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(|| home_dir().join(".cache")).join("vynz")
}

/// Başındaki `~/` (veya Windows'ta `~\`) önekini kullanıcı ana klasörüne açar.
pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        home_dir().join(rest)
    } else {
        PathBuf::from(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirs_end_with_vynz() {
        assert_eq!(config_dir().file_name().and_then(|s| s.to_str()), Some("vynz"));
        assert_eq!(data_dir().file_name().and_then(|s| s.to_str()), Some("vynz"));
        assert_eq!(cache_dir().file_name().and_then(|s| s.to_str()), Some("vynz"));
    }

    #[test]
    fn expand_tilde_works() {
        let p = expand_tilde("~/Muzik/liste.csv");
        assert!(p.ends_with("Muzik/liste.csv"));
        assert!(!p.to_string_lossy().starts_with("~/"));
        assert_eq!(expand_tilde("/tmp/a.json"), PathBuf::from("/tmp/a.json"));
    }

    #[test]
    fn write_atomic_replaces_without_leaving_tmp() {
        let dir = std::env::temp_dir().join(format!("vynz-atomic-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("data.json");
        write_atomic(&p, b"first").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"first");
        write_atomic(&p, b"second").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"second");
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
