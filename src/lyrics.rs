// Şarkı sözleri: zamanlı satırlar.
// - Unison (topluluk sözleri, https://unison.betterlyrics.org): önce sorulur; hece zamanlı
//   TTML gelirse karaoke dolumu tahmin yerine gerçek zamanlarla yapılır. Lisans gereği
//   "Lyrics from Unison" ve gönderen kişi bağlantılı gösterilir (bkz. Credit).
// - YouTube Music: çözücü yardımcısı (ytmusicapi; önce YouTube Music'in kendi sözleri, yoksa LRCLIB)
// - Diğer kaynaklar: LRCLIB araması (süresi en yakın, zamanlı olan seçilir)

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::model::{Source, TrackInfo};
use crate::resolve::{Prio, Resolver};

/// Uygulamanın kimliği (Unison ve LRCLIB istekleri için).
pub const USER_AGENT: &str = concat!("Vynz/", env!("CARGO_PKG_VERSION"), " (https://github.com/LURIDD/vynz)");
const UNISON: &str = "https://unison.betterlyrics.org";

/// Gerçek zamanlı kelime: hecelerinin (başlangıç, bitiş, harf sayısı) listesi.
#[derive(Clone, Debug)]
pub struct Word {
    pub t: f32,
    pub end: f32,
    pub syl: Vec<(f32, f32, usize)>,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub t: f32,
    pub end: f32,
    pub text: String,
    /// Hece/kelime zamanlı sözlerde dolu; sayısı `text.split_whitespace()` ile aynıdır.
    pub words: Vec<Word>,
}

/// Unison sözleri için zorunlu atıf.
#[derive(Clone, Debug)]
pub struct Credit {
    /// Gönderen kişinin görünen adı
    pub user: String,
    /// https://unison.betterlyrics.org/song/<videoId>
    pub song_url: String,
    /// https://unison.betterlyrics.org/curator/<keyId>
    pub user_url: String,
}

#[derive(Clone, Debug)]
pub struct Lyrics {
    pub synced: bool,
    pub source: String,
    pub lines: Vec<Line>,
    pub credit: Option<Credit>,
}

#[derive(Deserialize)]
struct YtmLine {
    t: Option<f32>,
    end: Option<f32>,
    text: String,
}

#[derive(Deserialize)]
struct YtmLyrics {
    #[serde(default)]
    source: String,
    #[serde(default)]
    synced: bool,
    #[serde(default)]
    lines: Vec<YtmLine>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Başlık resmî klip / canlı performans / akustik oturum gibi stüdyo kaydından
/// farklı süreye sahip olabilecek bir videoya mı işaret ediyor?
fn looks_like_video(t: &TrackInfo) -> bool {
    let low = t.title.to_lowercase();
    const MARKERS: [&str; 16] = [
        "official video",
        "official music video",
        "music video",
        "resmi klip",
        "resmî klip",
        "official mv",
        "(mv)",
        "[mv]",
        "m/v",
        "klip",
        "live",
        "canlı",
        "concert",
        "konser",
        "tiny desk",
        "colors show",
    ];
    MARKERS.iter().any(|m| low.contains(m))
}

pub fn fetch(t: &TrackInfo, resolver: &Resolver) -> Result<Lyrics, String> {
    // Resmî kliplerde stüdyo sözleri (Unison/YTM/LRCLIB) giriş/ara sahneler yüzünden kayar;
    // videonun kendi manuel YouTube altyazısı varsa birebir zamanlıdır, önce ona bak.
    if t.source == Source::Ytm && !t.id.is_empty() && looks_like_video(t) {
        if let Ok(l) = from_youtube_captions(t) {
            return Ok(l);
        }
    }
    // Unison: zamanlıysa doğrudan; yalnız düz metinse diğer kaynaklarda zamanlısı aranır.
    let uni = match from_unison(t) {
        Ok(l) if l.synced => return Ok(l),
        Ok(l) => Some(l),
        Err(_) => None,
    };
    match fetch_others(t, resolver) {
        Ok(l) if l.synced => Ok(l),
        other => {
            // Hiçbir kaynakta zamanlı söz yoksa YouTube manuel altyazısını yedek olarak dene.
            if t.source == Source::Ytm && !t.id.is_empty() {
                if let Ok(cap) = from_youtube_captions(t) {
                    return Ok(cap);
                }
            }
            uni.map(Ok).unwrap_or(other)
        }
    }
}

fn fetch_others(t: &TrackInfo, resolver: &Resolver) -> Result<Lyrics, String> {
    if t.source == Source::Ytm {
        if let Ok(l) = from_youtube(&t.id, resolver) {
            if l.synced {
                return Ok(l);
            }
            // YouTube'un sözü zamanlı değil: LRCLIB'de zamanlısı varsa onu tercih et.
            return match from_lrclib_with_diff(t) {
                Ok((z, diff)) if z.synced => {
                    // LRCLIB süresi videodan belirgin biçimde farklıysa (klip intro/outro)
                    // videonun kendi manuel altyazısı daha doğru zamanlı olur.
                    if diff >= 10.0 && !t.id.is_empty() {
                        if let Ok(cap) = from_youtube_captions(t) {
                            return Ok(cap);
                        }
                    }
                    Ok(z)
                }
                _ => Ok(l),
            };
        }
    }
    match from_lrclib_with_diff(t) {
        Ok((z, diff)) => {
            if z.synced && diff >= 10.0 && t.source == Source::Ytm && !t.id.is_empty() {
                if let Ok(cap) = from_youtube_captions(t) {
                    return Ok(cap);
                }
            }
            Ok(z)
        }
        Err(e) => Err(e),
    }
}

/// Kelimenin söylenme ağırlığı: hece (ünlü) sayısı; ünlüsüz kelimeler 1 sayılır.
fn weight(w: &str) -> f32 {
    let vowels = w
        .chars()
        .filter(|c| "aeıioöuüâîûAEIİOÖUÜÂÎÛyàáäãèéêëìíòóôõùúû".contains(*c))
        .count() as f32;
    vowels.max(1.0) + 0.35
}

fn from_youtube(id: &str, resolver: &Resolver) -> Result<Lyrics, String> {
    let data = resolver.request_sync(serde_json::json!({"op": "lyrics", "id": id}), Prio::Soon)?;
    parse_ytm_lyrics(data)
}

fn parse_ytm_lyrics(data: Value) -> Result<Lyrics, String> {
    let y: YtmLyrics = serde_json::from_value(data).map_err(|e| e.to_string())?;
    if let Some(e) = y.error {
        return Err(e);
    }
    let mut lines: Vec<Line> = y
        .lines
        .into_iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| Line { t: l.t.unwrap_or(0.0), end: l.end.unwrap_or(0.0), text: l.text, words: Vec::new() })
        .collect();
    if lines.is_empty() {
        if let Some(text) = y.text {
            lines = text.lines().filter(|l| !l.trim().is_empty()).map(|l| Line { t: 0.0, end: 0.0, text: l.into(), words: Vec::new() }).collect();
        }
    }
    if lines.is_empty() {
        return Err("söz yok".into());
    }
    fill_ends(&mut lines);
    Ok(Lyrics { synced: y.synced, source: if y.source.is_empty() { "youtube".into() } else { y.source }, lines, credit: None })
}

fn from_lrclib_with_diff(t: &TrackInfo) -> Result<(Lyrics, f32), String> {
    let artist = t.artist.split(',').next().unwrap_or("").trim();
    let mut resp = ureq::get("https://lrclib.net/api/search")
        .query("track_name", &t.title)
        .query("artist_name", artist)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("LRCLIB: {e}"))?;
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let items: Vec<Value> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    // Zamanlı olanlar önce, sonra süresi en yakın.
    let best = items
        .iter()
        .filter(|i| i.get("instrumental").and_then(Value::as_bool) != Some(true))
        .min_by_key(|i| {
            let synced = i.get("syncedLyrics").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
            let d = i.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let diff = if t.duration > 0.0 { (d - t.duration).abs() as i64 } else { 0 };
            (!synced as i64, diff)
        })
        .ok_or("söz bulunamadı")?;
    let best_dur = best.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let diff = if t.duration > 0.0 && best_dur > 0.0 { (best_dur - t.duration).abs() } else { 0.0 };
    if let Some(lrc) = best.get("syncedLyrics").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let mut lines = parse_lrc(lrc);
        if !lines.is_empty() {
            fill_ends(&mut lines);
            return Ok((Lyrics { synced: true, source: "LRCLIB".into(), lines, credit: None }, diff));
        }
    }
    let plain = best.get("plainLyrics").and_then(Value::as_str).ok_or("söz bulunamadı")?;
    let lines: Vec<Line> = plain.lines().filter(|l| !l.trim().is_empty()).map(|l| Line { t: 0.0, end: 0.0, text: l.into(), words: Vec::new() }).collect();
    if lines.is_empty() {
        return Err("söz bulunamadı".into());
    }
    Ok((Lyrics { synced: false, source: "LRCLIB".into(), lines, credit: None }, diff))
}

fn with_json3_fmt(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return format!("{url}?fmt=json3");
    };
    let kept: Vec<&str> = query.split('&').filter(|p| !p.starts_with("fmt=")).collect();
    if kept.is_empty() {
        format!("{base}?fmt=json3")
    } else {
        format!("{base}?{}&fmt=json3", kept.join("&"))
    }
}

/// Yalnız müzik notası veya sahne açıklaması içeren altyazı satırlarını ayıkla (`[Music]`, `[♪♪♪]`, `♪`).
fn is_caption_noise(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return true;
    }
    let stripped: String = t
        .chars()
        .filter(|c| !matches!(c, '♪' | '♫' | '♬' | '🎵' | '🎶' | '[' | ']' | '(' | ')' | ' ' | '\t'))
        .collect();
    if stripped.is_empty() {
        return true;
    }
    if (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')) {
        let inner = stripped.to_lowercase();
        if matches!(
            inner.as_str(),
            "music" | "müzik" | "muzik" | "applause" | "alkış" | "alkis" | "cheering" | "laughter" | "instrumental" | "enstrümantal"
        ) {
            return true;
        }
    }
    false
}

fn parse_yt_json3(body: &str) -> Result<Vec<Line>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("altyazı json3: {e}"))?;
    let events = v.get("events").and_then(Value::as_array).ok_or("altyazı olayı yok")?;
    let mut lines: Vec<Line> = Vec::new();
    for ev in events {
        let Some(t_ms) = ev.get("tStartMs").and_then(Value::as_f64) else { continue };
        let dur_ms = ev.get("dDurationMs").and_then(Value::as_f64).unwrap_or(0.0);
        let Some(segs) = ev.get("segs").and_then(Value::as_array) else { continue };
        let mut raw = String::new();
        for seg in segs {
            if let Some(u) = seg.get("utf8").and_then(Value::as_str) {
                raw.push_str(u);
            }
        }
        // Satır içi yeni satırları ve fazla boşlukları temizle.
        let clean = raw
            .replace('\r', "")
            .split('\n')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let clean = clean.trim().trim_matches(|c| matches!(c, '♪' | '♫' | '♬')).trim();
        if is_caption_noise(clean) {
            continue;
        }
        let t = (t_ms / 1000.0) as f32;
        let end = if dur_ms > 0.0 { ((t_ms + dur_ms) / 1000.0) as f32 } else { 0.0 };
        // Ardışık yinelenen satırları birleştirme / atlama
        if let Some(prev) = lines.last() {
            if prev.text == clean && (t - prev.t).abs() < 0.5 {
                continue;
            }
        }
        lines.push(Line { t, end, text: clean.to_string(), words: Vec::new() });
    }
    if lines.len() < 4 {
        return Err("altyazıda yeterli söz satırı yok".into());
    }
    lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    fill_ends(&mut lines);
    Ok(lines)
}

/// Dil kodunun ana parçası ("pt-BR" → "pt").
fn lang_base(l: &str) -> String {
    l.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase()
}

/// Başlık ve sanatçıdan kaba dil tahmini; yalnız ayırt edici harfler varsa.
fn guess_lang(text: &str) -> Option<&'static str> {
    if text.chars().any(|c| matches!(c, 'ğ' | 'Ğ' | 'ş' | 'Ş' | 'ı' | 'İ')) {
        return Some("tr");
    }
    if text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
        return Some("ar");
    }
    if text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)) {
        return Some("ru");
    }
    None
}

/// Manuel altyazılardan şarkının dilindekini seç (F15: Türkçe şarkıya İngilizce çeviri altyazı geliyordu).
/// Şarkının dili önce YouTube'un otomatik (asr) izinden, o yoksa başlık/sanatçı harflerinden anlaşılır.
/// Dil biliniyor ama o dilde manuel iz yoksa çeviri göstermemek için hata döner; bilinmiyorsa ilk iz.
fn pick_caption<'a>(tracks: &'a [crate::ytfast::CaptionTrack], text: &str) -> Result<&'a crate::ytfast::CaptionTrack, String> {
    let manual: Vec<&crate::ytfast::CaptionTrack> = tracks.iter().filter(|c| !c.is_asr).collect();
    if manual.is_empty() {
        return Err("manuel altyazı yok".into());
    }
    let spoken = tracks
        .iter()
        .find(|c| c.is_asr && !c.lang.is_empty())
        .map(|c| lang_base(&c.lang))
        .or_else(|| guess_lang(text).map(str::to_string));
    match spoken {
        Some(want) => manual
            .into_iter()
            .find(|c| lang_base(&c.lang) == want)
            .ok_or_else(|| format!("şarkının dilinde ({want}) altyazı yok")),
        None => Ok(manual[0]),
    }
}

/// YouTube videonun kendi manuel (otomatik olmayan) altyazılarını zamanlı söz olarak çeker.
/// Resmî kliplerde klibin kendi zaman çizelgesine birebir uyar.
fn from_youtube_captions(t: &TrackInfo) -> Result<Lyrics, String> {
    let tracks = crate::ytfast::caption_tracks(&t.id)?;
    let pick = pick_caption(&tracks, &format!("{} {}", t.title, t.artist))?;
    let url = with_json3_fmt(&pick.base_url);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let mut resp = agent.get(&url).header("User-Agent", crate::ytfast::UA).call().map_err(|e| format!("altyazı ağ: {e}"))?;
    let body = resp.body_mut().with_config().limit(2 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    let lines = parse_yt_json3(&body)?;
    let source = if pick.lang.is_empty() { "YouTube CC".into() } else { format!("YouTube CC ({})", pick.lang) };
    Ok(Lyrics { synced: true, source, lines, credit: None })
}

fn unison_cache_dir() -> PathBuf {
    crate::paths::cache_dir().join("unison")
}

/// Unison'dan sözü getir. YouTube kimliği varsa onunla, yoksa şarkı+sanatçı+süre ile.
/// Yanıt ETag'iyle diske yazılır; sonraki istekte If-None-Match gönderilir (304 = önbellek).
/// 404 gelirse önbellek silinir (Unison'dan kaldırılan söz bizde de kalmasın).
fn from_unison(t: &TrackInfo) -> Result<Lyrics, String> {
    let (key, query): (String, Vec<(&str, String)>) = if t.source == Source::Ytm && !t.id.is_empty() {
        (format!("v-{}", t.id), vec![("v", t.id.clone())])
    } else {
        let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
        let mut q = vec![("song", t.title.clone()), ("artist", artist)];
        if t.duration > 0.0 {
            q.push(("duration", format!("{}", t.duration.round() as i64)));
        }
        let k: String = format!("q-{}-{}", t.title, t.artist).chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).take(120).collect();
        (k, q)
    };
    let dir = unison_cache_dir();
    let path = dir.join(format!("{key}.json"));
    let cached: Option<Value> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let etag = cached.as_ref().and_then(|c| c.get("etag")).and_then(Value::as_str).map(str::to_string);

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let mut req = agent.get(format!("{UNISON}/lyrics")).header("User-Agent", USER_AGENT);
    for (k, v) in &query {
        req = req.query(*k, v);
    }
    if let Some(e) = &etag {
        req = req.header("If-None-Match", e);
    }
    let data: Value = match req.call() {
        Ok(mut resp) => match resp.status().as_u16() {
            304 => cached.as_ref().and_then(|c| c.get("data")).cloned().ok_or("önbellek bozuk")?,
            200 => {
                let new_etag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let body = resp.body_mut().with_config().limit(4 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
                let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                let data = v.get("data").cloned().ok_or("Unison: veri yok")?;
                // Yalnız herkese aynı dönen ("primary") yanıt saklanır.
                let variant = data.get("variant").and_then(Value::as_str).unwrap_or("primary");
                if variant == "primary" && !new_etag.is_empty() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(&path, serde_json::json!({"etag": new_etag, "data": data}).to_string());
                }
                data
            }
            404 => {
                let _ = std::fs::remove_file(&path);
                return Err("Unison: söz yok".into());
            }
            code => {
                // Hız sınırı ya da geçici hata: elde kopya varsa onu kullan.
                return cached.and_then(|c| c.get("data").cloned()).map(|d| unison_lyrics(&d, t)).unwrap_or(Err(format!("Unison: HTTP {code}")));
            }
        },
        Err(e) => {
            return cached.and_then(|c| c.get("data").cloned()).map(|d| unison_lyrics(&d, t)).unwrap_or(Err(format!("Unison: {e}")));
        }
    };
    unison_lyrics(&data, t)
}

fn unison_lyrics(d: &Value, t: &TrackInfo) -> Result<Lyrics, String> {
    if d.get("hidden").and_then(Value::as_bool) == Some(true) {
        return Err("Unison: gizlenmiş söz".into());
    }
    let text = d.get("lyrics").and_then(Value::as_str).ok_or("Unison: söz alanı yok")?;
    let format = d.get("format").and_then(Value::as_str).unwrap_or("");
    let video = d.get("videoId").and_then(Value::as_str).filter(|v| !v.is_empty()).unwrap_or(&t.id).to_string();
    let sub = d.get("submitter");
    let credit = Some(Credit {
        user: sub.and_then(|s| s.get("displayName")).and_then(Value::as_str).unwrap_or("").to_string(),
        song_url: format!("{UNISON}/song/{video}"),
        user_url: sub.and_then(|s| s.get("keyId")).and_then(Value::as_str).map(|k| format!("{UNISON}/curator/{k}")).unwrap_or_default(),
    });
    let mut lines = match format {
        "ttml" => parse_ttml(text)?,
        "lrc" => parse_lrc(text),
        _ => text.lines().filter(|l| !l.trim().is_empty()).map(|l| Line { t: 0.0, end: 0.0, text: l.trim().into(), words: Vec::new() }).collect(),
    };
    if lines.is_empty() {
        return Err("Unison: boş söz".into());
    }
    let synced = format != "plain" && lines.iter().any(|l| l.t > 0.0);
    if synced {
        fill_ends(&mut lines);
    }
    Ok(Lyrics { synced, source: "Unison".into(), lines, credit })
}

/// TTML zamanı: "2:30.140", "1:02:30.1", "00:02:30.140", "150.14s" ya da "150.14".
fn ttml_time(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(x) = s.strip_suffix("ms") {
        return x.parse::<f32>().ok().map(|v| v / 1000.0);
    }
    if let Some(x) = s.strip_suffix('s') {
        return x.parse().ok();
    }
    let mut acc = 0f32;
    for part in s.split(':') {
        acc = acc * 60.0 + part.parse::<f32>().ok()?;
    }
    Some(acc)
}

/// TTML'den satırlar: her <p> bir satır; içindeki <span>'ler hece/kelime.
/// Aralarında boşluk olmayan ardışık span'ler aynı kelimenin heceleridir.
/// Arka vokal, çeviri ve okunuş (ttm:role'lü span'ler) atlanır.
pub fn parse_ttml(src: &str) -> Result<Vec<Line>, String> {
    let doc = roxmltree::Document::parse(src).map_err(|e| format!("TTML: {e}"))?;
    let ttm = "http://www.w3.org/ns/ttml#metadata";
    let mut out = Vec::new();
    for p in doc.descendants().filter(|n| n.has_tag_name("p")) {
        let begin = p.attribute("begin").and_then(ttml_time);
        let end = p.attribute("end").and_then(ttml_time);
        // (metin parçası, zaman) dizisi; zaman None = boşluk/düz metin
        let mut words: Vec<Word> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        let mut joined = false; // sonraki span önceki kelimeye eklensin mi
        for c in p.children() {
            if c.is_text() {
                let tx = c.text().unwrap_or("");
                if tx.chars().any(char::is_whitespace) {
                    joined = false;
                }
                continue;
            }
            if !c.has_tag_name("span") || c.attribute((ttm, "role")).is_some() {
                continue;
            }
            let tx: String = c.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
            let (Some(a), Some(b)) = (c.attribute("begin").and_then(ttml_time), c.attribute("end").and_then(ttml_time)) else { continue };
            let lead_space = tx.starts_with(char::is_whitespace);
            let trail_space = tx.ends_with(char::is_whitespace);
            let pieces: Vec<&str> = tx.split_whitespace().collect();
            if pieces.is_empty() {
                joined = false;
                continue;
            }
            // Span içinde birden çok kelime varsa süre harf payına göre bölünür.
            let total: usize = pieces.iter().map(|x| x.chars().count()).sum::<usize>().max(1);
            let mut at = a;
            for (i, piece) in pieces.iter().enumerate() {
                let n = piece.chars().count();
                let dur = (b - a) * n as f32 / total as f32;
                let (sa, sb) = (at, at + dur);
                at = sb;
                if i == 0 && joined && !lead_space && !words.is_empty() {
                    let w = words.last_mut().unwrap();
                    w.end = sb;
                    w.syl.push((sa, sb, n));
                    texts.last_mut().unwrap().push_str(piece);
                } else {
                    words.push(Word { t: sa, end: sb, syl: vec![(sa, sb, n)] });
                    texts.push((*piece).to_string());
                }
            }
            joined = !trail_space;
        }
        let (t, e) = match (begin, words.first(), words.last()) {
            (Some(bg), _, _) => (bg, end.unwrap_or(words.last().map(|w| w.end).unwrap_or(bg))),
            (None, Some(f), Some(l)) => (f.t, l.end),
            _ => {
                // Zamansız düz satır
                let tx: String = p.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
                let tx = tx.split_whitespace().collect::<Vec<_>>().join(" ");
                if !tx.is_empty() {
                    out.push(Line { t: 0.0, end: 0.0, text: tx, words: Vec::new() });
                }
                continue;
            }
        };
        let text = if texts.is_empty() {
            let tx: String = p.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
            tx.split_whitespace().collect::<Vec<_>>().join(" ")
        } else {
            texts.join(" ")
        };
        if text.is_empty() {
            continue;
        }
        out.push(Line { t, end: e, text, words });
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(out)
}

/// "[mm:ss.xx] metin" satırları.
pub fn parse_lrc(lrc: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(close) = stripped.find(']') else { break };
            let tag = &stripped[..close];
            if let Some((m, s)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (m.parse::<f32>(), s.parse::<f32>()) {
                    stamps.push(m * 60.0 + s);
                }
            }
            rest = stripped[close + 1..].trim_start();
        }
        if rest.is_empty() {
            continue;
        }
        for t in stamps {
            out.push(Line { t, end: 0.0, text: rest.to_string(), words: Vec::new() });
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// Bitiş zamanı olmayan satırlara bir sonrakinin başlangıcını ver (en çok ~11 harf/sn).
/// Kelime zamanı olmayan satırlarda kaynağın verdiği bitiş de sınırlanır: YouTube Music
/// bitişi çoğu zaman bir sonraki satıra (son satırda şarkının sonuna) kadar uzatıyor ve
/// arkadaki müzik arası satırın içine sayılıp söz yavaşça doluyordu.
fn fill_ends(lines: &mut [Line]) {
    for i in 0..lines.len() {
        let by_chars = lines[i].text.chars().count() as f32 / 11.0 + 0.6;
        if lines[i].end > lines[i].t {
            if lines[i].words.is_empty() {
                let cap = lines[i].t + (by_chars * 1.8).max(2.5);
                lines[i].end = lines[i].end.min(cap);
            }
            continue;
        }
        let next = lines.get(i + 1).map(|l| l.t).unwrap_or(lines[i].t + 5.0);
        lines[i].end = next.min(lines[i].t + by_chars.max(1.2));
    }
}

/// Etkin satırdaki ilerleme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// Etkin satır
    pub idx: usize,
    /// Tamamen söylenmiş kelime sayısı (= şu anki kelimenin sırası)
    pub spoken: usize,
    /// Şu anki kelimenin dolumu (0..1)
    pub fill: f32,
    /// Bu bölümün (hece ya da kelime) sonunda varılacak dolum
    pub target: f32,
    /// Bölümün bitmesine kalan süre (sn); 0 = bekle
    pub remain: f32,
}

/// Yazı yönü: ilk güçlü yönlü harf belirler (Unicode bidi kuralı). Sağdan sola
/// (Arapça, İbranice, Farsça, Urduca...) `Some(true)`; harf yoksa (♪, rakam) `None`.
pub fn dir(s: &str) -> Option<bool> {
    for c in s.chars() {
        let u = c as u32;
        if matches!(u, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF) {
            return Some(true);
        }
        if c.is_alphabetic() {
            return Some(false);
        }
    }
    None
}

pub fn is_rtl(s: &str) -> bool {
    dir(s) == Some(true)
}

/// Şarkının genel yönü: harfli satırların çoğu sağdan solaysa.
pub fn song_rtl(l: &Lyrics) -> bool {
    let (r, n) = l.lines.iter().filter_map(|x| dir(&x.text)).fold((0, 0), |(r, n), d| (r + d as usize, n + 1));
    n > 0 && r * 2 > n
}

/// Satırdaki kelimelerin (başlangıç, bitiş) zamanları: gerçekse onlar, değilse heceye göre tahmin.
pub fn word_spans(line: &Line) -> Vec<(f32, f32)> {
    if !line.words.is_empty() {
        return line.words.iter().map(|w| (w.t, w.end)).collect();
    }
    let words: Vec<&str> = line.text.split_whitespace().collect();
    // Satır sonu kelimesi genelde uzatılır ("yenideeen"): payını büyüt.
    let n = words.len();
    let wt = |k: usize, w: &str| if k + 1 == n && n > 1 { weight(w) * 1.8 } else { weight(w) };
    let total: f32 = words.iter().enumerate().map(|(k, w)| wt(k, w)).sum::<f32>().max(0.001);
    let span = (line.end - line.t).max(0.3);
    let mut at = line.t;
    words
        .iter()
        .enumerate()
        .map(|(k, w)| {
            let d = span * wt(k, w) / total;
            let r = (at, at + d);
            at += d;
            r
        })
        .collect()
}

/// Satır `p_line` ile, kelime dolumu `p_word` ile bulunur (ikisine ayrı öne alma uygulanabilsin).
pub fn progress(l: &Lyrics, p_line: f32, p_word: f32) -> Option<Progress> {
    if !l.synced {
        return None;
    }
    let idx = l.lines.iter().rposition(|x| x.t <= p_line)?;
    let line = &l.lines[idx];
    if !line.words.is_empty() {
        let w = &line.words;
        for (k, word) in w.iter().enumerate() {
            if p_word < word.t {
                return Some(Progress { idx, spoken: k, fill: 0.0, target: 0.0, remain: 0.0 });
            }
            if p_word < word.end {
                let total: usize = word.syl.iter().map(|s| s.2).sum::<usize>().max(1);
                let mut done = 0usize;
                for &(a, b, n) in &word.syl {
                    if p_word < b {
                        let f = if b > a { ((p_word - a) / (b - a)).clamp(0.0, 1.0) } else { 1.0 };
                        let (fill, target) = ((done as f32 + f * n as f32) / total as f32, (done + n) as f32 / total as f32);
                        return Some(Progress { idx, spoken: k, fill, target, remain: (b - p_word).max(0.0) });
                    }
                    done += n;
                }
                return Some(Progress { idx, spoken: k, fill: 1.0, target: 1.0, remain: 0.0 });
            }
        }
        return Some(Progress { idx, spoken: w.len(), fill: 1.0, target: 1.0, remain: 0.0 });
    }
    let spans = word_spans(line);
    for (k, &(a, b)) in spans.iter().enumerate() {
        if p_word < b {
            let fill = if p_word <= a { 0.0 } else { ((p_word - a) / (b - a)).clamp(0.0, 1.0) };
            return Some(Progress { idx, spoken: k, fill, target: 1.0, remain: (b - p_word.max(a)).max(0.0) });
        }
    }
    Some(Progress { idx, spoken: spans.len(), fill: 1.0, target: 1.0, remain: 0.0 })
}

/// Konumdaki satır, söylenmiş kelime sayısı ve şu anki kelimenin dolumu (testler için).
#[cfg(test)]
pub fn locate(l: &Lyrics, pos: f32) -> Option<(usize, usize, f32)> {
    progress(l, pos, pos).map(|p| (p.idx, p.spoken, p.fill))
}

/// Uzun müzik arası (≥ 4 sn): (arada mıyız, ilerleme 0..1). Satır bitmiş, sonraki gelmemişse.
pub fn gap(l: &Lyrics, pos: f32) -> Option<f32> {
    if !l.synced || l.lines.is_empty() {
        return None;
    }
    let next = l.lines.iter().position(|x| x.t > pos)?;
    let start = if next == 0 { 0.0 } else { l.lines[next - 1].end };
    let end = l.lines[next].t;
    if end - start < 4.0 || pos < start {
        return None;
    }
    Some(((pos - start) / (end - start)).clamp(0.0, 1.0))
}

/// Satırları çevir (Google Çeviri'nin herkese açık uç noktası, tek istekte).
/// Dönen: (kaynak dil, çeviriler). Kaynak hedefle aynıysa çeviri boş döner.
/// Bir istekteki metin sınırı (bayt). Google GET adresi ~16 KB'ta 400 veriyor; Türkçe harf yüzde
/// kodlamada 6 karaktere çıktığı için 2000 bayt en kötü durumda ~12 KB eder.
const TRANSLATE_CHUNK: usize = 2000;

/// Satırları sırayı koruyarak `TRANSLATE_CHUNK` baytı aşmayan gruplara böl (uzun tek satır kendi grubunda).
fn translate_batches(lines: &[String]) -> Vec<&[String]> {
    let mut out = Vec::new();
    let (mut start, mut size) = (0, 0);
    for (i, l) in lines.iter().enumerate() {
        let n = l.len() + 1;
        if i > start && size + n > TRANSLATE_CHUNK {
            out.push(&lines[start..i]);
            start = i;
            size = 0;
        }
        size += n;
    }
    if start < lines.len() {
        out.push(&lines[start..]);
    }
    out
}

fn translate_once(lines: &[String], target: &str) -> Result<(String, Vec<String>), String> {
    let text = lines.join("\n");
    let mut resp = ureq::get("https://translate.googleapis.com/translate_a/single")
        .query("client", "gtx")
        .query("sl", "auto")
        .query("tl", target)
        .query("dt", "t")
        .query("q", &text)
        .header("User-Agent", "Mozilla/5.0")
        .call()
        .map_err(|e| format!("çeviri: {e}"))?;
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let src = v.get(2).and_then(Value::as_str).unwrap_or("").to_string();
    let joined: String = v
        .get(0)
        .and_then(Value::as_array)
        .map(|segs| segs.iter().filter_map(|s| s.get(0).and_then(Value::as_str)).collect())
        .unwrap_or_default();
    let mut out: Vec<String> = joined.split('\n').map(|x| x.trim().to_string()).collect();
    out.resize(lines.len(), String::new());
    Ok((src, out))
}

/// Sözü hedef dile çevir. Dönüş: (kaynak dil, satırlar); şarkı zaten hedef dildeyse satırlar boş.
/// Uzun sözler gruplara bölünür (tek istekte adres sınırı aşılıyordu: 15 dk'lık şarkıda "Çeviri alınamadı").
pub fn translate(lines: &[String], target: &str) -> Result<(String, Vec<String>), String> {
    let mut src = String::new();
    let mut out = Vec::with_capacity(lines.len());
    for (i, batch) in translate_batches(lines).into_iter().enumerate() {
        let (s, v) = translate_once(batch, target)?;
        if i == 0 {
            if s == target {
                return Ok((s, Vec::new()));
            }
            src = s;
        }
        out.extend(v);
    }
    Ok((src, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_batching() {
        let lines: Vec<String> = (0..300).map(|i| format!("satır {i} çöp kusarak üç denize")).collect();
        let b = translate_batches(&lines);
        assert!(b.len() > 1);
        assert_eq!(b.iter().map(|x| x.len()).sum::<usize>(), lines.len());
        assert!(b.iter().all(|x| x.iter().map(|l| l.len() + 1).sum::<usize>() <= TRANSLATE_CHUNK));
        let long = vec!["x".repeat(5000), "y".into()];
        assert_eq!(translate_batches(&long).len(), 2);
        assert!(translate_batches(&[]).is_empty());
    }

    #[test]
    fn rtl_detection() {
        assert!(is_rtl("تملي معاك ولو حتى بعيد عني"));
        assert!(is_rtl("♪ (تملي) معاك"));
        assert!(is_rtl("שלום עולם"));
        assert!(is_rtl("دلم برات تنگ شده"));
        assert!(!is_rtl("Tamally maak"));
        assert!(!is_rtl("Kalbim ♪"));
        assert!(!is_rtl("Love تملي"));
        assert!(!is_rtl("♪ 123"));
        assert_eq!(dir("♪"), None);
    }

    #[test]
    fn long_source_end_is_capped() {
        // YTM: son satırın bitişi şarkı sonuna (37 sn) uzatılmış
        let mut lines = vec![
            Line { t: 114.33, end: 116.75, text: "Lokavt bir hak değil garabet çekip grev halayı".into(), words: Vec::new() },
            Line { t: 116.75, end: 153.71, text: "Basın kime yarandı siktir, iş birlikçi alayı".into(), words: Vec::new() },
        ];
        fill_ends(&mut lines);
        assert!((lines[0].end - 116.75).abs() < 0.01, "kısa bitiş korunur");
        assert!(lines[1].end < 116.75 + 10.0, "uzun bitiş sınırlanır: {}", lines[1].end);
        assert!(lines[1].end > 116.75 + 4.0);
    }

    #[test]
    fn lrc_parses_and_sorts() {
        let l = parse_lrc("[00:12.50] ikinci\n[00:01.00]birinci\n[ar:x]\n[01:00.00][01:30.00] tekrar");
        assert_eq!(l.len(), 4);
        assert_eq!(l[0].text, "birinci");
        assert!((l[1].t - 12.5).abs() < 0.01);
        assert_eq!(l[3].text, "tekrar");
    }

    #[test]
    fn ttml_syllables_join_into_words() {
        let src = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
<p begin="2:33.757" end="2:37.159"><span begin="2:33.757" end="2:33.963">No</span><span begin="2:33.963" end="2:34.254">thing</span> <span begin="2:34.254" end="2:34.529">but</span> <span ttm:role="x-bg"><span begin="2:34.3" end="2:34.4">(ooh)</span></span> <span begin="2:34.529" end="2:34.924">plain</span></p>
<p begin="10.5s" end="12s"><span begin="10.5s" end="12s">iki kelime</span></p>
</div></body></tt>"#;
        let l = parse_ttml(src).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].text, "iki kelime"); // 10.5 sn: sıralamada önce
        assert_eq!(l[1].text, "Nothing but plain");
        assert_eq!(l[1].words.len(), 3);
        assert_eq!(l[1].words[0].syl.len(), 2);
        assert!((l[1].t - 153.757).abs() < 0.001);
        assert_eq!(l[0].words.len(), 2);
        let ly = Lyrics { synced: true, source: String::new(), lines: l, credit: None };
        // "No" hecesinin ortası: ilk kelime, dolum < yarım (No = 2/7 harf)
        let (i, k, f) = locate(&ly, 153.86).unwrap();
        assert_eq!((i, k), (1, 0));
        assert!(f > 0.1 && f < 0.2, "{f}");
        // "but" bitti, "plain" başlamadı değil: plain 154.529'da başlar
        let (_, k, _) = locate(&ly, 154.6).unwrap();
        assert_eq!(k, 2);
        let (_, k, f) = locate(&ly, 160.0).unwrap();
        assert_eq!((k, f), (3, 1.0));
    }

    #[test]
    fn locate_words() {
        let mut lines = vec![Line { t: 10.0, end: 14.0, text: "bir iki üç dört".into(), words: Vec::new() }];
        fill_ends(&mut lines);
        let ly = Lyrics { synced: true, source: String::new(), lines, credit: None };
        assert_eq!(locate(&ly, 9.0), None);
        assert_eq!(locate(&ly, 10.0).map(|x| x.1), Some(0));
        assert_eq!(locate(&ly, 14.0).map(|x| x.1), Some(4));
        // Hece ağırlığı: "iki" iki heceli; son kelime ("dört") uzatılır sayılır, bu yüzden 11.5 sn "iki"ye düşer.
        let (_, k, f) = locate(&ly, 11.5).unwrap();
        assert!(k == 1 && f >= 0.0 && f <= 1.0);
        // satırdan önce 10 sn boşluk: arada
        assert!(gap(&ly, 5.0).is_some());
        assert!(gap(&ly, 12.0).is_none());
    }

    #[test]
    fn parse_ytm_lyrics_synced_and_plain() {
        let synced = serde_json::json!({
            "source": "youtube",
            "synced": true,
            "lines": [
                {"t": 1.2, "end": 4.0, "text": "İlk satır"},
                {"t": 4.5, "end": 0.0, "text": "İkinci satır"}
            ]
        });
        let ly = parse_ytm_lyrics(synced).unwrap();
        assert!(ly.synced);
        assert_eq!(ly.source, "youtube");
        assert_eq!(ly.lines.len(), 2);
        assert!((ly.lines[0].t - 1.2).abs() < 0.001);
        assert!(ly.lines[1].end > ly.lines[1].t);

        let plain = serde_json::json!({
            "source": "youtube",
            "synced": false,
            "lines": [{"t": null, "end": null, "text": "Düz satır"}]
        });
        let ly2 = parse_ytm_lyrics(plain).unwrap();
        assert!(!ly2.synced);
        assert_eq!(ly2.lines.len(), 1);
    }

    #[test]
    fn parse_yt_json3_captions_skips_noise() {
        let body = r#"{
            "events": [
                {"tStartMs": 1000, "dDurationMs": 2000, "segs": [{"utf8": "[♪♪♪]"}]},
                {"tStartMs": 5000, "dDurationMs": 2000, "segs": [{"utf8": "[Music]"}]},
                {"tStartMs": 18640, "dDurationMs": 3240, "segs": [{"utf8": "♪ We're no strangers to love ♪"}]},
                {"tStartMs": 22640, "dDurationMs": 3100, "segs": [{"utf8": "You know the rules\nand so do I"}]},
                {"tStartMs": 26640, "dDurationMs": 3000, "segs": [{"utf8": "A full commitment's what I'm thinking of"}]},
                {"tStartMs": 30640, "dDurationMs": 3000, "segs": [{"utf8": "You wouldn't get this from any other guy"}]}
            ]
        }"#;
        let lines = parse_yt_json3(body).unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].text, "We're no strangers to love");
        assert!((lines[0].t - 18.64).abs() < 0.01);
        assert_eq!(lines[1].text, "You know the rules and so do I");
        assert_eq!(with_json3_fmt("https://yt.com/timedtext?v=1&fmt=srv3&lang=en"), "https://yt.com/timedtext?v=1&lang=en&fmt=json3");
    }

    #[test]
    fn video_title_detection() {
        let mk = |title: &str| TrackInfo {
            source: Source::Ytm,
            id: "x".into(),
            title: title.into(),
            artist: "A".into(),
            album: String::new(),
            duration: 210.0,
            thumb: String::new(),
            url: None,
        };
        assert!(looks_like_video(&mk("Never Gonna Give You Up (Official Video)")));
        assert!(looks_like_video(&mk("Şarkı (Resmi Klip)")));
        assert!(!looks_like_video(&mk("Never Gonna Give You Up")));
    }

    fn cap(lang: &str, asr: bool) -> crate::ytfast::CaptionTrack {
        crate::ytfast::CaptionTrack { lang: lang.into(), base_url: format!("u-{lang}-{asr}"), is_asr: asr }
    }

    #[test]
    fn caption_language_pick() {
        // F15: Türkçe şarkıda yalnız İngilizce manuel iz → çeviriyi söz diye gösterme
        let t = [cap("en", false), cap("tr", true)];
        assert!(pick_caption(&t, "Susamam Şanışer").is_err());
        // Türkçe manuel iz varsa sıradan bağımsız o seçilir
        let t = [cap("en", false), cap("tr", false), cap("tr", true)];
        assert_eq!(pick_caption(&t, "Susamam").unwrap().lang, "tr");
        // asr yok: başlıktaki harflerden tahmin
        let t = [cap("en", false), cap("tr-TR", false)];
        assert_eq!(pick_caption(&t, "Sığamıyorum Bengü").unwrap().lang, "tr-TR");
        // dil bilinmiyor: eski davranış, ilk manuel iz
        let t = [cap("en", false), cap("de", false)];
        assert_eq!(pick_caption(&t, "Never Gonna Give You Up").unwrap().lang, "en");
        // yalnız asr: hata
        assert!(pick_caption(&[cap("en", true)], "x").is_err());
    }
}
