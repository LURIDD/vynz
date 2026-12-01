// Vynz Hesap (Google / Discord Login), Bulut Yedekleme (Cloudflare Workers + D1),
// Yerel Yedek ve Anonim Kurulum Sayacı.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::paths;

const API_BASE: &str = "https://vynz.lurid.workers.dev";
const MAX_HISTORY_LINES: usize = 500;
const MAX_BACKUP_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub token: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub last_sync: u64,
}

impl Account {
    pub fn display_label(&self) -> String {
        let prov = match self.provider.as_str() {
            "discord" => "Discord",
            "google" => "Google",
            _ => "Vynz",
        };
        if self.name.is_empty() {
            prov.to_string()
        } else {
            format!("{} ({prov})", self.name)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupBundle {
    pub version: u32,
    pub exported_at: u64,
    #[serde(default)]
    pub library: Option<serde_json::Value>,
    #[serde(default)]
    pub likes: Option<serde_json::Value>,
    #[serde(default)]
    pub dislikes: Option<serde_json::Value>,
    #[serde(default)]
    pub boosts: Option<serde_json::Value>,
    #[serde(default)]
    pub lyric_offsets: Option<serde_json::Value>,
    #[serde(default)]
    pub settings: Option<serde_json::Value>,
    #[serde(default)]
    pub history_tail: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RestoreSummary {
    pub playlists: usize,
    pub likes: usize,
    pub has_settings: bool,
}

#[derive(Clone, Debug)]
pub struct AccountStatus {
    pub has_backup: bool,
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn account_path() -> PathBuf {
    paths::data_dir().join("sync-account.json")
}

fn install_id_path() -> PathBuf {
    paths::data_dir().join("install-id")
}

fn last_ping_path() -> PathBuf {
    paths::cache_dir().join("last-ping")
}

fn api_base() -> String {
    std::env::var("VYNZ_API_BASE").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| API_BASE.to_string())
}

pub fn login_url(provider: &str) -> String {
    format!("{}/auth/{provider}", api_base().trim_end_matches('/'))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn write_atomic(path: &Path, bytes: &[u8], secret: bool) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    let _ = secret;
    std::fs::rename(tmp, path)
}

pub fn load_account() -> Option<Account> {
    let raw = std::fs::read(account_path()).ok()?;
    let acc: Account = serde_json::from_slice(&raw).ok()?;
    (!acc.token.trim().is_empty()).then_some(acc)
}

pub fn save_account(acc: &Account) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(acc).map_err(|e| e.to_string())?;
    write_atomic(&account_path(), &bytes, true).map_err(|e| format!("hesap kaydedilemedi: {e}"))
}

pub fn clear_account() {
    let _ = std::fs::remove_file(account_path());
}

fn read_json_opt(path: &Path) -> Option<serde_json::Value> {
    let raw = std::fs::read(path).ok()?;
    serde_json::from_slice(&raw).ok()
}

/// Tüm yerel kullanıcı verilerini (listeler, beğeniler, zevkler, ayarlar, son geçmiş) tek pakette toplar.
pub fn build_bundle() -> BackupBundle {
    let data = paths::data_dir();
    let cfg = paths::config_dir();
    let history_tail = std::fs::read_to_string(data.join("history.jsonl"))
        .ok()
        .map(|s| {
            let lines: Vec<String> = s.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
            let skip = lines.len().saturating_sub(MAX_HISTORY_LINES);
            lines.into_iter().skip(skip).collect()
        })
        .unwrap_or_default();
    BackupBundle {
        version: 1,
        exported_at: now_unix(),
        library: read_json_opt(&data.join("library.json")),
        likes: read_json_opt(&data.join("likes.json")),
        dislikes: read_json_opt(&data.join("dislikes.json")),
        boosts: read_json_opt(&data.join("boosts.json")),
        lyric_offsets: read_json_opt(&data.join("lyric-offsets.json")),
        settings: read_json_opt(&cfg.join("settings.json")),
        history_tail,
    }
}

/// Yedek paketini yerel diske atomik olarak geri yükler.
pub fn apply_bundle(b: &BackupBundle) -> Result<RestoreSummary, String> {
    let data = paths::data_dir();
    let cfg = paths::config_dir();
    let mut sum = RestoreSummary::default();
    if let Some(lib) = &b.library {
        if let Some(arr) = lib.as_array() {
            sum.playlists = arr.len();
        }
        let bytes = serde_json::to_vec_pretty(lib).map_err(|e| e.to_string())?;
        write_atomic(&data.join("library.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(likes) = &b.likes {
        if let Some(arr) = likes.as_array() {
            sum.likes = arr.len();
        } else if let Some(obj) = likes.as_object() {
            sum.likes = obj.len();
        }
        let bytes = serde_json::to_vec_pretty(likes).map_err(|e| e.to_string())?;
        write_atomic(&data.join("likes.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(dislikes) = &b.dislikes {
        let bytes = serde_json::to_vec_pretty(dislikes).map_err(|e| e.to_string())?;
        write_atomic(&data.join("dislikes.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(boosts) = &b.boosts {
        let bytes = serde_json::to_vec_pretty(boosts).map_err(|e| e.to_string())?;
        write_atomic(&data.join("boosts.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(offsets) = &b.lyric_offsets {
        let bytes = serde_json::to_vec_pretty(offsets).map_err(|e| e.to_string())?;
        write_atomic(&data.join("lyric-offsets.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(settings) = &b.settings {
        sum.has_settings = true;
        let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        write_atomic(&cfg.join("settings.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if !b.history_tail.is_empty() {
        let mut body = b.history_tail.join("\n");
        body.push('\n');
        write_atomic(&data.join("history.jsonl"), body.as_bytes(), false).map_err(|e| e.to_string())?;
    }
    Ok(sum)
}

/// Yerel dosyaya tek tıkla yedek al.
pub fn export_to_file(path: &Path) -> Result<usize, String> {
    let b = build_bundle();
    let bytes = serde_json::to_vec_pretty(&b).map_err(|e| e.to_string())?;
    write_atomic(path, &bytes, false).map_err(|e| format!("yedek yazılamadı: {e}"))?;
    Ok(bytes.len())
}

/// Yerel yedek dosyasından geri yükle.
pub fn import_from_file(path: &Path) -> Result<RestoreSummary, String> {
    let raw = std::fs::read(path).map_err(|e| format!("yedek okunamadı: {e}"))?;
    let b: BackupBundle = serde_json::from_slice(&raw).map_err(|e| format!("geçersiz yedek dosyası: {e}"))?;
    apply_bundle(&b)
}

pub fn check_me(token: &str) -> Result<AccountStatus, String> {
    let url = format!("{}/api/account/me", api_base().trim_end_matches('/'));
    let mut resp = agent()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("bulut erişilemedi: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("oturum geçersiz (HTTP {})", resp.status().as_u16()));
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(AccountStatus {
        has_backup: v["has_backup"].as_bool().unwrap_or(false),
    })
}

/// Mevcut yerel verileri buluta yedekler.
pub fn push(token: &str) -> Result<u64, String> {
    let bundle = build_bundle();
    let payload = serde_json::to_vec(&bundle).map_err(|e| e.to_string())?;
    if payload.len() > MAX_BACKUP_BYTES {
        return Err("yedek boyutu 2 MB sınırını aşıyor".into());
    }
    let url = format!("{}/api/account/backup", api_base().trim_end_matches('/'));
    let mut resp = agent()
        .put(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .send(payload)
        .map_err(|e| format!("yedek yüklenemedi: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        return Err(format!("bulut yedeği reddedildi (HTTP {status}): {body}"));
    }
    let ts = now_unix();
    if let Some(mut acc) = load_account() {
        acc.last_sync = ts;
        let _ = save_account(&acc);
    }
    Ok(ts)
}

/// Buluttaki yedeği indirir ve yerel kütüphaneye geri yükler.
pub fn pull(token: &str) -> Result<RestoreSummary, String> {
    let url = format!("{}/api/account/backup", api_base().trim_end_matches('/'));
    let mut resp = agent()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("bulut yedeği alınamadı: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().with_config().limit(MAX_BACKUP_BYTES as u64 + 65536).read_to_string().map_err(|e| e.to_string())?;
    if status == 404 {
        return Err("bu hesapta henüz bulut yedeği yok".into());
    }
    if status == 401 {
        return Err("oturum süresi dolmuş, yeniden giriş yap".into());
    }
    if status != 200 {
        return Err(format!("bulut hatası (HTTP {status})"));
    }
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let payload = v.get("payload").ok_or("yedek verisi boş")?;
    let bundle: BackupBundle = serde_json::from_value(payload.clone()).map_err(|e| format!("bozuk yedek: {e}"))?;
    apply_bundle(&bundle)
}

fn ensure_install_hash() -> String {
    let p = install_id_path();
    let raw = std::fs::read_to_string(&p).ok().map(|s| s.trim().to_string()).filter(|s| s.len() >= 16).unwrap_or_else(|| {
        let mut h = Sha256::new();
        h.update(now_unix().to_le_bytes());
        h.update(std::process::id().to_le_bytes());
        if let Ok(d) = std::env::current_exe() {
            h.update(d.to_string_lossy().as_bytes());
        }
        let id = format!("{:x}", h.finalize());
        let _ = write_atomic(&p, id.as_bytes(), false);
        id
    });
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    format!("{:x}", h.finalize())
}

/// Günde en fazla bir kez anonim sürüm/OS sayacı gönderir (kişisel veri veya müzik bilgisi yok).
pub fn ping_once_daily(enabled: bool) {
    if !enabled {
        return;
    }
    let now = now_unix();
    if let Ok(raw) = std::fs::read_to_string(last_ping_path()) {
        if let Ok(last) = raw.trim().parse::<u64>() {
            if now.saturating_sub(last) < 20 * 3600 {
                return;
            }
        }
    }
    std::thread::spawn(move || {
        let id_hash = ensure_install_hash();
        let url = format!("{}/api/ping", api_base().trim_end_matches('/'));
        let body = serde_json::json!({
            "id": id_hash,
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
        });
        if let Ok(resp) = agent().post(&url).header("Content-Type", "application/json").send(body.to_string()) {
            if resp.status().as_u16() == 200 {
                let _ = write_atomic(&last_ping_path(), now.to_string().as_bytes(), false);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_display_formats_provider() {
        let a = Account { token: "vynz_123".into(), provider: "discord".into(), name: "LURID".into(), last_sync: 0 };
        assert_eq!(a.display_label(), "LURID (Discord)");
        assert!(login_url("discord").ends_with("/auth/discord"));
        assert!(login_url("google").ends_with("/auth/google"));
    }
}
