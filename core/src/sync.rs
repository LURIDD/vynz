// Vynz Hesap bulut yedeği (vynz.space, Cloudflare Workers + D1): ağ istekleri, paket türleri ve
// cihazlar arası beğeni birleştirmesi. Dosya yolları ve yerel biçim platformda kalır
// (masaüstü src/sync.rs, Android Library.kt).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::TrackInfo;

const API_BASE: &str = "https://vynz.space";
pub const MAX_BACKUP_BYTES: usize = 2 * 1024 * 1024;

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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
    /// Özel veya aktarılmış liste kapakları (`playlist-covers/<ad>` → base64).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub playlist_covers: HashMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct AccountStatus {
    pub has_backup: bool,
    pub max_bytes: usize,
    pub allow_covers: bool,
    pub days_left: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Upload {
    Ok,
    RateLimited { retry_after: u64 },
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn api_base() -> String {
    std::env::var("VYNZ_API_BASE").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| API_BASE.to_string())
}

pub fn api(path: &str) -> String {
    format!("{}{path}", api_base().trim_end_matches('/'))
}

/// Tarayıcıda açılacak giriş adresi; giriş bitince sunucu `vynz://auth?token=…` ile döner.
pub fn login_url(provider: &str) -> String {
    api(&format!("/auth/{provider}"))
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

/// Sunucudaki oturumu sonlandırır (yerel kayıt platformda silinir).
pub fn logout_remote(token: &str) {
    let _ = agent().post(&api("/api/account/logout")).header("Authorization", &bearer(token)).send("");
}

/// Bulut hesabını ve buluttaki yedeği tamamen siler (KVKK).
pub fn delete_remote(token: &str) -> Result<(), String> {
    let resp = agent()
        .delete(&api("/api/account"))
        .header("Authorization", &bearer(token))
        .call()
        .map_err(|e| format!("bulut erişilemedi: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 && status != 401 {
        return Err(format!("hesap silinemedi (HTTP {status})"));
    }
    Ok(())
}

pub fn check_me(token: &str) -> Result<AccountStatus, String> {
    let mut resp = agent()
        .get(&api("/api/account/me"))
        .header("Authorization", &bearer(token))
        .call()
        .map_err(|e| format!("bulut erişilemedi: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("oturum geçersiz (HTTP {})", resp.status().as_u16()));
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(AccountStatus {
        has_backup: v["has_backup"].as_bool().unwrap_or(false),
        max_bytes: v["max_bytes"].as_u64().map(|n| n as usize).unwrap_or(MAX_BACKUP_BYTES),
        allow_covers: v["allow_covers"].as_bool().unwrap_or(true),
        days_left: v["days_left"].as_u64().unwrap_or(0) as u32,
    })
}

/// Paketi buluta yükler. `max_bytes` 0 ise genel sınır kullanılır.
pub fn upload(token: &str, bundle: &BackupBundle, max_bytes: usize) -> Result<Upload, String> {
    let max_bytes = if max_bytes == 0 { MAX_BACKUP_BYTES } else { max_bytes };
    let payload = serde_json::to_vec(bundle).map_err(|e| e.to_string())?;
    if payload.len() > max_bytes {
        let kb = max_bytes / 1024;
        return Err(format!("yedek boyutu bulut sınırını ({kb} KB) aşıyor"));
    }
    let mut resp = agent()
        .put(&api("/api/account/backup"))
        .header("Authorization", &bearer(token))
        .header("Content-Type", "application/json")
        .send(payload)
        .map_err(|e| format!("yedek yüklenemedi: {e}"))?;
    let status = resp.status().as_u16();
    let retry_hdr = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let body = resp.body_mut().read_to_string().unwrap_or_default();
    if status == 429 {
        let retry_after = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v["retry_after"].as_u64())
            .or(retry_hdr)
            .unwrap_or(300);
        return Ok(Upload::RateLimited { retry_after });
    }
    if status == 503 {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Some(msg) = v["message"].as_str().filter(|s| !s.is_empty()) {
                return Err(msg.to_string());
            }
        }
    }
    if status == 401 {
        return Err("oturum süresi dolmuş, yeniden giriş yap".into());
    }
    if status != 200 {
        return Err(format!("bulut yedeği reddedildi (HTTP {status}): {body}"));
    }
    Ok(Upload::Ok)
}

/// Buluttaki yedeği indirir; hesapta henüz yedek yoksa `None`.
pub fn download(token: &str) -> Result<Option<BackupBundle>, String> {
    let mut resp = agent()
        .get(&api("/api/account/backup"))
        .header("Authorization", &bearer(token))
        .call()
        .map_err(|e| format!("bulut yedeği alınamadı: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_BACKUP_BYTES as u64 + 65536)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    match status {
        404 => return Ok(None),
        401 => return Err("oturum süresi dolmuş, yeniden giriş yap".into()),
        200 => {}
        _ => return Err(format!("bulut hatası (HTTP {status})")),
    }
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let payload = v.get("payload").ok_or("yedek verisi boş")?;
    serde_json::from_value(payload.clone()).map(Some).map_err(|e| format!("bozuk yedek: {e}"))
}

pub fn b64_encode(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for c in input.chunks(3) {
        let b0 = c[0] as u32;
        let b1 = if c.len() > 1 { c[1] as u32 } else { 0 };
        let b2 = if c.len() > 2 { c[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Paketteki beğeniler (masaüstü likes.json: `TrackInfo` dizisi). Okunamayan öğeler atlanır.
pub fn bundle_likes(b: &BackupBundle) -> Vec<TrackInfo> {
    b.likes
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

/// Üç yönlü beğeni birleştirmesi. `base`: iki taraf en son eşitlendiğinde ortak olan anahtarlar
/// (`TrackInfo::key`). Bir tarafta yeni eklenen korunur, bir tarafta silinen (base'de olup o
/// tarafta olmayan) iki taraftan da düşer. Sıra: önce yereldeki sıra, sonra uzakta yeni olanlar.
pub fn merge_likes(base: &[String], local: &[TrackInfo], remote: &[TrackInfo]) -> Vec<TrackInfo> {
    let base: HashSet<&str> = base.iter().map(String::as_str).collect();
    let local_keys: HashSet<String> = local.iter().map(TrackInfo::key).collect();
    let remote_keys: HashSet<String> = remote.iter().map(TrackInfo::key).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in local {
        let k = t.key();
        // Uzakta silinmiş: ortak tabanda vardı, uzakta yok.
        if base.contains(k.as_str()) && !remote_keys.contains(&k) {
            continue;
        }
        if seen.insert(k) {
            out.push(t.clone());
        }
    }
    for t in remote {
        let k = t.key();
        // Yerelde silinmiş ya da zaten eklenmiş.
        if (base.contains(k.as_str()) && !local_keys.contains(&k)) || seen.contains(&k) {
            continue;
        }
        seen.insert(k);
        out.push(t.clone());
    }
    out
}

/// Bir cihazın eşitleme sonucu.
#[derive(Clone, Debug)]
pub struct LikesSync {
    /// Birleşmiş beğeniler: yerel kayıt bununla değiştirilir.
    pub likes: Vec<TrackInfo>,
    /// Bir sonraki eşitlemenin ortak tabanı.
    pub base: Vec<String>,
    /// Buluttaki yedek (yoksa `None`): listeler ve öteki alanlar buradan okunur.
    pub bundle: Option<BackupBundle>,
    /// Yükleme sıklık sınırına takıldıysa kaç saniye sonra yeniden denenebilir.
    pub retry_after: Option<u64>,
}

/// Beğenileri bulutla iki yönlü eşitler: yedeği indirir, beğenileri birleştirir, değiştiyse
/// yalnız beğeni alanını güncelleyip geri yükler. Öteki alanlara (listeler, ayarlar, kapaklar)
/// dokunulmaz; masaüstünün yedeği bozulmaz.
pub fn sync_likes(token: &str, base: &[String], local: &[TrackInfo]) -> Result<LikesSync, String> {
    sync_likes_with(token, base, local, download(token)?)
}

/// `sync_likes`, ama bulut yedeği önceden indirilmiş.
pub fn sync_likes_with(token: &str, base: &[String], local: &[TrackInfo], remote_bundle: Option<BackupBundle>) -> Result<LikesSync, String> {
    let remote = remote_bundle.as_ref().map(bundle_likes).unwrap_or_default();
    let merged = merge_likes(base, local, &remote);
    let merged_keys: Vec<String> = merged.iter().map(TrackInfo::key).collect();
    let remote_keys: Vec<String> = remote.iter().map(TrackInfo::key).collect();
    if merged_keys == remote_keys {
        return Ok(LikesSync { likes: merged, base: merged_keys, bundle: remote_bundle, retry_after: None });
    }
    let mut bundle = remote_bundle.clone().unwrap_or(BackupBundle { version: 1, ..Default::default() });
    bundle.likes = Some(serde_json::to_value(&merged).map_err(|e| e.to_string())?);
    bundle.exported_at = now_unix();
    match upload(token, &bundle, 0)? {
        Upload::Ok => Ok(LikesSync { likes: merged, base: merged_keys, bundle: Some(bundle), retry_after: None }),
        // Yüklenemedi: taban buluttaki hâl kalır, yerel eklemeler bir sonraki denemede gider.
        Upload::RateLimited { retry_after } => {
            Ok(LikesSync { likes: merged, base: remote_keys, bundle: remote_bundle, retry_after: Some(retry_after) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn t(id: &str) -> TrackInfo {
        TrackInfo {
            source: Source::Ytm,
            id: id.into(),
            title: id.into(),
            artist: String::new(),
            album: String::new(),
            duration: 0.0,
            thumb: String::new(),
            url: None,
        }
    }

    fn ids(v: &[TrackInfo]) -> Vec<&str> {
        v.iter().map(|t| t.id.as_str()).collect()
    }

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|id| t(id).key()).collect()
    }

    #[test]
    fn first_sync_is_union() {
        let m = merge_likes(&[], &[t("a"), t("b")], &[t("b"), t("c")]);
        assert_eq!(ids(&m), ["a", "b", "c"]);
    }

    #[test]
    fn deletions_on_either_side_stick() {
        let base = keys(&["a", "b", "c"]);
        // Yerelde b silindi, uzakta c silindi, uzakta d eklendi, yerelde e eklendi.
        let m = merge_likes(&base, &[t("e"), t("a"), t("c")], &[t("d"), t("a"), t("b")]);
        assert_eq!(ids(&m), ["e", "a", "d"]);
    }

    #[test]
    fn b64_roundtrip() {
        for s in ["", "a", "ab", "abc", "abcd", "Vynz bulut ğüş"] {
            assert_eq!(b64_decode(&b64_encode(s.as_bytes())).unwrap(), s.as_bytes());
        }
    }

    #[test]
    fn bundle_likes_skips_bad_items() {
        let b = BackupBundle {
            likes: Some(serde_json::json!([serde_json::to_value(t("a")).unwrap(), {"bozuk": 1}])),
            ..Default::default()
        };
        assert_eq!(ids(&bundle_likes(&b)), ["a"]);
    }
}
