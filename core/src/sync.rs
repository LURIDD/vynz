// Vynz Hesap bulut yedeği (vynz.space, Cloudflare Workers + D1): ağ istekleri, paket türleri ve
// cihazlar arası beğeni birleştirmesi. Dosya yolları ve yerel biçim platformda kalır
// (masaüstü src/sync.rs, Android Library.kt).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::listens::{merge_history, merge_stats, StatsMonthly, MAX_HISTORY_TAIL};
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

/// Aynı adlı listelere " (2)", " (3)" ekler; değiştiyse true. Bulut senkronu listeleri adla
/// eşleştirir: aynı adlı iki liste birbirinin üzerine yazılmasın. Masaüstündeki
/// `library::unique_names` ile aynı kural: ilk geçen ad kalır, sonrakiler ilk boş " (n)"yi alır.
pub fn unique_names(lists: &mut [Playlist]) -> bool {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut changed = false;
    for i in 0..lists.len() {
        if seen.insert(lists[i].name.clone()) {
            continue;
        }
        let base = lists[i].name.clone();
        let mut n = 2;
        let name = loop {
            let cand = format!("{base} ({n})");
            if !seen.contains(&cand) && !lists.iter().any(|p| p.name == cand) {
                break cand;
            }
            n += 1;
        };
        seen.insert(name.clone());
        lists[i].name = name;
        changed = true;
    }
    changed
}

impl Playlist {
    pub fn keys(&self) -> Vec<String> {
        self.tracks.iter().map(TrackInfo::key).collect()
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

/// Listelerin ortak tabanı: liste adı → son eşitlemedeki şarkı anahtarları.
pub type LibraryBase = HashMap<String, Vec<String>>;

pub fn library_base(lists: &[Playlist]) -> LibraryBase {
    lists.iter().map(|p| (p.name.clone(), p.keys())).collect()
}

/// Üç yönlü liste birleştirmesi (ad anahtar). Bir tarafta yeni liste eklenir, bir tarafta
/// silinen (tabanda olup o tarafta olmayan) düşer. İki tarafta da olan listede yalnız bir taraf
/// değiştiyse o taraf alınır; ikisi de değiştiyse şarkılar `merge_likes` gibi birleşir.
/// Sıra: buluttaki sıra, sonra yerelde yeni olanlar.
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
                let tracks = match b {
                    Some(bk) if *bk == lk => r.tracks.clone(),
                    Some(bk) if *bk == rk => l.tracks.clone(),
                    Some(bk) => merge_tracks(bk, &l.tracks, &r.tracks, false),
                    None => merge_tracks(&[], &l.tracks, &r.tracks, false),
                };
                out.push(Playlist { tracks, ..r.clone() });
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

/// Bir cihazın eşitleme sonucu.
#[derive(Clone, Debug)]
pub struct DeviceSync {
    /// Birleşmiş beğeniler: yerel kayıt bununla değiştirilir.
    pub likes: Vec<TrackInfo>,
    /// Beğenilerin bir sonraki ortak tabanı.
    pub likes_base: Vec<String>,
    /// Birleşmiş listeler.
    pub library: Vec<Playlist>,
    pub library_base: LibraryBase,
    /// Birleşmiş dinleme geçmişi (eskiden yeniye, en çok `history_max` satır).
    pub history: Vec<String>,
    /// Birleşmiş aylık özetler (bütün cihazlar).
    pub stats: StatsMonthly,
    /// Buluttaki yedek (yoksa `None`): kapaklar ve öteki alanlar buradan okunur.
    pub bundle: Option<BackupBundle>,
    /// Yükleme sıklık sınırına takıldıysa kaç saniye sonra yeniden denenebilir.
    pub retry_after: Option<u64>,
}

/// Beğenileri, listeleri, dinleme geçmişini ve aylık özetleri bulutla iki yönlü eşitler.
/// Değişen varsa yalnız bu alanlar güncellenip yüklenir; ayarlar ve kapaklar olduğu gibi kalır.
/// `remote_bundle`: önceden indirilmiş bulut yedeği. `history_max`: yerelde tutulacak satır.
#[allow(clippy::too_many_arguments)]
pub fn sync_device(
    token: &str,
    likes_base: &[String],
    local_likes: &[TrackInfo],
    lib_base: &LibraryBase,
    local_lib: &[Playlist],
    local_history: &[String],
    local_stats: &StatsMonthly,
    history_max: usize,
    remote_bundle: Option<BackupBundle>,
) -> Result<DeviceSync, String> {
    let remote_likes = remote_bundle.as_ref().map(bundle_likes).unwrap_or_default();
    let remote_lib = remote_bundle.as_ref().map(bundle_library).unwrap_or_default();
    let likes = merge_likes(likes_base, local_likes, &remote_likes);
    let library = merge_library(lib_base, local_lib, &remote_lib);
    let likes_keys: Vec<String> = likes.iter().map(TrackInfo::key).collect();
    let remote_likes_keys: Vec<String> = remote_likes.iter().map(TrackInfo::key).collect();
    let same_lib = serde_json::to_value(&library).ok() == serde_json::to_value(&remote_lib).ok();
    let remote_tail = remote_bundle.as_ref().map(|b| b.history_tail.clone()).unwrap_or_default();
    let remote_stats = remote_bundle.as_ref().and_then(|b| b.stats_monthly.clone()).unwrap_or_default();
    let history = merge_history(local_history, &remote_tail, history_max.max(MAX_HISTORY_TAIL));
    let tail = merge_history(&history, &[], MAX_HISTORY_TAIL);
    let stats = merge_stats(local_stats, &remote_stats);
    let same_history = tail == remote_tail;
    let same_stats = stats == remote_stats || (stats.is_empty() && remote_bundle.as_ref().is_some_and(|b| b.stats_monthly.is_none()));
    if likes_keys == remote_likes_keys && same_lib && same_history && same_stats {
        let library_base = library_base(&library);
        return Ok(DeviceSync { likes, likes_base: likes_keys, library, library_base, history, stats, bundle: remote_bundle, retry_after: None });
    }
    let mut bundle = remote_bundle.clone().unwrap_or(BackupBundle { version: 1, ..Default::default() });
    bundle.likes = Some(serde_json::to_value(&likes).map_err(|e| e.to_string())?);
    bundle.library = Some(serde_json::to_value(&library).map_err(|e| e.to_string())?);
    bundle.history_tail = tail;
    if !stats.is_empty() {
        bundle.stats_monthly = Some(stats.clone());
    }
    bundle.exported_at = now_unix();
    match upload(token, &bundle, 0)? {
        Upload::Ok => {
            let library_base = library_base(&library);
            Ok(DeviceSync { likes, likes_base: likes_keys, library, library_base, history, stats, bundle: Some(bundle), retry_after: None })
        }
        // Yüklenemedi: tabanlar buluttaki hâl kalır, yerel değişiklikler bir sonraki denemede gider.
        Upload::RateLimited { retry_after } => Ok(DeviceSync {
            likes,
            likes_base: remote_likes_keys,
            library,
            library_base: library_base(&remote_lib),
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
    fn playlist_keeps_unknown_fields() {
        let v = serde_json::json!({"name": "x", "tracks": [], "image": "a.jpg", "yeni": 7});
        let p: Playlist = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), serde_json::json!({"name": "x", "origin": "", "tracks": [], "image": "a.jpg", "yeni": 7}));
    }
}
