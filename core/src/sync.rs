// Vynz Hesap bulut yedeği (vynz.space, Cloudflare Workers + D1): ağ istekleri, paket türleri ve
// cihazlar arası beğeni birleştirmesi. Dosya yolları ve yerel biçim platformda kalır
// (masaüstü src/sync.rs, Android Library.kt).

use std::collections::{HashMap, HashSet};
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::listens::{merge_history, merge_stats, strip_src, StatsMonthly, MAX_HISTORY_TAIL};
use crate::model::{norm_artist, TrackInfo};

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
    /// Cihaz başına aylık dinleme özetleri (bkz. `listens`). Eski sürümler bu alanı tanımaz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats_monthly: Option<StatsMonthly>,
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

static API_BASE_OVERRIDE: RwLock<Option<String>> = RwLock::new(None);

/// Test amaçlı API taban adresini çalışma zamanında değiştirir (Android emülatör testi vb.).
pub fn set_api_base(url: Option<String>) {
    if let Ok(mut g) = API_BASE_OVERRIDE.write() {
        *g = url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }
}

fn api_base() -> String {
    if let Ok(g) = API_BASE_OVERRIDE.read() {
        if let Some(u) = g.as_ref() {
            return u.clone();
        }
    }
    std::env::var("VYNZ_API_BASE").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| API_BASE.to_string())
}

pub fn api(path: &str) -> String {
    format!("{}{path}", api_base().trim_end_matches('/'))
}

/// Tarayıcıda açılacak giriş adresi; giriş bitince sunucu `vynz://auth?token=…&state=<nonce>` ile döner.
/// `nonce`: bu girişe özel 32 haneli onaltılık kod.
pub fn login_url(provider: &str, nonce: &str) -> String {
    api(&format!("/auth/{provider}?app={nonce}"))
}

pub fn agent() -> ureq::Agent {
    crate::net::agent(ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build())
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

/// Paketteki "daha çok öner" şarkıları (masaüstü boosts.json: `{"tracks": [...]}`).
/// Okunamayan öğeler atlanır.
pub fn bundle_boosts(b: &BackupBundle) -> Vec<TrackInfo> {
    b.boosts
        .as_ref()
        .and_then(serde_json::Value::as_object)
        .and_then(|o| o.get("tracks"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

/// Üç yönlü "daha çok öner" (boosts) birleştirmesi (`merge_likes` ile aynı kural).
pub fn merge_boosts(base: &[String], local: &[TrackInfo], remote: &[TrackInfo]) -> Vec<TrackInfo> {
    merge_tracks(base, local, remote, true)
}

/// Liste kapaklarını birleştirir: buluttaki mevcut kapaklar korunur, yerel kapaklar üzerine yazılır.
pub fn merge_covers(remote: &HashMap<String, String>, local: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = remote.clone();
    for (k, v) in local {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// Üç yönlü beğeni birleştirmesi. `base`: iki taraf en son eşitlendiğinde ortak olan anahtarlar
/// (`TrackInfo::key`). Bir tarafta yeni eklenen korunur, bir tarafta silinen (base'de olup o
/// tarafta olmayan) iki taraftan da düşer. Sıra buluttakidir; yalnız yerelde yeni olanlar başa
/// eklenir (beğeniler en yeni önce). Yerelde değişiklik yoksa sonuç buluttakinin aynısıdır.
pub fn merge_likes(base: &[String], local: &[TrackInfo], remote: &[TrackInfo]) -> Vec<TrackInfo> {
    merge_tracks(base, local, remote, true)
}

/// `merge_likes` gibi; `new_first` yanlışsa yerelde yeni olanlar sona eklenir (liste şarkıları).
pub fn merge_tracks(base: &[String], local: &[TrackInfo], remote: &[TrackInfo], new_first: bool) -> Vec<TrackInfo> {
    let base: HashSet<&str> = base.iter().map(String::as_str).collect();
    let local_keys: HashSet<String> = local.iter().map(TrackInfo::key).collect();
    let remote_keys: HashSet<String> = remote.iter().map(TrackInfo::key).collect();
    let mut seen = HashSet::new();
    // Yerelde yeni: tabanda yok, bulutta yok.
    let fresh: Vec<TrackInfo> = local
        .iter()
        .filter(|t| {
            let k = t.key();
            !base.contains(k.as_str()) && !remote_keys.contains(&k)
        })
        .filter(|t| seen.insert(t.key()))
        .cloned()
        .collect();
    // Buluttakiler, yerelde silinenler (tabanda olup yerelde olmayan) dışında.
    let kept: Vec<TrackInfo> = remote
        .iter()
        .filter(|t| {
            let k = t.key();
            !(base.contains(k.as_str()) && !local_keys.contains(&k))
        })
        .filter(|t| seen.insert(t.key()))
        .cloned()
        .collect();
    if new_first { fresh.into_iter().chain(kept).collect() } else { kept.into_iter().chain(fresh).collect() }
}

/// Beğenilmeyen şarkılar ve sanatçılar (masaüstü dislikes.json biçimi).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Dislikes {
    #[serde(default)]
    pub tracks: Vec<TrackInfo>,
    #[serde(default)]
    pub artists: Vec<String>,
}

/// Beğenmemelerin ortak tabanı: şarkı anahtarları (`TrackInfo::key`) ve normalleştirilmiş sanatçılar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DislikesBase {
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub artists: Vec<String>,
}

impl Dislikes {
    pub fn base(&self) -> DislikesBase {
        DislikesBase {
            tracks: self.tracks.iter().map(TrackInfo::key).collect(),
            artists: self.artists.iter().map(|a| norm_artist(a)).filter(|s| !s.is_empty()).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.artists.is_empty()
    }
}

/// Paketteki beğenmemeler (masaüstü dislikes.json). Okunamayan öğeler atlanır.
pub fn bundle_dislikes(b: &BackupBundle) -> Dislikes {
    let Some(obj) = b.dislikes.as_ref().and_then(serde_json::Value::as_object) else {
        return Dislikes::default();
    };
    let tracks = obj
        .get("tracks")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default();
    let artists = obj
        .get("artists")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).filter(|s| !norm_artist(s).is_empty()).collect())
        .unwrap_or_default();
    Dislikes { tracks, artists }
}

/// Üç yönlü beğenmeme birleştirmesi. Şarkılar `TrackInfo::key` ile (`merge_likes`), sanatçılar
/// `norm_artist` ile eşleştirilir. Bir tarafta yeni eklenen korunur (başa gelir), bir tarafta
/// silinen (tabanda olup o tarafta olmayan) iki taraftan da düşer.
pub fn merge_dislikes(base: &DislikesBase, local: &Dislikes, remote: &Dislikes) -> Dislikes {
    let tracks = merge_likes(&base.tracks, &local.tracks, &remote.tracks);
    let base_artists: HashSet<String> = base.artists.iter().map(|a| norm_artist(a)).filter(|s| !s.is_empty()).collect();
    let local_keys: HashSet<String> = local.artists.iter().map(|a| norm_artist(a)).filter(|s| !s.is_empty()).collect();
    let remote_keys: HashSet<String> = remote.artists.iter().map(|a| norm_artist(a)).filter(|s| !s.is_empty()).collect();
    let mut seen = HashSet::new();
    let fresh: Vec<String> = local
        .artists
        .iter()
        .filter(|a| {
            let k = norm_artist(a);
            !k.is_empty() && !base_artists.contains(&k) && !remote_keys.contains(&k) && seen.insert(k)
        })
        .cloned()
        .collect();
    let kept: Vec<String> = remote
        .artists
        .iter()
        .filter(|a| {
            let k = norm_artist(a);
            !k.is_empty() && !(base_artists.contains(&k) && !local_keys.contains(&k)) && seen.insert(k)
        })
        .cloned()
        .collect();
    Dislikes { tracks, artists: fresh.into_iter().chain(kept).collect() }
}

/// Şarkı başına söz zamanlama kayması (`TrackInfo::key` → saniye).
pub type LyricOffsets = HashMap<String, f32>;

/// Kaymayı 0,1 sn hassasiyetine yuvarlar; sıfıra çok yakınsa (≤ 0,01) veya geçersizse `None`.
pub fn norm_lyric_offset(v: f32) -> Option<f32> {
    if !v.is_finite() {
        return None;
    }
    let r = (v * 10.0).round() / 10.0;
    (r.abs() > 0.01).then_some(r)
}

fn opt_offset_eq(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => (x - y).abs() < 0.005,
        _ => false,
    }
}

pub fn lyric_offsets_eq(a: &LyricOffsets, b: &LyricOffsets) -> bool {
    let mut keys: HashSet<&str> = HashSet::new();
    keys.extend(a.keys().map(String::as_str));
    keys.extend(b.keys().map(String::as_str));
    keys.into_iter().all(|k| {
        let av = a.get(k).copied().and_then(norm_lyric_offset);
        let bv = b.get(k).copied().and_then(norm_lyric_offset);
        opt_offset_eq(av, bv)
    })
}

/// Paketteki söz kaymaları (masaüstü lyric-offsets.json). Okunamayan ya da sıfır öğeler atlanır.
pub fn bundle_lyric_offsets(b: &BackupBundle) -> LyricOffsets {
    let Some(obj) = b.lyric_offsets.as_ref().and_then(serde_json::Value::as_object) else {
        return LyricOffsets::new();
    };
    obj.iter()
        .filter_map(|(k, v)| v.as_f64().and_then(|x| norm_lyric_offset(x as f32)).map(|x| (k.clone(), x)))
        .collect()
}

/// Üç yönlü söz kayması birleştirmesi (anahtar bazında):
/// - Yalnız bir tarafta değişen (eklenen, güncellenen ya da silinen) o tarafın hâli alınır.
/// - İki tarafta da değiştiyse yerel kazanır.
/// - Tabanda olup bir tarafta silinen (veya 0'a sıfırlanan) iki taraftan da silinir.
pub fn merge_lyric_offsets(base: &LyricOffsets, local: &LyricOffsets, remote: &LyricOffsets) -> LyricOffsets {
    let mut keys: HashSet<&str> = HashSet::new();
    keys.extend(base.keys().map(String::as_str));
    keys.extend(local.keys().map(String::as_str));
    keys.extend(remote.keys().map(String::as_str));
    let mut out = LyricOffsets::new();
    for k in keys {
        let b = base.get(k).copied().and_then(norm_lyric_offset);
        let l = local.get(k).copied().and_then(norm_lyric_offset);
        let r = remote.get(k).copied().and_then(norm_lyric_offset);
        let picked = if opt_offset_eq(l, r) {
            l
        } else if opt_offset_eq(l, b) {
            r
        } else if opt_offset_eq(r, b) {
            l
        } else {
            l
        };
        if let Some(v) = picked {
            out.insert(k.to_string(), v);
        }
    }
    out
}

/// Kayıtlı liste (masaüstü library.json öğesi). Bilinmeyen alanlar korunur.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub tracks: Vec<TrackInfo>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// `unique_names` için liste adına erişim (masaüstü ve çekirdek `Playlist` türleri ortak kullanır).
pub trait PlaylistName {
    fn playlist_name(&self) -> &str;
    fn set_playlist_name(&mut self, name: String);
}

impl PlaylistName for Playlist {
    fn playlist_name(&self) -> &str {
        &self.name
    }
    fn set_playlist_name(&mut self, name: String) {
        self.name = name;
    }
}

/// Aynı adlı listelere " (2)", " (3)" ekler; değiştiyse true. Bulut senkronu listeleri adla
/// eşleştirir: aynı adlı iki liste birbirinin üzerine yazılmasın. İlk geçen ad kalır,
/// sonrakiler ilk boş " (n)"yi alır.
pub fn unique_names<T: PlaylistName>(lists: &mut [T]) -> bool {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut changed = false;
    for i in 0..lists.len() {
        let cur = lists[i].playlist_name().to_string();
        if seen.insert(cur.clone()) {
            continue;
        }
        let mut n = 2;
        let name = loop {
            let cand = format!("{cur} ({n})");
            if !seen.contains(&cand) && !lists.iter().any(|p| p.playlist_name() == cand) {
                break cand;
            }
            n += 1;
        };
        seen.insert(name.clone());
        lists[i].set_playlist_name(name);
        changed = true;
    }
    changed
}

impl Playlist {
    pub fn keys(&self) -> Vec<String> {
        self.tracks.iter().map(TrackInfo::key).collect()
    }

    pub fn meta(&self) -> PlaylistMeta {
        PlaylistMeta {
            origin: self.origin.clone(),
            image: self.image.clone(),
            hidden: self.hidden,
        }
    }
}

/// Listenin üstveri tabanı (3 yönlü birleştirme için).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistMeta {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// Bir listenin ortak tabanı: son eşitlemedeki şarkı anahtarları ve üstverisi.
/// Eski `sync-state.json` / `cloud.json` dosyalarındaki düz `Vec<String>` biçimiyle geriye dönük uyumludur.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PlaylistBase {
    pub tracks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<PlaylistMeta>,
}

impl<'de> Deserialize<'de> for PlaylistBase {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Legacy(Vec<String>),
            Full {
                #[serde(default)]
                tracks: Vec<String>,
                #[serde(default)]
                meta: Option<PlaylistMeta>,
            },
        }
        match Repr::deserialize(deserializer)? {
            Repr::Legacy(tracks) => Ok(PlaylistBase { tracks, meta: None }),
            Repr::Full { tracks, meta } => Ok(PlaylistBase { tracks, meta }),
        }
    }
}

/// Paketteki listeler. Okunamayan öğeler atlanır.
pub fn bundle_library(b: &BackupBundle) -> Vec<Playlist> {
    b.library
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

/// Listelerin ortak tabanı: liste adı → son eşitlemedeki şarkı anahtarları ve üstveri.
pub type LibraryBase = HashMap<String, PlaylistBase>;

pub fn library_base(lists: &[Playlist]) -> LibraryBase {
    lists
        .iter()
        .map(|p| (p.name.clone(), PlaylistBase { tracks: p.keys(), meta: Some(p.meta()) }))
        .collect()
}

fn merge_str_field(base: Option<&str>, local: &str, remote: &str) -> String {
    if local == remote {
        local.to_string()
    } else if let Some(b) = base {
        if local == b {
            remote.to_string()
        } else {
            local.to_string()
        }
    } else if !local.is_empty() {
        local.to_string()
    } else {
        remote.to_string()
    }
}

fn merge_bool_field(base: Option<bool>, local: bool, remote: bool) -> bool {
    if local == remote {
        local
    } else if let Some(b) = base {
        if local == b {
            remote
        } else {
            local
        }
    } else {
        local || remote
    }
}

/// Üç yönlü liste birleştirmesi (ad anahtar). Bir tarafta yeni liste eklenir, bir tarafta
/// silinen (tabanda olup o tarafta olmayan) düşer. İki tarafta da olan listede şarkılar ve
/// üstveri (`image`, `hidden`, `origin`) ayrı ayrı 3 yönlü birleştirilir: yalnız bir taraf
/// değiştiyse o taraf alınır; ikisi de değiştiyse şarkılar `merge_tracks` ile birleşir,
/// üstveride yerel kazanır. Sıra: buluttaki sıra, sonra yerelde yeni olanlar.
pub fn merge_library(base: &LibraryBase, local: &[Playlist], remote: &[Playlist]) -> Vec<Playlist> {
    let find = |lists: &[Playlist], name: &str| lists.iter().position(|p| p.name == name);
    let mut out = Vec::new();
    for r in remote {
        let b = base.get(&r.name);
        match find(local, &r.name) {
            None if b.is_some() => {} // yerelde silinmiş
            None => out.push(r.clone()),
            Some(i) => {
                let l = &local[i];
                let (lk, rk) = (l.keys(), r.keys());
                let tracks = match b.map(|pb| &pb.tracks) {
                    Some(bk) if *bk == lk => r.tracks.clone(),
                    Some(bk) if *bk == rk => l.tracks.clone(),
                    Some(bk) => merge_tracks(bk, &l.tracks, &r.tracks, false),
                    None => merge_tracks(&[], &l.tracks, &r.tracks, false),
                };
                let bm = b.and_then(|pb| pb.meta.as_ref());
                let origin = merge_str_field(bm.map(|m| m.origin.as_str()), &l.origin, &r.origin);
                let image = merge_str_field(bm.map(|m| m.image.as_str()), &l.image, &r.image);
                let hidden = merge_bool_field(bm.map(|m| m.hidden), l.hidden, r.hidden);
                let mut extra = r.extra.clone();
                for (k, v) in &l.extra {
                    extra.entry(k.clone()).or_insert_with(|| v.clone());
                }
                out.push(Playlist { name: r.name.clone(), origin, tracks, image, hidden, extra });
            }
        }
    }
    for l in local {
        if find(remote, &l.name).is_none() && !base.contains_key(&l.name) {
            out.push(l.clone()); // yerelde yeni
        }
    }
    out
}

/// Eşitleme başlamadan hemen önce alınan yerel anlık kopya (ikinci 3 yönlü birleştirmenin tabanı).
#[derive(Clone, Debug, Default)]
pub struct LocalSnapshot {
    pub likes: Vec<String>,
    pub dislikes: DislikesBase,
    pub library: LibraryBase,
    pub lyric_offsets: LyricOffsets,
}

/// Eşitleme sonucuyla birleştirilecek anlık (güncel) yerel veri kümesi.
#[derive(Clone, Debug, Default)]
pub struct LocalData {
    pub likes: Vec<TrackInfo>,
    pub dislikes: Dislikes,
    pub library: Vec<Playlist>,
    pub lyric_offsets: LyricOffsets,
    pub history: Vec<String>,
}

impl LocalSnapshot {
    pub fn from_data(
        likes: &[TrackInfo],
        dislikes: &Dislikes,
        library: &[Playlist],
        lyric_offsets: &LyricOffsets,
    ) -> Self {
        Self {
            likes: likes.iter().map(TrackInfo::key).collect(),
            dislikes: dislikes.base(),
            library: library_base(library),
            lyric_offsets: lyric_offsets.clone(),
        }
    }
}

/// İkinci 3 yönlü birleştirme: ağ isteği sürerken yapılan yerel değişiklikleri (beğeni,
/// önerilmeyen, liste, söz kayması, yeni dinleme) koruyarak sunucuyla birleşmiş sonucu uygular.
/// Taban = eşitleme başlarken alınan anlık kopya (`snap`).
pub fn reconcile_synced(
    snap: &LocalSnapshot,
    current: &LocalData,
    synced: &LocalData,
    history_max: usize,
) -> LocalData {
    LocalData {
        likes: merge_likes(&snap.likes, &current.likes, &synced.likes),
        dislikes: merge_dislikes(&snap.dislikes, &current.dislikes, &synced.dislikes),
        library: merge_library(&snap.library, &current.library, &synced.library),
        lyric_offsets: merge_lyric_offsets(&snap.lyric_offsets, &current.lyric_offsets, &synced.lyric_offsets),
        history: merge_history(&current.history, &synced.history, history_max),
    }
}

/// Bir cihazın eşitleme sonucu.
#[derive(Clone, Debug)]
pub struct DeviceSync {
    /// Birleşmiş beğeniler: yerel kayıt bununla değiştirilir.
    pub likes: Vec<TrackInfo>,
    /// Beğenilerin bir sonraki ortak tabanı.
    pub likes_base: Vec<String>,
    /// Birleşmiş beğenmemeler: yerel kayıt bununla değiştirilir.
    pub dislikes: Dislikes,
    /// Beğenmemelerin bir sonraki ortak tabanı.
    pub dislikes_base: DislikesBase,
    /// Birleşmiş listeler.
    pub library: Vec<Playlist>,
    pub library_base: LibraryBase,
    /// Birleşmiş söz kaymaları.
    pub lyric_offsets: LyricOffsets,
    /// Söz kaymalarının bir sonraki ortak tabanı.
    pub lyric_offsets_base: LyricOffsets,
    /// Birleşmiş dinleme geçmişi (eskiden yeniye, en çok `history_max` satır).
    pub history: Vec<String>,
    /// Birleşmiş aylık özetler (bütün cihazlar).
    pub stats: StatsMonthly,
    /// Buluttaki yedek (yoksa `None`): kapaklar ve öteki alanlar buradan okunur.
    pub bundle: Option<BackupBundle>,
    /// Yükleme sıklık sınırına takıldıysa kaç saniye sonra yeniden denenebilir.
    pub retry_after: Option<u64>,
}

/// Beğenileri, beğenmemeleri, listeleri, söz kaymalarını, dinleme geçmişini ve aylık özetleri bulutla iki yönlü eşitler.
/// Değişen varsa yalnız bu alanlar güncellenip yüklenir; ayarlar ve kapaklar olduğu gibi kalır.
/// `remote_bundle`: önceden indirilmiş bulut yedeği. `history_max`: yerelde tutulacak satır.
#[allow(clippy::too_many_arguments)]
pub fn sync_device(
    token: &str,
    likes_base: &[String],
    local_likes: &[TrackInfo],
    dislikes_base: &DislikesBase,
    local_dislikes: &Dislikes,
    lib_base: &LibraryBase,
    local_lib: &[Playlist],
    lyric_offsets_base: &LyricOffsets,
    local_lyric_offsets: &LyricOffsets,
    local_history: &[String],
    local_stats: &StatsMonthly,
    history_max: usize,
    remote_bundle: Option<BackupBundle>,
) -> Result<DeviceSync, String> {
    sync_device_with(
        likes_base,
        local_likes,
        dislikes_base,
        local_dislikes,
        lib_base,
        local_lib,
        lyric_offsets_base,
        local_lyric_offsets,
        local_history,
        local_stats,
        history_max,
        remote_bundle,
        |b| upload(token, b, 0),
    )
}

#[allow(clippy::too_many_arguments)]
fn sync_device_with<F>(
    likes_base: &[String],
    local_likes: &[TrackInfo],
    dislikes_base: &DislikesBase,
    local_dislikes: &Dislikes,
    lib_base: &LibraryBase,
    local_lib: &[Playlist],
    lyric_offsets_base: &LyricOffsets,
    local_lyric_offsets: &LyricOffsets,
    local_history: &[String],
    local_stats: &StatsMonthly,
    history_max: usize,
    remote_bundle: Option<BackupBundle>,
    do_upload: F,
) -> Result<DeviceSync, String>
where
    F: FnOnce(&BackupBundle) -> Result<Upload, String>,
{
    let remote_likes = remote_bundle.as_ref().map(bundle_likes).unwrap_or_default();
    let remote_dislikes = remote_bundle.as_ref().map(bundle_dislikes).unwrap_or_default();
    let remote_lib = remote_bundle.as_ref().map(bundle_library).unwrap_or_default();
    let remote_offsets = remote_bundle.as_ref().map(bundle_lyric_offsets).unwrap_or_default();
    let likes = merge_likes(likes_base, local_likes, &remote_likes);
    let dislikes = merge_dislikes(dislikes_base, local_dislikes, &remote_dislikes);
    let library = merge_library(lib_base, local_lib, &remote_lib);
    let lyric_offsets = merge_lyric_offsets(lyric_offsets_base, local_lyric_offsets, &remote_offsets);
    let likes_keys: Vec<String> = likes.iter().map(TrackInfo::key).collect();
    let remote_likes_keys: Vec<String> = remote_likes.iter().map(TrackInfo::key).collect();
    let dislikes_keys = dislikes.base();
    let remote_dislikes_keys = remote_dislikes.base();
    let same_dislikes = dislikes_keys == remote_dislikes_keys;
    let same_lib = serde_json::to_value(&library).ok() == serde_json::to_value(&remote_lib).ok();
    let same_offsets = lyric_offsets_eq(&lyric_offsets, &remote_offsets);
    let remote_tail = remote_bundle.as_ref().map(|b| b.history_tail.clone()).unwrap_or_default();
    let remote_stats = remote_bundle.as_ref().and_then(|b| b.stats_monthly.clone()).unwrap_or_default();
    let history = merge_history(local_history, &remote_tail, history_max.max(MAX_HISTORY_TAIL));
    let tail: Vec<String> = merge_history(&history, &[], MAX_HISTORY_TAIL).iter().map(|l| strip_src(l)).collect();
    let stats = merge_stats(local_stats, &remote_stats);
    let same_history = tail == remote_tail;
    let same_stats = stats == remote_stats || (stats.is_empty() && remote_bundle.as_ref().is_some_and(|b| b.stats_monthly.is_none()));
    if likes_keys == remote_likes_keys && same_dislikes && same_lib && same_offsets && same_history && same_stats {
        let library_base = library_base(&library);
        return Ok(DeviceSync {
            likes,
            likes_base: likes_keys,
            dislikes,
            dislikes_base: dislikes_keys,
            library,
            library_base,
            lyric_offsets_base: lyric_offsets.clone(),
            lyric_offsets,
            history,
            stats,
            bundle: remote_bundle,
            retry_after: None,
        });
    }
    let mut bundle = remote_bundle.clone().unwrap_or(BackupBundle { version: 1, ..Default::default() });
    bundle.likes = Some(serde_json::to_value(&likes).map_err(|e| e.to_string())?);
    bundle.dislikes = Some(serde_json::to_value(&dislikes).map_err(|e| e.to_string())?);
    bundle.library = Some(serde_json::to_value(&library).map_err(|e| e.to_string())?);
    bundle.lyric_offsets = Some(serde_json::to_value(&lyric_offsets).map_err(|e| e.to_string())?);
    bundle.history_tail = tail;
    if !stats.is_empty() {
        bundle.stats_monthly = Some(stats.clone());
    }
    bundle.exported_at = now_unix();
    match do_upload(&bundle)? {
        Upload::Ok => {
            let library_base = library_base(&library);
            Ok(DeviceSync {
                likes,
                likes_base: likes_keys,
                dislikes,
                dislikes_base: dislikes_keys,
                library,
                library_base,
                lyric_offsets_base: lyric_offsets.clone(),
                lyric_offsets,
                history,
                stats,
                bundle: Some(bundle),
                retry_after: None,
            })
        }
        // Yüklenemedi: tabanlar buluttaki hâl kalır, yerel değişiklikler bir sonraki denemede gider.
        Upload::RateLimited { retry_after } => Ok(DeviceSync {
            likes,
            likes_base: remote_likes_keys,
            dislikes,
            dislikes_base: remote_dislikes_keys,
            library,
            library_base: library_base(&remote_lib),
            lyric_offsets,
            lyric_offsets_base: remote_offsets,
            history,
            stats,
            bundle: remote_bundle,
            retry_after: Some(retry_after),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(n: &str) -> Playlist {
        Playlist { name: n.into(), origin: String::new(), tracks: Vec::new(), image: String::new(), hidden: false, extra: Default::default() }
    }

    #[test]
    fn unique_names_suffixes_later_duplicates() {
        let mut l: Vec<Playlist> = ["A", "B", "A", "A (2)", "A", "b"].iter().map(|n| named(n)).collect();
        assert!(unique_names(&mut l));
        let names: Vec<&str> = l.iter().map(|p| p.name.as_str()).collect();
        // İlk "A" kalır; üçüncü sıradaki "A" için "A (2)" listede var, "A (3)" alır; büyük/küçük harf ayrı.
        assert_eq!(names, ["A", "B", "A (3)", "A (2)", "A (4)", "b"]);
        assert!(!unique_names(&mut l));
    }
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
        // Yalnız sıra farklıysa buluttaki sıra kalır (gereksiz yükleme olmaz).
        let m = merge_likes(&keys(&["a", "b"]), &[t("b"), t("a")], &[t("a"), t("b")]);
        assert_eq!(ids(&m), ["a", "b"]);
    }

    #[test]
    fn deletions_on_either_side_stick() {
        let base = keys(&["a", "b", "c"]);
        // Yerelde b silindi, uzakta c silindi, uzakta d eklendi, yerelde e eklendi.
        let m = merge_likes(&base, &[t("e"), t("a"), t("c")], &[t("d"), t("a"), t("b")]);
        assert_eq!(ids(&m), ["e", "d", "a"]);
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

    fn pl(name: &str, ids: &[&str]) -> Playlist {
        Playlist {
            name: name.into(),
            origin: String::new(),
            tracks: ids.iter().map(|i| t(i)).collect(),
            image: String::new(),
            hidden: false,
            extra: Default::default(),
        }
    }

    #[test]
    fn library_merge_three_way() {
        let base = library_base(&[pl("A", &["1"]), pl("B", &["1", "2"]), pl("C", &["1"])]);
        // Yerelde: A'ya 2 eklendi, C silindi, D yeni. Uzakta: B'den 2 çıktı, E yeni.
        let local = [pl("A", &["1", "2"]), pl("B", &["1", "2"]), pl("D", &["9"])];
        let remote = [pl("A", &["1"]), pl("B", &["1"]), pl("C", &["1"]), pl("E", &["5"])];
        let m = merge_library(&base, &local, &remote);
        let names: Vec<&str> = m.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "E", "D"]);
        assert_eq!(ids(&m[0].tracks), ["1", "2"]);
        assert_eq!(ids(&m[1].tracks), ["1"]);
    }

    #[test]
    fn library_merge_metadata_three_way() {
        let mut base_a = pl("A", &["1"]);
        base_a.image = "old.jpg".into();
        base_a.hidden = false;
        base_a.origin = "ytm:VL1".into();

        let mut base_b = pl("B", &["1"]);
        base_b.image = "b1.jpg".into();
        base_b.hidden = true;

        let base = library_base(&[base_a.clone(), base_b.clone()]);

        // A: yerelde image ve hidden değişti; uzakta origin değişti.
        let mut local_a = base_a.clone();
        local_a.image = "new-local.jpg".into();
        local_a.hidden = true;
        let mut remote_a = base_a.clone();
        remote_a.origin = "spotify:123".into();

        // B: uzakta hidden=false oldu, image iki tarafta da değişti (yerel kazanır).
        let mut local_b = base_b.clone();
        local_b.image = "b-local.jpg".into();
        let mut remote_b = base_b.clone();
        remote_b.image = "b-remote.jpg".into();
        remote_b.hidden = false;

        let m = merge_library(&base, &[local_a, local_b], &[remote_a, remote_b]);
        assert_eq!(m[0].image, "new-local.jpg");
        assert!(m[0].hidden);
        assert_eq!(m[0].origin, "spotify:123");

        assert_eq!(m[1].image, "b-local.jpg");
        assert!(!m[1].hidden);
    }

    #[test]
    fn library_base_legacy_format_deserializes() {
        let legacy = r#"{"A":["0-1","0-2"]}"#;
        let base: LibraryBase = serde_json::from_str(legacy).unwrap();
        assert_eq!(base["A"].tracks, vec!["0-1", "0-2"]);
        assert!(base["A"].meta.is_none());

        // Eski tabanda üstveri yokken yerelde konulan kapak korunur.
        let mut local = pl("A", &["1", "2"]);
        local.image = "local.jpg".into();
        let remote = pl("A", &["1", "2"]);
        let m = merge_library(&base, &[local], &[remote]);
        assert_eq!(m[0].image, "local.jpg");
    }

    #[test]
    fn playlist_keeps_unknown_fields() {
        let v = serde_json::json!({"name": "x", "tracks": [], "image": "a.jpg", "yeni": 7});
        let p: Playlist = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), serde_json::json!({"name": "x", "origin": "", "tracks": [], "image": "a.jpg", "yeni": 7}));
    }

    #[test]
    fn dislikes_merge_both_sides_add() {
        let local = Dislikes {
            tracks: vec![t("a"), t("b")],
            artists: vec!["Şebnem Ferah".into(), "Mor ve Ötesi".into()],
        };
        let remote = Dislikes {
            tracks: vec![t("b"), t("c")],
            artists: vec!["Sebnem Ferah".into(), "Duman".into()],
        };
        let m = merge_dislikes(&DislikesBase::default(), &local, &remote);
        assert_eq!(ids(&m.tracks), ["a", "b", "c"]);
        // "Şebnem Ferah" ve "Sebnem Ferah" aynı norm_artist ("sebnem ferah"): yinelenmez, buluttaki kalır.
        assert_eq!(m.artists, ["Mor ve Ötesi", "Sebnem Ferah", "Duman"]);
    }

    #[test]
    fn dislikes_merge_deletions_stick() {
        let base = DislikesBase {
            tracks: keys(&["a", "b", "c"]),
            artists: vec!["sebnem ferah".into(), "duman".into(), "teoman".into()],
        };
        // Yerelde: b ve "duman" silindi, e ve "Tarkan" eklendi.
        // Uzakta: c ve "teoman" silindi, d ve "Sertab" eklendi.
        let local = Dislikes {
            tracks: vec![t("e"), t("a"), t("c")],
            artists: vec!["Tarkan".into(), "Şebnem Ferah".into(), "Teoman".into()],
        };
        let remote = Dislikes {
            tracks: vec![t("d"), t("a"), t("b")],
            artists: vec!["Sertab".into(), "Sebnem Ferah".into(), "Duman".into()],
        };
        let m = merge_dislikes(&base, &local, &remote);
        assert_eq!(ids(&m.tracks), ["e", "d", "a"]);
        assert_eq!(m.artists, ["Tarkan", "Sertab", "Sebnem Ferah"]);
    }

    #[test]
    fn sync_device_dislikes_rate_limit_keeps_remote_base() {
        let remote_dislikes = Dislikes { tracks: vec![t("r1")], artists: vec!["Duman".into()] };
        let remote_bundle = BackupBundle {
            version: 1,
            dislikes: Some(serde_json::to_value(&remote_dislikes).unwrap()),
            ..Default::default()
        };
        let local_dislikes = Dislikes { tracks: vec![t("l1"), t("r1")], artists: vec!["Tarkan".into(), "Duman".into()] };
        let ds = sync_device_with(
            &[],
            &[],
            &remote_dislikes.base(),
            &local_dislikes,
            &LibraryBase::default(),
            &[],
            &LyricOffsets::new(),
            &LyricOffsets::new(),
            &[],
            &StatsMonthly::default(),
            500,
            Some(remote_bundle),
            |_| Ok(Upload::RateLimited { retry_after: 120 }),
        )
        .unwrap();
        assert_eq!(ds.retry_after, Some(120));
        // Birleşmiş sonuç yereldeki eklemeleri içerir.
        assert_eq!(ids(&ds.dislikes.tracks), ["l1", "r1"]);
        assert_eq!(ds.dislikes.artists, ["Tarkan", "Duman"]);
        // Ama 429 olduğu için taban buluttaki hâl kalır ki sonraki eşitlemede tekrar yüklensin.
        assert_eq!(ds.dislikes_base, remote_dislikes.base());
    }

    #[test]
    fn lyric_offsets_merge_three_way() {
        let base: LyricOffsets = [("0-a".into(), 0.5), ("0-b".into(), -1.0), ("0-c".into(), 1.5), ("0-d".into(), 2.0)].into();
        // Yerelde: 0-a değişmedi, 0-b silindi, 0-c +2.5 oldu, 0-d +3.0 oldu, 0-l yeni (+0.5).
        let local: LyricOffsets = [("0-a".into(), 0.5), ("0-c".into(), 2.5), ("0-d".into(), 3.0), ("0-l".into(), 0.5)].into();
        // Uzakta: 0-a -0.5 oldu, 0-b değişmedi, 0-c silindi, 0-d -2.0 oldu, 0-r yeni (-1.5).
        let remote: LyricOffsets = [("0-a".into(), -0.5), ("0-b".into(), -1.0), ("0-d".into(), -2.0), ("0-r".into(), -1.5)].into();
        let m = merge_lyric_offsets(&base, &local, &remote);
        // 0-a: yalnız uzak değişti -> -0.5
        assert_eq!(m.get("0-a"), Some(&-0.5));
        // 0-b: yerelde silindi -> silinir
        assert!(!m.contains_key("0-b"));
        // 0-c: ikisinde de değişti (yerel 2.5, uzak sildi) -> yerel kazanır (2.5)
        assert_eq!(m.get("0-c"), Some(&2.5));
        // 0-d: ikisinde de değişti -> yerel kazanır (3.0)
        assert_eq!(m.get("0-d"), Some(&3.0));
        // 0-l ve 0-r: her iki taraftan eklenenler korunur
        assert_eq!(m.get("0-l"), Some(&0.5));
        assert_eq!(m.get("0-r"), Some(&-1.5));
    }

    #[test]
    fn lyric_offsets_remote_delete_sticks() {
        let base: LyricOffsets = [("0-a".into(), 1.0)].into();
        let local: LyricOffsets = [("0-a".into(), 1.0)].into();
        let remote: LyricOffsets = LyricOffsets::new();
        let m = merge_lyric_offsets(&base, &local, &remote);
        assert!(m.is_empty());
    }

    #[test]
    fn sync_device_lyric_offsets_rate_limit_keeps_remote_base() {
        let remote_offsets: LyricOffsets = [("0-r1".into(), 1.0)].into();
        let remote_bundle = BackupBundle {
            version: 1,
            lyric_offsets: Some(serde_json::to_value(&remote_offsets).unwrap()),
            ..Default::default()
        };
        let local_offsets: LyricOffsets = [("0-r1".into(), 1.0), ("0-l1".into(), -0.5)].into();
        let ds = sync_device_with(
            &[],
            &[],
            &DislikesBase::default(),
            &Dislikes::default(),
            &LibraryBase::default(),
            &[],
            &remote_offsets,
            &local_offsets,
            &[],
            &StatsMonthly::default(),
            500,
            Some(remote_bundle),
            |_| Ok(Upload::RateLimited { retry_after: 90 }),
        )
        .unwrap();
        assert_eq!(ds.retry_after, Some(90));
        assert_eq!(ds.lyric_offsets.get("0-l1"), Some(&-0.5));
        assert_eq!(ds.lyric_offsets.get("0-r1"), Some(&1.0));
        // 429'da taban buluttaki hâl kalır.
        assert!(lyric_offsets_eq(&ds.lyric_offsets_base, &remote_offsets));
    }

    #[test]
    fn reconcile_synced_preserves_in_flight_local_edits() {
        let snap_likes = vec![t("a"), t("b")];
        let snap_dislikes = Dislikes { tracks: vec![t("d1")], artists: vec!["Eski".into()] };
        let snap_lib = vec![pl("P1", &["1"])];
        let snap_offsets: LyricOffsets = [("0-a".into(), 0.5)].into();
        let snap = LocalSnapshot::from_data(&snap_likes, &snap_dislikes, &snap_lib, &snap_offsets);

        // Ağ isteği sürerken kullanıcı yerelde: "c" beğendi, "b" beğenisini kaldırdı, "d2" dislike etti,
        // "P1" listesine "2" ekledi, "0-c" için +1.0 söz kayması yaptı ve yeni bir dinleme kaydı oluştu.
        let current = LocalData {
            likes: vec![t("c"), t("a")],
            dislikes: Dislikes { tracks: vec![t("d2"), t("d1")], artists: vec!["Eski".into()] },
            library: vec![pl("P1", &["1", "2"])],
            lyric_offsets: [("0-a".into(), 0.5), ("0-c".into(), 1.0)].into(),
            history: vec![
                r#"{"ts":100,"track":{"source":"Ytm","id":"a","title":"a","artist":"","album":"","duration":100.0,"thumb":"","url":null},"played":40.0,"device":"and-1"}"#.into(),
                r#"{"ts":200,"track":{"source":"Ytm","id":"new","title":"new","artist":"","album":"","duration":100.0,"thumb":"","url":null},"played":35.0,"device":"and-1"}"#.into(),
            ],
        };

        // Sunucudan dönen eşitleme sonucu: uzaktan "r1" beğenisi, "R" listesi, "0-r" kayması ve "pc-1" dinlemesi geldi.
        let synced = LocalData {
            likes: vec![t("r1"), t("a"), t("b")],
            dislikes: Dislikes { tracks: vec![t("d1")], artists: vec!["Eski".into(), "Uzak".into()] },
            library: vec![pl("P1", &["1"]), pl("R", &["9"])],
            lyric_offsets: [("0-a".into(), 0.5), ("0-r".into(), -0.5)].into(),
            history: vec![
                r#"{"ts":100,"track":{"source":"Ytm","id":"a","title":"a","artist":"","album":"","duration":100.0,"thumb":"","url":null},"played":40.0,"device":"and-1"}"#.into(),
                r#"{"ts":150,"track":{"source":"Ytm","id":"pc","title":"pc","artist":"","album":"","duration":100.0,"thumb":"","url":null},"played":60.0,"device":"pc-1"}"#.into(),
            ],
        };

        let m = reconcile_synced(&snap, &current, &synced, 500);
        // Beğeniler: "c" (yerel yeni) + "r1" (uzak) + "a" (ortak); "b" (yerelde silindi) düşer.
        assert_eq!(ids(&m.likes), ["c", "r1", "a"]);
        // Beğenmemeler: yerel "d2" ve uzak "Uzak" ikisi de korunur.
        assert_eq!(ids(&m.dislikes.tracks), ["d2", "d1"]);
        assert_eq!(m.dislikes.artists, ["Eski", "Uzak"]);
        // Listeler: P1'e yerel "2" eklendi, uzak "R" listesi geldi.
        let names: Vec<&str> = m.library.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["P1", "R"]);
        assert_eq!(ids(&m.library[0].tracks), ["1", "2"]);
        // Söz kaymaları: hem yerel "0-c" hem uzak "0-r" korunur.
        assert_eq!(m.lyric_offsets.get("0-c"), Some(&1.0));
        assert_eq!(m.lyric_offsets.get("0-r"), Some(&-0.5));
        // Dinleme geçmişi: hem istek sürerken eklenen ts=200 hem buluttan gelen ts=150 korunur.
        assert_eq!(m.history.len(), 3);
        assert!(m.history.iter().any(|l| l.contains("\"ts\":200")));
        assert!(m.history.iter().any(|l| l.contains("\"ts\":150")));
    }

    #[test]
    fn reconcile_synced_without_local_edits_returns_synced_as_is() {
        // İstek sürerken yerelde hiçbir şey değişmediyse sonuç sunucu yanıtıyla aynı olmalı;
        // aksi hâlde Android her eşitlemeden sonra yeniden eşitleme planlar (döngü).
        let h1 = r#"{"ts":100,"track":{"source":"Ytm","id":"a","title":"a","artist":"","album":"","duration":100.0,"thumb":"","url":null},"played":40.0,"device":"and-1"}"#.to_string();
        let h2 = r#"{"ts":150,"track":{"source":"Ytm","id":"pc","title":"pc","artist":"","album":"","duration":100.0,"thumb":"","url":null},"played":60.0,"device":"pc-1"}"#.to_string();
        let likes = vec![t("a"), t("b")];
        let dislikes = Dislikes { tracks: vec![t("d1")], artists: vec!["Eski".into()] };
        let lib = vec![pl("P1", &["1"])];
        let offs: LyricOffsets = [("0-a".into(), 0.5)].into();
        let snap = LocalSnapshot::from_data(&likes, &dislikes, &lib, &offs);
        let current = LocalData { likes, dislikes, library: lib, lyric_offsets: offs, history: vec![h1.clone()] };
        let synced = LocalData {
            likes: vec![t("r1"), t("a"), t("b")],
            dislikes: Dislikes { tracks: vec![t("d1")], artists: vec!["Eski".into(), "Uzak".into()] },
            library: vec![pl("P1", &["1", "7"]), pl("R", &["9"])],
            lyric_offsets: [("0-a".into(), 0.5), ("0-r".into(), -0.5)].into(),
            history: vec![h1, h2],
        };
        let m = reconcile_synced(&snap, &current, &synced, 500);
        assert_eq!(ids(&m.likes), ids(&synced.likes));
        assert_eq!(m.dislikes.base(), synced.dislikes.base());
        assert_eq!(serde_json::to_value(&m.library).unwrap(), serde_json::to_value(&synced.library).unwrap());
        assert!(lyric_offsets_eq(&m.lyric_offsets, &synced.lyric_offsets));
        assert_eq!(m.history, synced.history);
    }

    #[test]
    fn boosts_merge_three_way() {
        let b = BackupBundle {
            boosts: Some(serde_json::json!({"tracks": [serde_json::to_value(t("a")).unwrap(), {"bozuk": 1}]})),
            ..Default::default()
        };
        assert_eq!(ids(&bundle_boosts(&b)), ["a"]);

        // İlk eşitleme birleşim
        let m = merge_boosts(&[], &[t("a"), t("b")], &[t("b"), t("c")]);
        assert_eq!(ids(&m), ["a", "b", "c"]);

        // İki tarafta silme ve ekleme
        let base = keys(&["a", "b", "c"]);
        let m = merge_boosts(&base, &[t("e"), t("a"), t("c")], &[t("d"), t("a"), t("b")]);
        assert_eq!(ids(&m), ["e", "d", "a"]);
    }

    #[test]
    fn merge_covers_unions_and_prefers_local() {
        let remote: HashMap<String, String> = [("a.jpg".into(), "R_A".into()), ("b.jpg".into(), "R_B".into())].into();
        let local: HashMap<String, String> = [("b.jpg".into(), "L_B".into()), ("c.jpg".into(), "L_C".into())].into();
        let m = merge_covers(&remote, &local);
        assert_eq!(m.get("a.jpg").map(String::as_str), Some("R_A"));
        assert_eq!(m.get("b.jpg").map(String::as_str), Some("L_B"));
        assert_eq!(m.get("c.jpg").map(String::as_str), Some("L_C"));
    }
}
