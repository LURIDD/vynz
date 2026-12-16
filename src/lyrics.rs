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
use vynz_core::lyrics::{fill_ends, parse_lrc};
pub use vynz_core::lyrics::{dir, gap, progress, song_rtl, translate, word_spans, Credit, Line, Lyrics, Progress, Word};

/// Uygulamanın kimliği (Unison ve LRCLIB istekleri için).
pub const USER_AGENT: &str = concat!("Vynz/", env!("CARGO_PKG_VERSION"), " (https://github.com/LURIDD/vynz)");
const UNISON: &str = "https://unison.betterlyrics.org";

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
            return match vynz_core::lyrics::lrclib(t, USER_AGENT) {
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
    match vynz_core::lyrics::lrclib(t, USER_AGENT) {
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

/// Altyazıdaki sahne etiketleri (`[Music]`, `[موسيقى]`, `(Applause)`); karşılaştırma küçük harfle.
const CAPTION_TAGS: &[&str] = &[
    "music", "müzik", "muzik", "applause", "alkış", "alkis", "cheering", "laughter", "instrumental",
    "enstrümantal", "موسيقى", "موسيقي", "تصفيق", "ضحك", "música", "musica", "aplausos", "risas", "risos",
    "musique", "applaudissements", "rires", "musik", "applaus", "gelächter", "музыка", "аплодисменты", "смех",
    "موسیقی", "musica strumentale", "音楽", "拍手", "음악", "박수",
];

fn is_tag_word(inner: &str) -> bool {
    let w: String = inner
        .chars()
        .filter(|c| !matches!(c, '♪' | '♫' | '♬' | '🎵' | '🎶'))
        .collect::<String>()
        .trim()
        .to_lowercase();
    w.is_empty() || CAPTION_TAGS.contains(&w.as_str())
}

/// Satırdaki `[...]` / `(...)` sahne etiketlerini çıkar (satır içinde de olabilir: "söz [موسيقى]").
fn strip_caption_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(['[', '(']) {
        let close = if rest[i..].starts_with('[') { ']' } else { ')' };
        match rest[i + 1..].find(close) {
            Some(j) if is_tag_word(&rest[i + 1..i + 1 + j]) => {
                out.push_str(&rest[..i]);
                rest = &rest[i + 1 + j + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Yalnız müzik notası veya sahne açıklaması içeren altyazı satırlarını ayıkla (`[Music]`, `[♪♪♪]`, `♪`).
fn is_caption_noise(s: &str) -> bool {
    !strip_caption_tags(s)
        .chars()
        .any(|c| !matches!(c, '♪' | '♫' | '♬' | '🎵' | '🎶' | '[' | ']' | '(' | ')') && !c.is_whitespace())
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
        let clean = strip_caption_tags(&clean);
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
/// Dil biliniyor ama o dilde manuel iz yoksa çeviri göstermemek için hata döner.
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
        None if manual.len() == 1 => Ok(manual[0]),
        // Çok dilli çeviri paketi: ilk iz rastgele bir dil (çoğunlukla Arapça). Latin harfli başlıkta
        // İngilizce iz alınır, o da yoksa altyazı kullanılmaz.
        None if text.is_ascii() => manual.into_iter().find(|c| lang_base(&c.lang) == "en").ok_or_else(|| "şarkının dili belirsiz".into()),
        None => Err("şarkının dili belirsiz".into()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use vynz_core::lyrics::locate;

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
    fn caption_tags_are_stripped_in_any_language_and_inline() {
        assert!(is_caption_noise("[Music]"));
        assert!(is_caption_noise("[موسيقى]"));
        assert!(is_caption_noise("♪ [♪♪♪] ♪"));
        assert!(is_caption_noise("(Applause) [Music]"));
        assert_eq!(strip_caption_tags("السيفون و لو في شيلة انا حمال [موسيقى]"), "السيفون و لو في شيلة انا حمال");
        assert_eq!(strip_caption_tags("[Music] hold on (yeah)"), "hold on (yeah)");
        assert_eq!(strip_caption_tags("broken [bracket"), "broken [bracket");
        assert!(!is_caption_noise("(Ooh)"));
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
        // dil bilinmiyor: ilk iz (Arapça) değil, Latin harfli başlıkta İngilizce (RWBY "White" Trailer)
        let t = [cap("ar", false), cap("zh-CN", false), cap("en", false), cap("de", false)];
        assert_eq!(pick_caption(&t, "RWBY \"White\" Trailer | Rooster Teeth RWBY").unwrap().lang, "en");
        // belirsiz ve İngilizce yok: altyazı kullanılmaz; tek iz varsa o alınır
        assert!(pick_caption(&[cap("hi", false), cap("ja", false)], "Shinunoga E Wa").is_err());
        assert_eq!(pick_caption(&[cap("ja", false)], "Shinunoga E Wa").unwrap().lang, "ja");
        let t = [cap("en", false), cap("de", false)];
        assert_eq!(pick_caption(&t, "Never Gonna Give You Up").unwrap().lang, "en");
        // yalnız asr: hata
        assert!(pick_caption(&[cap("en", true)], "x").is_err());
    }
}
