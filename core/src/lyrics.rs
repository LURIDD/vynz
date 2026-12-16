//! Şarkı sözleri: veri türleri, LRCLIB araması, LRC ayrıştırma, satır/kelime ilerlemesi ve çeviri.
//! Unison (topluluk sözleri, https://unison.betterlyrics.org) önce sorulur; hece zamanlı TTML
//! gelirse karaoke dolumu tahmin yerine gerçek zamanlarla yapılır. Lisans gereği "Lyrics from
//! Unison" ve gönderen kişi bağlantılı gösterilir (bkz. Credit). `fetch` (Android) ayrıca YouTube
//! Music sözlerini sorar; masaüstü aynı sırayı altyazılarla birlikte kendi kurar (src/lyrics.rs).

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::model::{Source, TrackInfo};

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


/// Kelimenin söylenme ağırlığı: hece (ünlü) sayısı; ünlüsüz kelimeler 1 sayılır.
fn weight(w: &str) -> f32 {
    let vowels = w
        .chars()
        .filter(|c| "aeıioöuüâîûAEIİOÖUÜÂÎÛyàáäãèéêëìíòóôõùúû".contains(*c))
        .count() as f32;
    vowels.max(1.0) + 0.35
}


/// LRCLIB araması: zamanlı olan, sonra süresi en yakın sonuç. Dönüş: (söz, süre farkı sn).
/// `agent`: uygulamanın kimliği (LRCLIB istemciden tanımlayıcı bir User-Agent ister).
pub fn lrclib(t: &TrackInfo, agent: &str) -> Result<(Lyrics, f32), String> {
    // Önce virgülden önceki ad ("Simon & Garfunkel" bozulmasın), sonuç yoksa ilk sanatçı.
    let full = t.artist.split(',').next().unwrap_or("").trim();
    let mut items = lrclib_search(&t.title, full, agent)?;
    let first = first_artist(&t.artist);
    if items.is_empty() && first != full {
        items = lrclib_search(&t.title, first, agent)?;
    }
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


fn lrclib_search(title: &str, artist: &str, agent: &str) -> Result<Vec<Value>, String> {
    let mut resp = ureq::get("https://lrclib.net/api/search")
        .query("track_name", title)
        .query("artist_name", artist)
        .header("User-Agent", agent)
        .call()
        .map_err(|e| format!("LRCLIB: {e}"))?;
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

/// İlk sanatçı. YouTube Music sanatçıları içerik diline göre birleştirir ("A & B", "A ve B",
/// "A, B ve C"); LRCLIB birleşik adla arayınca sonuç bulamıyor.
pub fn first_artist(artist: &str) -> &str {
    [",", " & ", " ve ", " and ", " x ", " feat. ", " ft. "]
        .iter()
        .fold(artist, |a, sep| a.split(sep).next().unwrap_or(a))
        .trim()
}

const YTM: &str = "https://music.youtube.com";

/// YouTube Music'in kendi sözleri (hesapsız). Parça kimliğiyle sorulur; adı başka alfabeyle yazılan
/// şarkılar LRCLIB'de adla bulunamazken burada bulunur. Zaman bilgisini yalnız ANDROID_MUSIC
/// istemcisi alır, WEB_REMIX düz metin verir.
pub fn from_youtube(id: &str) -> Result<Lyrics, String> {
    let next = ytm_post("next", "WEB_REMIX", "1.20261118.01.00", json!({ "videoId": id }))?;
    let page = lyrics_page(&next).ok_or("YouTube Music: söz yok")?;
    parse_youtube(&ytm_post("browse", "ANDROID_MUSIC", "7.21.50", json!({ "browseId": page }))?)
}

fn ytm_post(endpoint: &str, client: &str, version: &str, mut body: Value) -> Result<Value, String> {
    body["context"] = json!({ "client": { "clientName": client, "clientVersion": version, "hl": "en", "gl": "US" } });
    let http: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let mut resp = http
        .post(format!("{YTM}/youtubei/v1/{endpoint}?prettyPrint=false"))
        .header("Content-Type", "application/json")
        .header("User-Agent", "Mozilla/5.0")
        .header("Origin", YTM)
        .send(body.to_string())
        .map_err(|e| format!("YouTube Music: {e}"))?;
    let text = resp.body_mut().with_config().limit(8 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// `next` yanıtındaki "Şarkı Sözleri" sekmesinin sayfa kimliği; sözü olmayan şarkıda yoktur.
fn lyrics_page(next: &Value) -> Option<&str> {
    next.pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")?
        .as_array()?
        .iter()
        .filter_map(|t| t.pointer("/tabRenderer/endpoint/browseEndpoint/browseId")?.as_str())
        .find(|id| id.starts_with("MPLY"))
}

/// Anahtarın ağaçtaki ilk değeri (yanıtın sarmalayıcıları istemci sürümüyle değişebiliyor).
fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).or_else(|| m.values().find_map(|x| find_key(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find_key(x, key)),
        _ => None,
    }
}

/// Söz sayfası: satırların hepsinde `cueRange` varsa zamanlı, yoksa düz metin.
fn parse_youtube(v: &Value) -> Result<Lyrics, String> {
    let plain = |text: &str| Line { t: 0.0, end: 0.0, text: text.trim().to_string(), words: Vec::new() };
    let ms = |l: &Value, k: &str| {
        let x = l.get("cueRange")?.get(k)?;
        x.as_str().and_then(|s| s.parse::<f32>().ok()).or_else(|| x.as_f64().map(|n| n as f32)).map(|n| n / 1000.0)
    };
    let (mut lines, mut synced) = (Vec::new(), false);
    if let Some(rows) = find_key(v, "timedLyricsData").and_then(Value::as_array) {
        let rows: Vec<(&str, &Value)> = rows
            .iter()
            .filter_map(|l| Some((l.get("lyricLine")?.as_str()?, l)))
            .filter(|(s, _)| !s.trim().is_empty())
            .collect();
        synced = !rows.is_empty() && rows.iter().all(|(_, l)| ms(l, "startTimeMilliseconds").is_some());
        for (text, l) in rows {
            let mut line = plain(text);
            if synced {
                line.t = ms(l, "startTimeMilliseconds").unwrap_or(0.0);
                line.end = ms(l, "endTimeMilliseconds").unwrap_or(0.0);
            }
            lines.push(line);
        }
    } else if let Some(runs) = find_key(v, "musicDescriptionShelfRenderer").and_then(|s| s.pointer("/description/runs")?.as_array()) {
        let text: String = runs.iter().filter_map(|r| r.get("text")?.as_str()).collect();
        lines = text.lines().filter(|l| !l.trim().is_empty()).map(plain).collect();
    }
    if lines.is_empty() {
        return Err("YouTube Music: söz yok".into());
    }
    if synced {
        fill_ends(&mut lines);
    }
    Ok(Lyrics { synced, source: "YouTube Music".into(), lines, credit: None })
}

/// Sözü getir: Unison, YouTube Music, LRCLIB sırasıyla ilk zamanlı olan; hiçbirinde zamanlı yoksa
/// aynı sırayla ilk düz metin. `cache_dir`: Unison ETag önbelleği (yoksa önbelleksiz).
pub fn fetch(t: &TrackInfo, agent: &str, cache_dir: Option<&Path>) -> Result<Lyrics, String> {
    let mut plain = match from_unison(t, agent, cache_dir) {
        Ok(l) if l.synced => return Ok(l),
        Ok(l) => Some(l),
        Err(_) => None,
    };
    if t.source == Source::Ytm && !t.id.is_empty() {
        match from_youtube(&t.id) {
            Ok(l) if l.synced => return Ok(l),
            Ok(l) => plain = plain.or(Some(l)),
            Err(_) => {}
        }
    }
    match lrclib(t, agent) {
        Ok((l, _)) if l.synced => Ok(l),
        other => match plain {
            Some(p) => Ok(p),
            None => other.map(|(l, _)| l),
        },
    }
}

/// Unison'dan sözü getir. YouTube kimliği varsa onunla, yoksa şarkı+sanatçı+süre ile.
/// Yanıt ETag'iyle diske yazılır; sonraki istekte If-None-Match gönderilir (304 = önbellek).
/// 404 gelirse önbellek silinir (Unison'dan kaldırılan söz bizde de kalmasın).
pub fn from_unison(t: &TrackInfo, agent: &str, cache_dir: Option<&Path>) -> Result<Lyrics, String> {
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
    let path = cache_dir.map(|d| d.join(format!("{key}.json")));
    let cached: Option<Value> = path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok());
    let etag = cached.as_ref().and_then(|c| c.get("etag")).and_then(Value::as_str).map(str::to_string);

    let http: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let mut req = http.get(format!("{UNISON}/lyrics")).header("User-Agent", agent);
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
                if let (Some(p), true) = (&path, variant == "primary" && !new_etag.is_empty()) {
                    if let Some(d) = p.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let _ = std::fs::write(p, serde_json::json!({"etag": new_etag, "data": data}).to_string());
                }
                data
            }
            404 => {
                if let Some(p) = &path {
                    let _ = std::fs::remove_file(p);
                }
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
pub fn fill_ends(lines: &mut [Line]) {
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
    fn youtube_lyrics_page_and_lines() {
        let next = json!({"contents": {"singleColumnMusicWatchNextResultsRenderer": {"tabbedRenderer": {"watchNextTabbedResultsRenderer": {"tabs": [
            {"tabRenderer": {"title": "Sıradaki"}},
            {"tabRenderer": {"endpoint": {"browseEndpoint": {"browseId": "MPLYt_abc-1"}}}},
            {"tabRenderer": {"endpoint": {"browseEndpoint": {"browseId": "MPTRt_abc-1"}}}}
        ]}}}}});
        assert_eq!(lyrics_page(&next), Some("MPLYt_abc-1"));
        assert_eq!(lyrics_page(&json!({})), None);

        let page = |rows: Value| json!({"contents": {"x": {"lyricsData": {"timedLyricsData": rows}}}});
        let l = parse_youtube(&page(json!([
            {"lyricLine": "♪", "cueRange": {"startTimeMilliseconds": "0", "endTimeMilliseconds": "18570"}},
            {"lyricLine": "زودت الأدرينالين", "cueRange": {"startTimeMilliseconds": "22990", "endTimeMilliseconds": "25680"}}
        ]))).unwrap();
        assert!(l.synced && l.lines.len() == 2);
        assert!((l.lines[1].t - 22.99).abs() < 0.001 && (l.lines[1].end - 25.68).abs() < 0.001);

        let l = parse_youtube(&page(json!([{"lyricLine": "We're no strangers to love"}, {"lyricLine": " "}]))).unwrap();
        assert!(!l.synced && l.lines.len() == 1);
        let l = parse_youtube(&json!({"a": [{"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "bir\r\n\r\niki"}]}}}]})).unwrap();
        assert_eq!(l.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["bir", "iki"]);
        assert!(parse_youtube(&json!({})).is_err());
    }

    /// Ağ ister: `cargo test -p vynz-core youtube_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn youtube_live() {
        for id in ["S3xwhUjfnCs", "Ydadzdo05ww", "8TzCqxwx0f4", "gHYhVQhYEVI", "3NNhrqHZqlI", "xtxjm7ciwmc", "OIHlzvEKncQ", "Qncea8NtFAE", "dQw4w9WgXcQ"] {
            let l = from_youtube(id).unwrap();
            println!("{id} zamanlı={} {} satır: {}", l.synced, l.lines.len(), l.lines[1].text);
        }
        assert!(from_youtube("S3xwhUjfnCs").unwrap().synced);
    }

    #[test]
    fn first_artist_joiners() {
        assert_eq!(first_artist("Tiësto ve Ava Max"), "Tiësto");
        assert_eq!(first_artist("Tiësto & Ava Max"), "Tiësto");
        assert_eq!(first_artist("A, B ve C"), "A");
        assert_eq!(first_artist("Lil Nas X"), "Lil Nas X");
        assert_eq!(first_artist("Simon & Garfunkel"), "Simon");
    }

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
}
