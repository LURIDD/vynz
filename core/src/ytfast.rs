// YouTube ses adresini yardımcı süreç olmadan, doğrudan InnerTube ile çözer.
//
// visionOS istemcisi imzasız, n-parametresiz ve PO token gerektirmeyen adresler veriyor.
// Tek şart bir visitorData: yoksa ilk yanıt LOGIN_REQUIRED döner ama içinde yenisi gelir,
// onu saklayıp yeniden deneriz. Adresler Range başlığı olmadan istenirse yavaşlatılır
// (mpv/ffmpeg ve fetcher zaten Range gönderiyor).
//
// Başarısız olursa çağıran taraf yt-dlp yardımcısına düşer.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Akış çözümleme hatası (yapılandırılmış ayrım).
/// `Display` çıktısı masaüstündeki eski hata metni biçimini korur (`"confirm your age"` vb.).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// Yaş doğrulaması gereken içerik (oturumsuz hiçbir yolla açılmaz).
    AgeRestricted(String),
    /// Video kaldırılmış, gizli, bölge kısıtlı ya da oynatılamıyor.
    Unavailable(String),
    /// Oturum / bot kontrolü (yaş doğrulaması dışındaki LOGIN_REQUIRED).
    LoginRequired(String),
    /// Geçici ağ hatası, zaman aşımı ya da HTTP 429/5xx.
    Transient(String),
    /// Diğer hatalar (geçersiz adres, uygun ses akışı yok, json, 4xx).
    Other(String),
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AgeRestricted(s)
            | Self::Unavailable(s)
            | Self::LoginRequired(s)
            | Self::Transient(s)
            | Self::Other(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for ResolveError {}

impl ResolveError {
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::Transient(_))
    }
}

/// Çözülmüş akış adresi.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Resolved {
    pub stream: String,
    /// Unix saniyesi; adres bu andan sonra geçersiz.
    pub expire: u64,
    #[serde(default)]
    pub ext: Option<String>,
    /// Bayt cinsinden boy (biliniyorsa). Android'de ilk isteğe Range eklemek için kullanılır:
    /// Range'siz istek yavaşlatılıyor (~0,26 Mbit/s), Range'li tam hız.
    #[serde(default)]
    pub content_length: Option<u64>,
}

const PLAYER_URL: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const CLIENT_NAME: &str = "VISIONOS";
const CLIENT_ID: &str = "101";
const CLIENT_VERSION: &str = "1.02";
const DEVICE_MODEL: &str = "RealityDevice17,1";
const OS_VERSION: &str = "26.5.23O471";
pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
/// visitorData bu süreden eskiyse yenilenir.
const VD_MAX_AGE: u64 = 3 * 24 * 3600;

static VISITOR: Mutex<Option<(String, u64)>> = Mutex::new(None);

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

static STATE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// visitorData'nın saklanacağı klasör (masaüstünde önbellek klasörü, Android'de uygulama
/// klasörü). Verilmezse visitorData yalnız bellekte tutulur. Yalnız ilk çağrı geçerlidir.
pub fn set_state_dir(dir: PathBuf) {
    let _ = STATE_DIR.set(dir);
}

fn vd_file() -> Option<PathBuf> {
    STATE_DIR.get().map(|d| d.join("yt-visitor.json"))
}

pub fn load_visitor() -> Option<String> {
    let mut g = VISITOR.lock().unwrap();
    if g.is_none() {
        if let Some(Ok(raw)) = vd_file().map(std::fs::read) {
            if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
                if let (Some(vd), Some(t)) = (v["vd"].as_str(), v["t"].as_u64()) {
                    *g = Some((vd.to_string(), t));
                }
            }
        }
    }
    g.as_ref().filter(|(_, t)| now().saturating_sub(*t) < VD_MAX_AGE).map(|(vd, _)| vd.clone())
}

pub fn store_visitor(vd: &str) {
    let t = now();
    *VISITOR.lock().unwrap() = Some((vd.to_string(), t));
    if let Some(f) = vd_file() {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, json!({"vd": vd, "t": t}).to_string());
    }
}

pub fn forget_visitor() {
    *VISITOR.lock().unwrap() = None;
    if let Some(f) = vd_file() {
        let _ = std::fs::remove_file(f);
    }
}

/// VYNZ_YT_FAST=0 visionOS yolunu kapatır (web yedeği ve yt-dlp yine denenir).
pub fn enabled() -> bool {
    std::env::var("VYNZ_YT_FAST").map(|v| v != "0").unwrap_or(true)
}

/// Sayfa adresinden YouTube video kimliği.
pub fn video_id(page_url: &str) -> Option<String> {
    let valid = |s: &str| s.len() == 11 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if let Some(i) = page_url.find("youtu.be/") {
        let id: String = page_url[i + 9..].chars().take(11).collect();
        return valid(&id).then_some(id);
    }
    if !page_url.contains("youtube.com/") {
        return None;
    }
    let query = page_url.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some(id) = pair.strip_prefix("v=") {
            let id: String = id.chars().take(11).collect();
            return valid(&id).then_some(id);
        }
    }
    None
}

fn agent_with_timeout(timeout: Duration) -> ureq::Agent {
    crate::net::agent(ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build())
}

fn agent() -> ureq::Agent {
    agent_with_timeout(Duration::from_secs(10))
}

fn classify_http_status(status: u16) -> ResolveError {
    let msg = format!("HTTP {status}");
    if status == 429 || (500..=599).contains(&status) {
        ResolveError::Transient(msg)
    } else {
        ResolveError::Other(msg)
    }
}

pub fn classify_playability(status: &str, reason: &str) -> ResolveError {
    let msg = format!("{status}: {reason}");
    let low = reason.to_lowercase();
    if status == "AGE_CHECK_REQUIRED"
        || low.contains("confirm your age")
        || low.contains("age-restricted")
        || low.contains("age restricted")
    {
        return ResolveError::AgeRestricted(msg);
    }
    match status {
        "LOGIN_REQUIRED" => ResolveError::LoginRequired(msg),
        "UNPLAYABLE" | "ERROR" | "CONTENT_CHECK_REQUIRED" | "LIVE_STREAM_OFFLINE" => {
            ResolveError::Unavailable(msg)
        }
        _ => ResolveError::Other(msg),
    }
}

/// Geçici hatalarda (ağ/5xx/429) en çok 2 kez yeniden dener.
const TRANSIENT_RETRY_DELAYS_MS: [u64; 2] = [300, 800];

fn retry_transient<T, F>(mut op: F, sleep: impl Fn(Duration)) -> Result<T, ResolveError>
where
    F: FnMut() -> Result<T, ResolveError>,
{
    let mut attempt = 0;
    loop {
        match op() {
            Ok(v) => return Ok(v),
            Err(e) if e.is_transient() && attempt < TRANSIENT_RETRY_DELAYS_MS.len() => {
                sleep(Duration::from_millis(TRANSIENT_RETRY_DELAYS_MS[attempt]));
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn player_request_once(agent: &ureq::Agent, id: &str, vd: Option<&str>) -> Result<Value, ResolveError> {
    let mut client = json!({
        "clientName": CLIENT_NAME,
        "clientVersion": CLIENT_VERSION,
        "deviceMake": "Apple",
        "deviceModel": DEVICE_MODEL,
        "userAgent": UA,
        "osName": "visionOS",
        "osVersion": OS_VERSION,
        "hl": "en",
        "gl": "US",
    });
    if let Some(vd) = vd {
        client["visitorData"] = vd.into();
    }
    let body = json!({
        "context": {"client": client},
        "videoId": id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let payload = body.to_string();
    let mut req = agent
        .post(PLAYER_URL)
        .header("Content-Type", "application/json")
        .header("User-Agent", UA)
        .header("Origin", "https://www.youtube.com")
        .header("X-YouTube-Client-Name", CLIENT_ID)
        .header("X-YouTube-Client-Version", CLIENT_VERSION);
    if let Some(vd) = vd {
        req = req.header("X-Goog-Visitor-Id", vd);
    }
    let mut resp = req.send(&payload).map_err(|e| ResolveError::Transient(format!("ağ: {e}")))?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .with_config()
        .limit(8 << 20)
        .read_to_string()
        .map_err(|e| ResolveError::Transient(format!("okuma: {e}")))?;
    if status != 200 {
        return Err(classify_http_status(status));
    }
    serde_json::from_str(&text).map_err(|e| ResolveError::Other(format!("json: {e}")))
}

fn player_request(agent: &ureq::Agent, id: &str, vd: Option<&str>) -> Result<Value, ResolveError> {
    retry_transient(|| player_request_once(agent, id, vd), std::thread::sleep)
}

/// Veri tasarrufu: açıkken en düşük bit hızlı ses akışı seçilir (telefon ayarı; varsayılan kapalı).
static DATA_SAVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_data_saver(on: bool) {
    DATA_SAVER.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Yanıttan en iyi ses akışını seçer: önce opus (webm), yoksa aac (m4a); yüksek bit hızı önde
/// (veri tasarrufunda düşük bit hızı önde).
fn pick_audio(v: &Value) -> Option<(String, String, u64, Option<u64>)> {
    let formats = v["streamingData"]["adaptiveFormats"].as_array()?;
    let mut best: Option<(u8, u64, String, String, Option<u64>)> = None;
    for f in formats {
        let mime = f["mimeType"].as_str().unwrap_or("");
        if !mime.starts_with("audio/") {
            continue;
        }
        let Some(url) = f["url"].as_str() else { continue }; // signatureCipher: bu yol değil
        if url.contains("&n=") || url.contains("?n=") {
            continue; // çözülmemiş n-parametresi yavaşlatılır
        }
        // Dublaj/çeviri ses izlerini atla, orijinali tercih et.
        if let Some(track) = f.get("audioTrack") {
            if track["audioIsDefault"].as_bool() == Some(false) {
                continue;
            }
        }
        let rank = if mime.contains("opus") { 2 } else if mime.contains("mp4a") { 1 } else { 0 };
        let raw = f["bitrate"].as_u64().unwrap_or(0);
        let br = if DATA_SAVER.load(std::sync::atomic::Ordering::Relaxed) { u64::MAX - raw } else { raw };
        let ext = if mime.contains("webm") { "webm" } else { "m4a" };
        let len = f["contentLength"].as_str().and_then(|s| s.parse().ok());
        if best.as_ref().is_none_or(|b| (rank, br) > (b.0, b.1)) {
            best = Some((rank, br, url.to_string(), ext.to_string(), len));
        }
    }
    let (_, _, url, ext, len) = best?;
    let expire = url
        .split(['?', '&'])
        .find_map(|p| p.strip_prefix("expire=")?.parse().ok())
        .unwrap_or(now() + 3 * 3600);
    Some((url, ext, expire, len))
}

pub fn status_of(v: &Value) -> (&str, &str) {
    let ps = &v["playabilityStatus"];
    (ps["status"].as_str().unwrap_or(""), ps["reason"].as_str().unwrap_or(""))
}

/// Sayfa adresini yapılandırılmış hata türüyle çöz.
pub fn resolve_typed(page_url: &str) -> Result<Resolved, ResolveError> {
    let id = video_id(page_url).ok_or_else(|| ResolveError::Other("YouTube adresi değil".into()))?;
    let agent = agent();
    let mut vd = load_visitor();
    // En fazla iki tur: visitorData yoksa ya da geçersizse yanıttaki yenisiyle tekrar.
    for attempt in 0..2 {
        let v = player_request(&agent, &id, vd.as_deref())?;
        let resp_vd = v["responseContext"]["visitorData"].as_str().map(str::to_string);
        let (status, reason) = status_of(&v);
        if status == "OK" {
            if vd.is_none() {
                if let Some(r) = &resp_vd {
                    store_visitor(r);
                }
            }
            let (stream, ext, expire, content_length) =
                pick_audio(&v).ok_or_else(|| ResolveError::Unavailable("uygun ses akışı yok".into()))?;
            return Ok(Resolved { stream, expire, ext: Some(ext), content_length });
        }
        let err = classify_playability(status, reason);
        if matches!(err, ResolveError::AgeRestricted(_)) {
            // Yaş doğrulaması oturumsuz visitorData yenilemeyle geçmez; sağlıklı visitorData'yı silme.
            return Err(err);
        }
        if matches!(err, ResolveError::LoginRequired(_)) {
            // Bot kontrolü: yanıttaki taze visitorData ile bir kez daha dene.
            if attempt == 0 && resp_vd.is_some() && resp_vd != vd {
                store_visitor(resp_vd.as_deref().unwrap_or_default());
                vd = resp_vd;
                continue;
            }
            forget_visitor();
        }
        return Err(err);
    }
    Err(ResolveError::Other("çözülemedi".into()))
}

/// Sayfa adresini çöz. Hata metni masaüstündeki eski eşleşmelerle uyumludur.
pub fn resolve(page_url: &str) -> Result<Resolved, String> {
    resolve_typed(page_url).map_err(|e| e.to_string())
}

#[derive(Clone, Debug)]
pub struct CaptionTrack {
    pub lang: String,
    pub base_url: String,
    pub is_asr: bool,
    pub is_default: bool,
}

/// Videonun YouTube altyazı izlerini InnerTube player yanıtından okur (zaman aşımlı, hata ayrımıyla).
pub fn caption_tracks_with_timeout(id: &str, timeout: Duration) -> Result<Vec<CaptionTrack>, ResolveError> {
    let deadline = std::time::Instant::now() + timeout;
    let mut vd = load_visitor();
    let mut v = Value::Null;
    for attempt in 0..2 {
        let rem = deadline.saturating_duration_since(std::time::Instant::now());
        if rem < Duration::from_millis(150) {
            return Err(ResolveError::Transient("zaman aşımı".into()));
        }
        let agent = agent_with_timeout(rem);
        v = player_request_once(&agent, id, vd.as_deref())?;
        let resp_vd = v["responseContext"]["visitorData"].as_str().map(str::to_string);
        let has_caps = v["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"].is_array();
        if has_caps || status_of(&v).0 == "OK" {
            if vd.is_none() {
                if let Some(r) = &resp_vd {
                    store_visitor(r);
                }
            }
            break;
        }
        if attempt == 0 && resp_vd.is_some() && resp_vd != vd {
            if let Some(r) = &resp_vd {
                store_visitor(r);
            }
            vd = resp_vd;
            continue;
        }
        let (status, reason) = status_of(&v);
        let err = classify_playability(status, reason);
        if matches!(err, ResolveError::LoginRequired(_) | ResolveError::Transient(_)) {
            return Err(err);
        }
        break;
    }
    let renderer = &v["captions"]["playerCaptionsTracklistRenderer"];
    let Some(arr) = renderer["captionTracks"].as_array() else {
        return Ok(Vec::new());
    };
    let default_idx: Option<usize> = renderer["audioTracks"]
        .as_array()
        .and_then(|tracks| {
            let audio_idx = renderer["defaultAudioTrackIndex"].as_u64().unwrap_or(0) as usize;
            tracks.get(audio_idx).or_else(|| tracks.first())
        })
        .and_then(|at| at["defaultCaptionTrackIndex"].as_u64())
        .map(|i| i as usize);

    let mut out = Vec::new();
    for (idx, t) in arr.iter().enumerate() {
        let Some(base_url) = t["baseUrl"].as_str().filter(|s| !s.is_empty()) else { continue };
        let lang = t["languageCode"].as_str().unwrap_or("").to_string();
        let is_asr = t["kind"].as_str() == Some("asr");
        let is_default = default_idx == Some(idx);
        out.push(CaptionTrack { lang, base_url: base_url.to_string(), is_asr, is_default });
    }
    Ok(out)
}

/// Videonun YouTube altyazı izlerini InnerTube player yanıtından okur.
pub fn caption_tracks(id: &str) -> Result<Vec<CaptionTrack>, String> {
    caption_tracks_with_timeout(id, Duration::from_secs(10)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(video_id("https://music.youtube.com/watch?v=daMS-E6Fbis").as_deref(), Some("daMS-E6Fbis"));
        assert_eq!(video_id("https://www.youtube.com/watch?list=x&v=daMS-E6Fbis&t=3").as_deref(), Some("daMS-E6Fbis"));
        assert_eq!(video_id("https://youtu.be/daMS-E6Fbis?si=a").as_deref(), Some("daMS-E6Fbis"));
        assert_eq!(video_id("https://soundcloud.com/a/b"), None);
    }

    #[test]
    fn playability_error_classification_preserves_desktop_text() {
        let age = classify_playability("LOGIN_REQUIRED", "Sign in to confirm your age");
        assert!(matches!(age, ResolveError::AgeRestricted(_)));
        assert!(age.to_string().to_lowercase().contains("confirm your age"));

        let bot = classify_playability("LOGIN_REQUIRED", "Sign in to confirm you're not a bot");
        assert!(matches!(bot, ResolveError::LoginRequired(_)));

        let unavail = classify_playability("UNPLAYABLE", "Video unavailable");
        assert!(matches!(unavail, ResolveError::Unavailable(_)));

        let err = classify_playability("ERROR", "This video is private");
        assert!(matches!(err, ResolveError::Unavailable(_)));
    }

    #[test]
    fn http_status_classification_and_retry() {
        assert!(classify_http_status(503).is_transient());
        assert!(classify_http_status(500).is_transient());
        assert!(classify_http_status(429).is_transient());
        assert!(!classify_http_status(400).is_transient());
        assert!(!classify_http_status(403).is_transient());

        let mut calls = 0;
        let ok = retry_transient(
            || {
                calls += 1;
                if calls < 3 {
                    Err(ResolveError::Transient(format!("HTTP 503 #{calls}")))
                } else {
                    Ok("ok")
                }
            },
            |_| {},
        );
        assert_eq!(ok, Ok("ok"));
        assert_eq!(calls, 3);

        // Kalıcı hata yeniden denenmez.
        let mut perm_calls = 0;
        let err: Result<(), ResolveError> = retry_transient(
            || {
                perm_calls += 1;
                Err(ResolveError::AgeRestricted("LOGIN_REQUIRED: Sign in to confirm your age".into()))
            },
            |_| {},
        );
        assert!(matches!(err, Err(ResolveError::AgeRestricted(_))));
        assert_eq!(perm_calls, 1);

        // Geçici hata en fazla 2 kez yeniden denenir (toplam 3 çağrı).
        let mut fail_calls = 0;
        let err: Result<(), ResolveError> = retry_transient(
            || {
                fail_calls += 1;
                Err(ResolveError::Transient("ağ: timeout".into()))
            },
            |_| {},
        );
        assert!(matches!(err, Err(ResolveError::Transient(_))));
        assert_eq!(fail_calls, 3);
    }

    /// Ağ testi: `cargo test -p vynz-core ytfast::tests::live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live() {
        for id in ["daMS-E6Fbis", "J7p4bzqLvCw", "hsm4poTWjMs"] {
            let t0 = std::time::Instant::now();
            let r = resolve(&format!("https://music.youtube.com/watch?v={id}")).unwrap();
            println!("{id}: {} ms ext={:?} exp={}", t0.elapsed().as_millis(), r.ext, r.expire);
            println!("URL {}", r.stream);
            assert!(r.stream.contains("googlevideo.com"));
        }
    }
}
