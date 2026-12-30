//! Şarkı sözleri: veri türleri, ortak paralel çözümleme (`resolve`), disk önbelleği,
//! Unison, YouTube Music, LRCLIB (`/api/get` + puanlı `/api/search`), YouTube manuel altyazı,
//! LRC/TTML/json3 ayrıştırma, satır/kelime ilerlemesi ve çeviri.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::model::{Source, TrackInfo};
use crate::ytfast::{self, CaptionTrack, ResolveError};

const UNISON: &str = "https://unison.betterlyrics.org";
const YTM: &str = "https://music.youtube.com";

/// Önbellek dosya biçimi sürümü.
const CACHE_VERSION: u32 = 1;
/// Bulunan söz son kullanımdan 30 gün sonra silinir.
const CACHE_FOUND_TTL_SECS: u64 = 30 * 24 * 3600;
/// Söz yok / enstrümantal 1 gün saklanır.
const CACHE_NEGATIVE_TTL_SECS: u64 = 24 * 3600;
/// Disk önbelleği üst dosya sınırı.
const CACHE_MAX_FILES: usize = 2000;
/// Elde gösterilecek bir söz varken bir fazda en fazla bu kadar beklenir.
pub const DEFAULT_PHASE_TIMEOUT: Duration = Duration::from_millis(3500);
/// Henüz hiçbir söz yokken üst sınır: yavaş bağlantıda art arda iki istek 3,5 saniyeye sığmaz.
pub const DEFAULT_PHASE_MAX: Duration = Duration::from_secs(8);
/// ETag'i olmayan (yalnız Unison'un birincil kaydında var) sözler bu süreden sonra arka planda yeniden aranır.
const CACHE_REFRESH_SECS: u64 = 7 * 24 * 3600;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Gerçek zamanlı kelime: hecelerinin (başlangıç, bitiş, harf sayısı) listesi.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Word {
    pub t: f32,
    pub end: f32,
    pub syl: Vec<(f32, f32, usize)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    pub t: f32,
    pub end: f32,
    pub text: String,
    /// Hece/kelime zamanlı sözlerde dolu; sayısı `text.split_whitespace()` ile aynıdır.
    pub words: Vec<Word>,
    /// İkinci şarkıcı (düet) satırı; eski disk önbelleklerinde varsayılan false.
    #[serde(default)]
    pub duet: bool,
}

/// Unison sözleri için zorunlu atıf.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credit {
    /// Gönderen kişinin görünen adı
    pub user: String,
    /// https://unison.betterlyrics.org/song/<videoId>
    pub song_url: String,
    /// https://unison.betterlyrics.org/curator/<keyId>
    pub user_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lyrics {
    pub synced: bool,
    pub source: String,
    pub lines: Vec<Line>,
    pub credit: Option<Credit>,
}

/// Zamanlama düzeyi (iyileşme kıyaslaması için).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TimingKind {
    Plain,
    LineSynced,
    WordSynced,
}

impl Lyrics {
    pub fn timing_kind(&self) -> TimingKind {
        if !self.synced {
            TimingKind::Plain
        } else if self.lines.iter().any(|l| !l.words.is_empty()) {
            TimingKind::WordSynced
        } else {
            TimingKind::LineSynced
        }
    }

    /// Yalnız gerçek yükseltmede true (düz → satır zamanlı → kelime zamanlı).
    pub fn is_upgrade_over(&self, prev: &Lyrics) -> bool {
        self.timing_kind() > prev.timing_kind()
    }
}

/// Ortak söz arama sonucu.
#[derive(Clone, Debug)]
pub enum FetchOutcome {
    Found(Lyrics),
    Instrumental,
    NotFound,
    TransientError(String),
}

/// Tekil kaynak hatası: söz yok vs. geçici bağlantı/zaman aşımı hatası.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    NotFound(String),
    Transient(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(s) | Self::Transient(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for FetchError {}

impl FetchError {
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::Transient(_))
    }
}

/// `resolve` seçenekleri.
#[derive(Clone, Debug)]
pub struct FetchOptions<'a> {
    pub user_agent: &'a str,
    /// Söz disk önbelleği klasörü (ör. `cache_dir/lyrics`). `None` ise disk önbelleği kapalı.
    pub cache_dir: Option<&'a Path>,
    /// Elde söz varken faz başına bekleme (varsayılan 3,5 sn).
    pub phase_timeout: Duration,
    /// Hiç söz yokken faz başına üst sınır (varsayılan 8 sn).
    pub phase_max: Duration,
    /// YouTube manuel altyazıları etkin mi (varsayılan true).
    pub enable_captions: bool,
}

impl<'a> FetchOptions<'a> {
    pub fn new(user_agent: &'a str, cache_dir: Option<&'a Path>) -> Self {
        Self {
            user_agent,
            cache_dir,
            phase_timeout: DEFAULT_PHASE_TIMEOUT,
            phase_max: DEFAULT_PHASE_MAX,
            enable_captions: true,
        }
    }
}

/// Parça sınıflandırması ve temizlenmiş arama varyantları.
#[derive(Clone, Debug, Default)]
pub struct TrackClass {
    pub is_video: bool,
    pub is_live: bool,
    pub is_speed_remix: bool,
    /// Hızı ya da perdesi değişmiş sürüm: özgün kaydın zamanlaması hiçbir koşulda uymaz.
    pub is_tempo_changed: bool,
    pub is_cover: bool,
    pub is_inst_hint: bool,
    pub cover_target_lang: Option<&'static str>,
    pub title_variants: Vec<String>,
    pub artist_variants: Vec<String>,
}

/// Yazı sistemi (alfabe) algılaması.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Latin,
    Japanese,
    Korean,
    Arabic,
    Cyrillic,
    Cjk,
    Hebrew,
    Greek,
    Thai,
    Devanagari,
}

impl Script {
    pub fn is_non_latin(self) -> bool {
        self != Self::Latin
    }

    pub fn to_lang(self) -> Option<&'static str> {
        match self {
            Self::Japanese => Some("ja"),
            Self::Korean => Some("ko"),
            Self::Arabic => Some("ar"),
            Self::Cyrillic => Some("ru"),
            Self::Hebrew => Some("he"),
            Self::Greek => Some("el"),
            Self::Thai => Some("th"),
            Self::Devanagari => Some("hi"),
            Self::Cjk => Some("zh"),
            Self::Latin => None,
        }
    }
}

// ---------------------------------------------------------------- Normalizasyon & Sınıflandırma

/// Unicode sadeleştirme: küçük harf, tam genişlik ASCII → ASCII, aksan katlama.
/// CJK, Kana, Hangul, Arapça, Kiril vb. korunur.
pub fn normalize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for raw in s.chars() {
        // Tam genişlik ASCII ve tam genişlik boşluk
        let c = match raw {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(raw as u32 - 0xFEE0).unwrap_or(raw),
            _ => raw,
        };
        // Kombine diakritikler (özellikle Türkçe İ → i + \u{0307})
        if ('\u{0300}'..='\u{036F}').contains(&c) {
            continue;
        }
        for lc in c.to_lowercase() {
            if ('\u{0300}'..='\u{036F}').contains(&lc) {
                continue;
            }
            let mapped = match lc {
                'ç' => Some("c"),
                'ğ' => Some("g"),
                'ı' => Some("i"),
                'ö' | 'ó' | 'ò' | 'ô' | 'õ' | 'ø' => Some("o"),
                'ş' => Some("s"),
                'ü' | 'ú' | 'ù' | 'û' => Some("u"),
                'â' | 'á' | 'à' | 'ä' | 'ã' | 'å' => Some("a"),
                'î' | 'í' | 'ì' | 'ï' => Some("i"),
                'é' | 'è' | 'ê' | 'ë' => Some("e"),
                'ñ' => Some("n"),
                'ý' | 'ÿ' => Some("y"),
                'ß' => Some("ss"),
                'ё' => Some("е"),
                'й' => Some("и"),
                _ => None,
            };
            if let Some(m) = mapped {
                out.push_str(m);
                prev_space = false;
            } else if lc.is_alphanumeric() {
                out.push(lc);
                prev_space = false;
            } else if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Metindeki baskın yazı sistemini algılar.
/// `for_lyrics`: söz metninde küçük Latin etiketlerin (ör. "[Chorus]") baskınlığı bozmaması için.
pub fn detect_script(text: &str, for_lyrics: bool) -> Option<Script> {
    let mut kana = 0usize;
    let mut han = 0usize;
    let mut hangul = 0usize;
    let mut arabic = 0usize;
    let mut cyrillic = 0usize;
    let mut hebrew = 0usize;
    let mut greek = 0usize;
    let mut thai = 0usize;
    let mut devanagari = 0usize;
    let mut latin = 0usize;

    for c in text.chars() {
        let u = c as u32;
        match u {
            0x3040..=0x309F | 0x30A0..=0x30FF | 0x31F0..=0x31FF => kana += 1,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => han += 1,
            0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => hangul += 1,
            0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => arabic += 1,
            0x0400..=0x04FF => cyrillic += 1,
            0x0590..=0x05FF => hebrew += 1,
            0x0370..=0x03FF => greek += 1,
            0x0E00..=0x0E7F => thai += 1,
            0x0900..=0x097F => devanagari += 1,
            _ if c.is_ascii_alphabetic() || (0x00C0..=0x024F).contains(&u) => latin += 1,
            _ => {}
        }
    }

    let japanese = if kana > 0 { kana + han } else { 0 };
    let cjk = if kana == 0 { han } else { 0 };
    let non_latin_counts = [
        (Script::Japanese, japanese),
        (Script::Korean, hangul),
        (Script::Arabic, arabic),
        (Script::Cyrillic, cyrillic),
        (Script::Cjk, cjk),
        (Script::Hebrew, hebrew),
        (Script::Greek, greek),
        (Script::Thai, thai),
        (Script::Devanagari, devanagari),
    ];
    let (best_script, best_count) = non_latin_counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .unwrap_or((Script::Latin, 0));

    let total = latin + kana + han + hangul + arabic + cyrillic + hebrew + greek + thai + devanagari;
    if total == 0 {
        return None;
    }
    if best_count > 0 {
        if !for_lyrics {
            // Başlık/sanatçıda tek bir kana/hangul/arapça/kiril harf bile güçlü işarettir.
            return Some(best_script);
        }
        // Söz metninde en az %15 ya da 8+ harf kendi alfabesindeyse (ör. Japonca şarkıda İngilizce nakarat).
        if best_count >= 8 || best_count * 100 >= total * 15 {
            return Some(best_script);
        }
    }
    if latin > 0 {
        Some(Script::Latin)
    } else {
        None
    }
}

fn lyrics_text_sample(l: &Lyrics) -> String {
    l.lines.iter().take(40).map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ")
}

fn lyrics_script(l: &Lyrics) -> Option<Script> {
    detect_script(&lyrics_text_sample(l), true)
}

/// Kelime sınırına duyarlı küçük harfli alt dize kontrolü.
fn contains_word_phrase(haystack_norm: &str, phrase: &str) -> bool {
    let padded_h = format!(" {haystack_norm} ");
    let padded_p = format!(" {phrase} ");
    padded_h.contains(&padded_p)
}

/// Parantez içi gürültü mü? (Resmî video, remaster, feat., live vb.)
fn is_noise_paren(inner: &str) -> bool {
    let norm = normalize_text(inner);
    if norm.is_empty() {
        return true;
    }
    const NOISE_PHRASES: &[&str] = &[
        "official", "video", "audio", "lyric", "lyrics", "mv", "m v", "hd", "4k",
        "remaster", "remastered", "live", "feat", "ft", "prod", "sped up", "speed up",
        "slowed", "reverb", "nightcore", "8d", "pitched", "remix", "mashup", "vip mix",
        "version", "ver", "explicit", "clean", "bonus", "radio edit", "klip", "resmi klip",
        "canli", "konser", "concert", "akustik", "acoustic", "cover", "visualizer",
        "ao vivo", "en vivo", "unplugged", "tiny desk", "colors show", "session",
        "performance", "clip", "clip officiel", "video oficial", "clipe oficial",
        "instrumental", "karaoke", "off vocal", "minus one", "backing track", "edit",
        "extended", "deluxe", "mono", "stereo", "soundtrack", "from the", "ost",
        "ライブ", "라이브", "뮤직비디오", "カバー", "커버",
    ];
    NOISE_PHRASES.iter().any(|p| contains_word_phrase(&norm, p) || norm.contains(p) && p.len() >= 5)
}

/// Gürültü parantezlerini çıkarır; anlamlı (ör. çift dilli) parantez içlerini de alternatif olarak döner.
fn strip_noise_brackets(s: &str) -> (String, Vec<String>) {
    let mut main = String::with_capacity(s.len());
    let mut extras = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        let close = match open {
            '(' => Some(')'),
            '[' => Some(']'),
            '【' => Some('】'),
            '（' => Some('）'),
            _ => None,
        };
        if let Some(cl) = close {
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == cl) {
                let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                let trimmed = inner.trim();
                if !is_noise_paren(trimmed) && !trimmed.is_empty() {
                    extras.push(trimmed.to_string());
                }
                main.push(' ');
                i += rel + 2;
                continue;
            }
        }
        main.push(open);
        i += 1;
    }
    let clean = main.split_whitespace().collect::<Vec<_>>().join(" ");
    (clean, extras)
}

/// Başlık sonundaki "feat. ...", "// slowed...", "| ..." eklerini kırp.
fn strip_trailing_noise(s: &str) -> String {
    let mut cur = s.trim().to_string();
    for sep in [" // ", "//", " | "] {
        if let Some((left, right)) = cur.split_once(sep) {
            if !left.trim().is_empty() && (is_noise_paren(right) || sep == " // " || sep == "//") {
                cur = left.trim().to_string();
            }
        }
    }
    // Parantezsiz " feat. X" / " ft. X"
    let low = cur.to_lowercase();
    for marker in [" feat. ", " feat ", " ft. ", " ft "] {
        if let Some(idx) = low.find(marker) {
            if idx > 0 {
                cur = cur[..idx].trim().to_string();
                break;
            }
        }
    }
    cur
}

fn push_unique(vec: &mut Vec<String>, s: String) {
    let t = s.trim();
    if t.is_empty() {
        return;
    }
    let norm = normalize_text(t);
    if norm.is_empty() {
        return;
    }
    if !vec.iter().any(|x| normalize_text(x) == norm) {
        vec.push(t.to_string());
    }
}

/// Parçayı sürüm bayraklarına göre sınıflandır ve temiz başlık/sanatçı varyantlarını çıkar.
pub fn classify_track(t: &TrackInfo) -> TrackClass {
    let mut cls = TrackClass::default();
    let title_low = t.title.to_lowercase();
    let title_norm = normalize_text(&t.title);
    let combined_norm = normalize_text(&format!("{} {}", t.title, t.artist));

    const SPEED_REMIX: &[&str] = &[
        "sped up", "speed up", "slowed", "nightcore", "reverb", "8d", "pitched",
        "remix", "mashup", "vip mix",
    ];
    cls.is_speed_remix = SPEED_REMIX.iter().any(|m| contains_word_phrase(&title_norm, m));
    const TEMPO_CHANGED: &[&str] = &["sped up", "speed up", "slowed", "nightcore", "pitched"];
    cls.is_tempo_changed = TEMPO_CHANGED.iter().any(|m| contains_word_phrase(&title_norm, m));

    const LIVE_MARKERS: &[&str] = &[
        "live", "canli", "konser", "concert", "ao vivo", "en vivo",
        "unplugged", "tiny desk", "colors show", "stadium", "session",
    ];
    cls.is_live = LIVE_MARKERS.iter().any(|m| contains_word_phrase(&title_norm, m))
        || title_low.contains("ライブ")
        || title_low.contains("라이브");

    const VIDEO_MARKERS: &[&str] = &[
        "official video", "official music video", "music video", "resmi klip",
        "klip", "official mv", "m v", "video oficial", "clipe oficial", "mv",
    ];
    cls.is_video = VIDEO_MARKERS.iter().any(|m| contains_word_phrase(&title_norm, m))
        || title_low.contains("(mv)")
        || title_low.contains("[mv]")
        || title_low.contains("m/v")
        || title_low.contains("뮤직비디오");

    const COVER_MARKERS: &[&str] = &["cover", "akustik", "acoustic"];
    cls.is_cover = COVER_MARKERS.iter().any(|m| contains_word_phrase(&title_norm, m))
        || title_low.contains("カバー")
        || title_low.contains("커버");

    if cls.is_cover {
        if contains_word_phrase(&combined_norm, "english cover") || contains_word_phrase(&combined_norm, "eng cover") {
            cls.cover_target_lang = Some("en");
        } else if contains_word_phrase(&combined_norm, "turkce cover") || contains_word_phrase(&combined_norm, "turkish cover") {
            cls.cover_target_lang = Some("tr");
        } else if contains_word_phrase(&combined_norm, "spanish cover") || contains_word_phrase(&combined_norm, "espanol cover") {
            cls.cover_target_lang = Some("es");
        }
    }

    const INST_MARKERS: &[&str] = &[
        "instrumental", "karaoke", "off vocal", "minus one", "backing track",
        "piano solo", "cello solo",
    ];
    cls.is_inst_hint = INST_MARKERS.iter().any(|m| contains_word_phrase(&title_norm, m));

    // Sanatçı varyantları
    let clean_artist = t
        .artist
        .trim()
        .strip_suffix(" - Topic")
        .or_else(|| t.artist.trim().strip_suffix("VEVO"))
        .unwrap_or(t.artist.trim())
        .trim();
    push_unique(&mut cls.artist_variants, clean_artist.to_string());
    if clean_artist != t.artist.trim() {
        push_unique(&mut cls.artist_variants, t.artist.trim().to_string());
    }
    for part in split_artists(clean_artist) {
        push_unique(&mut cls.artist_variants, part);
    }

    // Başlık temizleme
    let (no_paren, paren_extras) = strip_noise_brackets(&t.title);
    let cleaned = strip_trailing_noise(&no_paren);

    // Kanal / "Sol - Sağ" ayrıştırma veya çift dilli tireli başlık ("うっせぇわ - Usseewa")
    for sep in [" - ", " — ", " – "] {
        if let Some((left, right)) = cleaned.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                let l_norm = normalize_text(l);
                let r_norm = normalize_text(r);
                let artist_norm = normalize_text(clean_artist);
                let artist_in_title = !artist_norm.is_empty() && (l_norm.contains(&artist_norm) || r_norm.contains(&artist_norm));
                let l_script = detect_script(l, false);
                let r_script = detect_script(r, false);
                if l_script.is_some() && r_script.is_some() && l_script != r_script {
                    // Çift dilli başlık: "うっせぇわ - Usseewa"
                    push_unique(&mut cls.title_variants, l.to_string());
                    push_unique(&mut cls.title_variants, r.to_string());
                } else if artist_in_title {
                    // Başlıkta sanatçı adı geçiyor: "Felaket - Zeynep Bastık" veya "Adele - Hello"
                    if l_norm.contains(&artist_norm) {
                        push_unique(&mut cls.title_variants, r.to_string());
                    } else {
                        push_unique(&mut cls.title_variants, l.to_string());
                    }
                } else if cls.is_live || cls.is_video || cls.is_cover || cls.is_speed_remix {
                    // Kanal adı farklı, "Sanatçı - Şarkı" kalıbı
                    push_unique(&mut cls.title_variants, r.to_string());
                    push_unique(&mut cls.artist_variants, l.to_string());
                    for part in split_artists(l) {
                        push_unique(&mut cls.artist_variants, part);
                    }
                }
            }
            break;
        }
    }

    // Klasik müzik "Besteci: Eser"
    if let Some((left, right)) = cleaned.split_once(':') {
        let l_norm = normalize_text(left);
        let a_norm = normalize_text(clean_artist);
        if !l_norm.is_empty() && !right.trim().is_empty() && (a_norm.contains(&l_norm) || l_norm.contains(&a_norm)) {
            push_unique(&mut cls.title_variants, right.trim().to_string());
        }
    }

    push_unique(&mut cls.title_variants, cleaned);
    for extra in paren_extras {
        push_unique(&mut cls.title_variants, extra);
    }
    push_unique(&mut cls.title_variants, t.title.clone());

    cls
}

fn split_artists(artist: &str) -> Vec<String> {
    let mut parts = vec![artist.to_string()];
    for sep in [",", " & ", " ve ", " and ", " e ", " y ", " и ", " و ", " feat. ", " ft. ", " x ", " × ", "/"] {
        let mut next = Vec::new();
        for p in parts {
            for sub in p.split(sep) {
                let s = sub.trim();
                if !s.is_empty() {
                    next.push(s.to_string());
                }
            }
        }
        parts = next;
    }
    parts
}

/// İlk sanatçı. YouTube Music sanatçıları içerik diline göre birleştirir ("A & B", "A ve B",
/// "A, B ve C"); LRCLIB birleşik adla arayınca sonuç bulamıyor.
pub fn first_artist(artist: &str) -> &str {
    [",", " & ", " ve ", " and ", " x ", " feat. ", " ft. "]
        .iter()
        .fold(artist, |a, sep| a.split(sep).next().unwrap_or(a))
        .trim()
}

// ---------------------------------------------------------------- Eşleşme Puanı

fn levenshtein_sim(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let max_len = a.len().max(b.len());
    if max_len == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    1.0 - (prev[b.len()] as f32 / max_len as f32)
}

fn token_jaccard(a: &str, b: &str) -> f32 {
    let sa: HashSet<&str> = a.split_whitespace().collect();
    let sb: HashSet<&str> = b.split_whitespace().collect();
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    let inter = sa.intersection(&sb).count() as f32;
    let union = sa.union(&sb).count() as f32;
    inter / union
}

/// İki metin arasındaki benzerlik (0..1).
pub fn str_sim(a: &str, b: &str) -> f32 {
    let na = normalize_text(a);
    let nb = normalize_text(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let min_chars = na.chars().count().min(nb.chars().count());
    let contain_bonus: f32 = if min_chars >= 4 && (na.contains(&nb) || nb.contains(&na)) {
        0.90
    } else {
        0.0
    };
    let char_sim = levenshtein_sim(&na, &nb);
    let tok_sim = token_jaccard(&na, &nb);
    contain_bonus.max(0.55 * char_sim + 0.45 * tok_sim)
}

/// Aday puanlaması: `(score, t_sim, a_sim, dur_diff)`.
pub fn score_match(cls: &TrackClass, track_dur: f32, cand_title: &str, cand_artist: &str, cand_dur: f32) -> (f32, f32, f32, Option<f32>) {
    let (cand_t_clean, cand_t_extras) = strip_noise_brackets(cand_title);
    let mut cand_titles = vec![cand_title.to_string(), strip_trailing_noise(&cand_t_clean)];
    cand_titles.extend(cand_t_extras);

    let mut t_sim = 0.0f32;
    for tv in &cls.title_variants {
        for ct in &cand_titles {
            t_sim = t_sim.max(str_sim(tv, ct));
        }
    }

    let mut cand_artists = vec![cand_artist.to_string()];
    cand_artists.extend(split_artists(cand_artist));
    let mut a_sim = 0.0f32;
    for av in &cls.artist_variants {
        for ca in &cand_artists {
            a_sim = a_sim.max(str_sim(av, ca));
        }
    }

    let dur_diff = if track_dur > 0.0 && cand_dur > 0.0 {
        Some((cand_dur - track_dur).abs())
    } else {
        None
    };
    let d_score = match dur_diff {
        Some(d) if d <= 3.0 => 1.0,
        Some(d) if d <= 8.0 => 0.85,
        Some(d) if d <= 15.0 => 0.55,
        Some(_) => 0.15,
        None => 0.70,
    };
    let score = 0.45 * t_sim + 0.35 * a_sim + 0.20 * d_score;
    (score, t_sim, a_sim, dur_diff)
}

/// Kesin kabul kapısı: sanatçı >= 0.55 ve (başlık >= 0.62 veya farklı alfabe istisnası).
fn passes_gate(t_sim: f32, a_sim: f32, dur_diff: Option<f32>) -> bool {
    if a_sim < 0.55 {
        return false;
    }
    if t_sim >= 0.62 {
        return true;
    }
    // Farklı alfabe/romanizasyon istisnası: sanatçı ve süre neredeyse birebir.
    a_sim >= 0.88 && dur_diff.is_some_and(|d| d <= 2.5)
}

/// Metadata eşleşmeli kaynaklarda (LRCLIB, Unison ad araması) zamanlama düşürme kuralı.
fn should_demote_sync(cls: &TrackClass, dur_diff: Option<f32>) -> bool {
    if cls.is_tempo_changed {
        return true;
    }
    // Remix/mashup: aday büyük olasılıkla özgün kayıttır; yalnız süre neredeyse birebirse zamanlamaya güven.
    if cls.is_speed_remix {
        return dur_diff.is_none_or(|d| d > 2.0);
    }
    if let Some(d) = dur_diff {
        if cls.is_live && d > 6.0 {
            return true;
        }
        if d > 12.0 {
            return true;
        }
    }
    false
}

/// Zamanlı sözü düz metne düşür (hız/süre farkı nedeniyle kayma olmasın).
fn demote_to_plain(mut ly: Lyrics) -> Lyrics {
    if !ly.synced {
        return ly;
    }
    ly.synced = false;
    for l in &mut ly.lines {
        l.t = 0.0;
        l.end = 0.0;
        l.words.clear();
    }
    ly
}

// ---------------------------------------------------------------- HTTP Yardımcıları

fn http_agent(timeout: Duration, status_as_error: bool) -> ureq::Agent {
    crate::net::agent(ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(timeout.min(Duration::from_secs(3))))
        .http_status_as_error(status_as_error)
        .build())
}

fn is_transient_status(code: u16) -> bool {
    code == 408 || code == 429 || (500..=599).contains(&code)
}

// ---------------------------------------------------------------- LRCLIB

/// LRCLIB tekil yanıt sonucu (söz ya da kesin enstrümantal).
#[derive(Clone, Debug)]
pub enum LrcResult {
    Lyrics(Lyrics, Option<f32>),
    Instrumental,
    /// Söz var ama şüpheli: aynı şarkı "enstrümantal" da işaretlenmiş ve hiçbir kayıt zamanlı değil.
    /// Başka kaynak da söz vermiyorsa şarkı sözsüz sayılır (F17: Alan Walker "Force").
    Doubtful,
}

fn parse_lrclib_item(item: &Value, cls: &TrackClass, dur_diff: Option<f32>) -> Option<Lyrics> {
    let demote = should_demote_sync(cls, dur_diff);
    if !demote {
        if let Some(lrc) = item.get("syncedLyrics").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            let mut lines = parse_lrc(lrc);
            if !lines.is_empty() {
                fill_ends(&mut lines);
                return Some(Lyrics { synced: true, source: "LRCLIB".into(), lines, credit: None });
            }
        }
    }
    let plain = item
        .get("plainLyrics")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            // Düşürülmüş zamanlı kayıtta plainLyrics boşsa LRC satırlarından düz metin çıkar.
            item.get("syncedLyrics").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
        })?;
    let lines: Vec<Line> = if plain.contains('[') && item.get("plainLyrics").and_then(Value::as_str).is_none_or(|s| s.trim().is_empty()) {
        parse_lrc(plain)
            .into_iter()
            .map(|l| Line { t: 0.0, end: 0.0, text: l.text, words: Vec::new(), duet: false })
            .collect()
    } else {
        plain
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| Line { t: 0.0, end: 0.0, text: l.trim().into(), words: Vec::new(), duet: false })
            .collect()
    };
    if lines.is_empty() {
        return None;
    }
    Some(Lyrics { synced: false, source: "LRCLIB".into(), lines, credit: None })
}

/// LRCLIB `/api/get`: temiz başlık + ana sanatçı + albüm + süre ile doğrudan sorgu.
pub fn lrclib_get(t: &TrackInfo, cls: &TrackClass, agent: &str, timeout: Duration) -> Result<Option<LrcResult>, FetchError> {
    let title = cls.title_variants.first().map(String::as_str).unwrap_or(&t.title);
    let artist = cls.artist_variants.first().map(String::as_str).unwrap_or(&t.artist);
    if title.trim().is_empty() || artist.trim().is_empty() {
        return Ok(None);
    }
    let http = http_agent(timeout, false);
    let mut req = http
        .get("https://lrclib.net/api/get")
        .query("track_name", title)
        .query("artist_name", artist)
        .header("User-Agent", agent);
    if !t.album.trim().is_empty() {
        req = req.query("album_name", t.album.trim());
    }
    if t.duration > 0.0 {
        req = req.query("duration", &format!("{}", t.duration.round() as i64));
    }
    let mut resp = req.call().map_err(|e| FetchError::Transient(format!("LRCLIB get: {e}")))?;
    let code = resp.status().as_u16();
    if code == 404 {
        return Ok(None);
    }
    if is_transient_status(code) {
        return Err(FetchError::Transient(format!("LRCLIB get: HTTP {code}")));
    }
    if code != 200 {
        return Ok(None);
    }
    let body = resp
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| FetchError::Transient(format!("LRCLIB get okuma: {e}")))?;
    let item: Value = serde_json::from_str(&body).map_err(|e| FetchError::NotFound(format!("LRCLIB json: {e}")))?;
    let cand_title = item.get("trackName").and_then(Value::as_str).unwrap_or("");
    let cand_artist = item.get("artistName").and_then(Value::as_str).unwrap_or("");
    let cand_dur = item.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let (_, t_sim, a_sim, dur_diff) = score_match(cls, t.duration, cand_title, cand_artist, cand_dur);
    if !passes_gate(t_sim, a_sim, dur_diff) {
        return Ok(None);
    }
    if item.get("instrumental").and_then(Value::as_bool) == Some(true) {
        if t_sim >= 0.75 && a_sim >= 0.75 && dur_diff.is_none_or(|d| d <= 8.0) {
            return Ok(Some(LrcResult::Instrumental));
        }
        return Ok(None);
    }
    Ok(parse_lrclib_item(&item, cls, dur_diff).map(|ly| LrcResult::Lyrics(ly, dur_diff)))
}

fn lrclib_search_raw(http: &ureq::Agent, title: &str, artist: &str, q: Option<&str>, agent: &str) -> Result<Vec<Value>, FetchError> {
    let mut req = http.get("https://lrclib.net/api/search").header("User-Agent", agent);
    if let Some(q) = q {
        req = req.query("q", q);
    } else {
        req = req.query("track_name", title).query("artist_name", artist);
    }
    let mut resp = req.call().map_err(|e| FetchError::Transient(format!("LRCLIB search: {e}")))?;
    let code = resp.status().as_u16();
    if code == 404 {
        return Ok(Vec::new());
    }
    if is_transient_status(code) {
        return Err(FetchError::Transient(format!("LRCLIB search: HTTP {code}")));
    }
    if code != 200 {
        return Ok(Vec::new());
    }
    let body = resp
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| FetchError::Transient(format!("LRCLIB search okuma: {e}")))?;
    serde_json::from_str(&body).map_err(|e| FetchError::NotFound(format!("LRCLIB json: {e}")))
}

/// LRCLIB aday listesini puanlar, enstrümantal koruması ve yerel alfabe tercihi uygular.
/// `hint_script`: başka kaynaktan (ör. YTM) gelen sözün yazı sistemi.
pub fn select_lrclib_candidate(
    items: &[Value],
    cls: &TrackClass,
    track_dur: f32,
    title_artist_text: &str,
    hint_script: Option<Script>,
) -> Option<LrcResult> {
    struct Scored<'a> {
        item: &'a Value,
        score: f32,
        t_sim: f32,
        a_sim: f32,
        dur_diff: Option<f32>,
        instrumental: bool,
    }

    let mut valid: Vec<Scored<'_>> = Vec::new();
    for item in items {
        let ct = item.get("trackName").and_then(Value::as_str).unwrap_or("");
        let ca = item.get("artistName").and_then(Value::as_str).unwrap_or("");
        let cd = item.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let (score, t_sim, a_sim, dur_diff) = score_match(cls, track_dur, ct, ca, cd);
        if !passes_gate(t_sim, a_sim, dur_diff) {
            continue;
        }
        let instrumental = item.get("instrumental").and_then(Value::as_bool) == Some(true);
        valid.push(Scored { item, score, t_sim, a_sim, dur_diff, instrumental });
    }
    if valid.is_empty() {
        return None;
    }

    // Enstrümantal koruması: en yüksek puanlı aday kesin enstrümantalse vokal kayda düşme.
    valid.sort_by(|a, b| b.score.total_cmp(&a.score));
    let top = &valid[0];
    if top.instrumental && top.t_sim >= 0.75 && top.a_sim >= 0.75 && top.dur_diff.is_none_or(|d| d <= 8.0) {
        return Some(LrcResult::Instrumental);
    }

    // F17: sözsüz şarkıya aynı sanatçının başka şarkısının sözü girilmiş olabilir. Ad, sanatçı ve süre
    // tuttuğu için puan bunu yakalayamaz; enstrümantal işaretli eş kayıt + hiç zamanlı söz olmaması ele verir.
    let twin = |x: &&Scored<'_>| x.t_sim >= 0.9 && x.a_sim >= 0.9 && x.dur_diff.is_some_and(|d| d <= 3.0);
    let flagged = valid.iter().filter(twin).any(|x| x.instrumental);
    let any_timed = valid
        .iter()
        .any(|x| x.item.get("syncedLyrics").and_then(Value::as_str).is_some_and(|l| !l.trim().is_empty()));
    if flagged && !any_timed {
        return Some(LrcResult::Doubtful);
    }

    // Vokal adayları ayrıştır
    struct VocalCand {
        ly: Lyrics,
        score: f32,
        a_sim: f32,
        dur_diff: Option<f32>,
        script: Option<Script>,
    }

    let mut vocals: Vec<VocalCand> = Vec::new();
    for s in valid.into_iter().filter(|x| !x.instrumental) {
        if let Some(ly) = parse_lrclib_item(s.item, cls, s.dur_diff) {
            let script = lyrics_script(&ly);
            // Yabancı dil cover'ında hedef dil dışındaki alfabe elenir.
            if let Some(target_lang) = cls.cover_target_lang {
                if matches!(target_lang, "en" | "tr" | "es" | "pt") && script.is_some_and(Script::is_non_latin) {
                    continue;
                }
            }
            vocals.push(VocalCand { ly, score: s.score, a_sim: s.a_sim, dur_diff: s.dur_diff, script });
        }
    }
    if vocals.is_empty() {
        return None;
    }

    // Beklenen yerel yazı sistemi: başlık/sanatçı → diğer kaynak → aday kümesinin kendisi.
    let expected_non_latin: Option<Script> = if cls.cover_target_lang.is_some_and(|l| matches!(l, "en" | "tr" | "es" | "pt")) {
        None
    } else {
        detect_script(title_artist_text, false)
            .filter(|s| s.is_non_latin())
            .or_else(|| hint_script.filter(|s| s.is_non_latin()))
            .or_else(|| {
                // Aday kümesinde iyi eşleşen Latin dışı (Japonca, Korece, Arapça, Kiril…) aday varsa
                // o şarkının kendi alfabesidir; Latin harfli (romaji) kayıt yalnız başka aday yoksa seçilir.
                vocals
                    .iter()
                    .filter(|v| v.score >= 0.72 && v.a_sim >= 0.70)
                    .find_map(|v| v.script.filter(|s| s.is_non_latin()))
            })
    };

    vocals.sort_by(|a, b| {
        let a_native = match expected_non_latin {
            Some(exp) => a.script == Some(exp) || a.script.is_some_and(Script::is_non_latin),
            None => true,
        };
        let b_native = match expected_non_latin {
            Some(exp) => b.script == Some(exp) || b.script.is_some_and(Script::is_non_latin),
            None => true,
        };
        b_native
            .cmp(&a_native)
            .then_with(|| b.ly.synced.cmp(&a.ly.synced))
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| {
                let da = a.dur_diff.unwrap_or(999.0);
                let db = b.dur_diff.unwrap_or(999.0);
                da.total_cmp(&db)
            })
    });

    let best = vocals.into_iter().next()?;
    Some(LrcResult::Lyrics(best.ly, best.dur_diff))
}

/// Temizlenmiş sorgu + katı puanlama ile LRCLIB `/api/search`.
pub fn lrclib_search_scored(
    t: &TrackInfo,
    cls: &TrackClass,
    hint_script: Option<Script>,
    agent: &str,
    timeout: Duration,
) -> Result<Option<LrcResult>, FetchError> {
    let deadline = Instant::now() + timeout;
    let remaining = || deadline.saturating_duration_since(Instant::now());
    let title = cls.title_variants.first().map(String::as_str).unwrap_or(&t.title);
    let artist = cls.artist_variants.first().map(String::as_str).unwrap_or(&t.artist);
    let ta_text = format!("{} {}", t.title, t.artist);

    let mut all_items: Vec<Value> = Vec::new();
    let mut had_transient: Option<FetchError> = None;

    let run_query = |items: &mut Vec<Value>, transient: &mut Option<FetchError>, title_q: &str, artist_q: &str, free_q: Option<&str>| {
        let rem = remaining();
        if rem < Duration::from_millis(150) {
            // Sorulamayan yedek sorgu "söz yok" demek değildir.
            if transient.is_none() {
                *transient = Some(FetchError::Transient("LRCLIB: zaman aşımı".into()));
            }
            return;
        }
        let http = http_agent(rem, false);
        match lrclib_search_raw(&http, title_q, artist_q, free_q, agent) {
            Ok(v) => items.extend(v),
            Err(e @ FetchError::Transient(_)) => {
                if transient.is_none() {
                    *transient = Some(e);
                }
            }
            Err(_) => {}
        }
    };

    run_query(&mut all_items, &mut had_transient, title, artist, None);

    // İlk sanatçıyla ek deneme (ör. "Ufo361 & Ezhel" → "Ufo361")
    if all_items.is_empty() && cls.artist_variants.len() > 1 {
        let alt_artist = &cls.artist_variants[1];
        if alt_artist != artist {
            run_query(&mut all_items, &mut had_transient, title, alt_artist, None);
        }
    }

    // İkinci başlık varyantı varsa (ör. çift dilli "うっせぇわ" / "Usseewa")
    if all_items.is_empty() && cls.title_variants.len() > 1 {
        run_query(&mut all_items, &mut had_transient, &cls.title_variants[1], artist, None);
    }

    // Hâlâ boşsa serbest `q` sorgusu
    if all_items.is_empty() && !title.trim().is_empty() {
        let q = format!("{title} {artist}");
        run_query(&mut all_items, &mut had_transient, "", "", Some(q.trim()));
    }

    if all_items.is_empty() {
        if let Some(err) = had_transient {
            return Err(err);
        }
        return Ok(None);
    }

    Ok(select_lrclib_candidate(&all_items, cls, t.duration, &ta_text, hint_script))
}

/// Eski imza uyumluluğu: temizlenmiş + puanlı LRCLIB araması.
pub fn lrclib(t: &TrackInfo, agent: &str) -> Result<(Lyrics, f32), String> {
    let cls = classify_track(t);
    let timeout = Duration::from_secs(6);
    if let Ok(Some(LrcResult::Lyrics(ly, d))) = lrclib_get(t, &cls, agent, timeout) {
        return Ok((ly, d.unwrap_or(0.0)));
    }
    match lrclib_search_scored(t, &cls, None, agent, timeout) {
        Ok(Some(LrcResult::Lyrics(ly, d))) => Ok((ly, d.unwrap_or(0.0))),
        Ok(Some(LrcResult::Instrumental | LrcResult::Doubtful)) => Err("enstrümantal".into()),
        Ok(None) => Err("söz bulunamadı".into()),
        Err(e) => Err(e.to_string()),
    }
}

// ---------------------------------------------------------------- YouTube Music

/// YouTube Music'in kendi sözleri (hesapsız, zaman aşımlı, hata ayrımıyla).
pub fn from_youtube_with_timeout(id: &str, timeout: Duration) -> Result<Lyrics, FetchError> {
    let deadline = Instant::now() + timeout;
    let next = ytm_post("next", "WEB_REMIX", "1.20261118.01.00", json!({ "videoId": id }), timeout)?;
    let page = lyrics_page(&next).ok_or_else(|| FetchError::NotFound("YouTube Music: söz yok".into()))?;
    let rem = deadline.saturating_duration_since(Instant::now());
    if rem < Duration::from_millis(150) {
        return Err(FetchError::Transient("YouTube Music: zaman aşımı".into()));
    }
    let browse = ytm_post("browse", "ANDROID_MUSIC", "7.21.50", json!({ "browseId": page }), rem)?;
    parse_youtube(&browse).map_err(FetchError::NotFound)
}

/// YouTube Music'in kendi sözleri (hesapsız). Parça kimliğiyle sorulur.
pub fn from_youtube(id: &str) -> Result<Lyrics, String> {
    from_youtube_with_timeout(id, Duration::from_secs(8)).map_err(|e| e.to_string())
}

fn ytm_post(endpoint: &str, client: &str, version: &str, mut body: Value, timeout: Duration) -> Result<Value, FetchError> {
    body["context"] = json!({ "client": { "clientName": client, "clientVersion": version, "hl": "en", "gl": "US" } });
    let http = http_agent(timeout, false);
    let mut resp = http
        .post(format!("{YTM}/youtubei/v1/{endpoint}?prettyPrint=false"))
        .header("Content-Type", "application/json")
        .header("User-Agent", "Mozilla/5.0")
        .header("Origin", YTM)
        .send(body.to_string())
        .map_err(|e| FetchError::Transient(format!("YouTube Music: {e}")))?;
    let code = resp.status().as_u16();
    if is_transient_status(code) {
        return Err(FetchError::Transient(format!("YouTube Music: HTTP {code}")));
    }
    if code != 200 {
        return Err(FetchError::NotFound(format!("YouTube Music: HTTP {code}")));
    }
    let text = resp
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| FetchError::Transient(format!("YouTube Music okuma: {e}")))?;
    serde_json::from_str(&text).map_err(|e| FetchError::NotFound(format!("YouTube Music json: {e}")))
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
    let plain = |text: &str| Line { t: 0.0, end: 0.0, text: text.trim().to_string(), words: Vec::new(), duet: false };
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

// ---------------------------------------------------------------- YouTube Manuel Altyazı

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

/// "(slow piano intro)", "[upbeat music playing]" gibi sahne açıklaması mı? Ses adı ve olay birlikte
/// aranır: tek başına "music" geçen parantez gerçek arka vokal olabilir. Köşeli parantezde biri yeter.
fn is_scene_note(inner: &str, square: bool) -> bool {
    const SOUNDS: &[&str] = &[
        "music", "piano", "guitar", "guitars", "drum", "drums", "bass", "strings", "synth", "beat", "orchestra",
        "orchestral", "violin", "cello", "trumpet", "saxophone", "organ", "melody", "instrumental", "crowd",
        "audience", "müzik", "müziği", "piyano", "gitar", "davul", "keman", "bağlama", "orkestra", "seyirci", "seyirciler",
    ];
    const EVENTS: &[&str] = &[
        "intro", "outro", "interlude", "solo", "playing", "plays", "continues", "fades", "fading", "stops", "starts",
        "begins", "resumes", "cheers", "cheering", "applauds", "applauding", "clapping", "giriş", "girişi", "solosu",
        "çalıyor", "çalar", "başlar", "başlıyor", "biter", "alkışlıyor",
    ];
    let low = inner.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.len() > 7 {
        return false;
    }
    let sound = words.iter().any(|w| SOUNDS.contains(w));
    let event = words.iter().any(|w| EVENTS.contains(w));
    if square { sound || event } else { sound && event }
}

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
pub fn strip_caption_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(['[', '(']) {
        let close = if rest[i..].starts_with('[') { ']' } else { ')' };
        match rest[i + 1..].find(close) {
            Some(j) if is_tag_word(&rest[i + 1..i + 1 + j]) || is_scene_note(&rest[i + 1..i + 1 + j], close == ']') => {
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
pub fn is_caption_noise(s: &str) -> bool {
    !strip_caption_tags(s)
        .chars()
        .any(|c| !matches!(c, '♪' | '♫' | '♬' | '🎵' | '🎶' | '[' | ']' | '(' | ')') && !c.is_whitespace())
}

/// Otomatik altyazıdaki (ASR) tek kelime.
#[derive(Clone, Debug)]
pub struct AsrWord {
    pub t: f32,
    pub text: String,
}

/// Otomatik altyazıyı zamanlı kelimelere ayırır; `[موسيقى]` gibi etiketler atlanır.
pub fn parse_asr_words(body: &str) -> Vec<AsrWord> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let mut out = Vec::new();
    for ev in v.get("events").and_then(Value::as_array).into_iter().flatten() {
        let Some(t0) = ev.get("tStartMs").and_then(Value::as_f64) else { continue };
        for seg in ev.get("segs").and_then(Value::as_array).into_iter().flatten() {
            let off = seg.get("tOffsetMs").and_then(Value::as_f64).unwrap_or(0.0);
            let clean = strip_caption_tags(seg.get("utf8").and_then(Value::as_str).unwrap_or(""));
            for w in clean.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)) {
                out.push(AsrWord { t: ((t0 + off) / 1000.0) as f32, text: w.to_string() });
            }
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// Kelimenin ünsüz iskeleti: otomatik döküm uzun ünlüleri ve hemzeyi tutarsız yazar ("ماشي" / "مش").
fn rtl_skeleton(w: &str) -> Vec<char> {
    let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic() && *c != 'ـ').collect();
    let bare: Vec<char> = letters
        .iter()
        .copied()
        .filter(|c| !matches!(c, 'ا' | 'أ' | 'إ' | 'آ' | 'و' | 'ي' | 'ى' | 'ء' | 'ؤ' | 'ئ'))
        .collect();
    if bare.is_empty() { letters } else { bare }
}

/// Aynı söylenişin iki yazımı mı (iskeletlerin en uzun ortak alt dizisi en az yarı yarıya)?
fn sounds_alike(a: &str, b: &str) -> bool {
    let (a, b) = (rtl_skeleton(a), rtl_skeleton(b));
    let mut row = vec![0usize; b.len() + 1];
    for x in &a {
        let mut diag = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y { diag + 1 } else { up.max(row[j]) };
            diag = up;
        }
    }
    let common = row[b.len()];
    common > 0 && common * 4 >= a.len() + b.len()
}

/// Sağdan sola satırın başındaki Latin öbeğin kelime sayısı ("CEO ماشي كأني" → 1); yoksa 0.
fn leading_ltr_run(words: &[&str]) -> usize {
    if words.first().and_then(|w| first_strong(w)) != Some(false) {
        return 0;
    }
    let n = words.iter().position(|w| first_strong(w) == Some(true)).unwrap_or(0);
    if words[n..].iter().any(|w| first_strong(w) == Some(false)) { 0 } else { n }
}

/// Altyazı soldan sağa bir kutuda yazılınca satır sonundaki Latin kelime dosyada başa düşer:
/// "ماشي كأني CEO" yerine "CEO ماشي كأني". Doğru yazılmış satır da aynı göründüğünden öbek yalnız
/// otomatik döküm sırayı gösteriyorsa sona alınır: başta fazladan kelime yok, sonda var.
fn fix_leading_ltr(row: &str, next_word: Option<&str>, heard: &[AsrWord]) -> Option<String> {
    let words: Vec<&str> = row.split_whitespace().collect();
    let n = leading_ltr_run(&words);
    if n == 0 {
        return None;
    }
    let find = |w: &str, from: usize| (from..heard.len()).find(|&i| sounds_alike(w, &heard[i].text));
    if find(words[n], 0)? != 0 {
        return None;
    }
    let last = find(words[words.len() - 1], words.len() - n - 1)?;
    let after = match next_word {
        Some(w) => find(w, last + 1)?,
        None => heard.len(),
    };
    (after > last + 1).then(|| [&words[n..], &words[..n]].concat().join(" "))
}

pub fn parse_yt_json3(body: &str) -> Result<Vec<Line>, String> {
    parse_yt_json3_heard(body, &[]).map(|(lines, _)| lines)
}

/// [`parse_yt_json3`]; `heard` verilirse ters yazılmış satır başları düzeltilir. İkinci değer:
/// düzeltilmesi gerekebilecek satır var mı (otomatik dökümü indirmeye değer mi).
fn parse_yt_json3_heard(body: &str, heard: &[AsrWord]) -> Result<(Vec<Line>, bool), String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("altyazı json3: {e}"))?;
    let events = v.get("events").and_then(Value::as_array).ok_or("altyazı olayı yok")?;
    let mut lines: Vec<Line> = Vec::new();
    let mut suspect = false;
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
        let raw = raw.replace('\r', "");
        let mut rows: Vec<String> = raw.split('\n').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
        for i in 0..rows.len() {
            if leading_ltr_run(&rows[i].split_whitespace().collect::<Vec<_>>()) == 0 {
                continue;
            }
            suspect = true;
            let (from, to) = ((t_ms / 1000.0) as f32 - 0.3, ((t_ms + dur_ms) / 1000.0) as f32 - 0.05);
            let a = heard.partition_point(|w| w.t < from);
            let b = heard.partition_point(|w| w.t < to).max(a);
            // Alt satırlarda baştaki kelimeler üst satırın sözüdür; karşılaştırma yalnız ilk satırda sağlam.
            let next = rows.get(i + 1).and_then(|r| r.split_whitespace().next()).map(str::to_string);
            if i == 0 {
                if let Some(fixed) = fix_leading_ltr(&rows[i], next.as_deref(), &heard[a..b]) {
                    rows[i] = fixed;
                }
            }
        }
        let clean = strip_caption_tags(&rows.join(" "));
        let clean = clean.trim().trim_matches(|c| matches!(c, '♪' | '♫' | '♬')).trim();
        if is_caption_noise(clean) {
            continue;
        }
        let t = (t_ms / 1000.0) as f32;
        let end = if dur_ms > 0.0 { ((t_ms + dur_ms) / 1000.0) as f32 } else { 0.0 };
        if let Some(prev) = lines.last() {
            if prev.text == clean && (t - prev.t).abs() < 0.5 {
                continue;
            }
        }
        lines.push(Line { t, end, text: clean.to_string(), words: Vec::new(), duet: false });
    }
    if lines.len() < 4 {
        return Err("altyazıda yeterli söz satırı yok".into());
    }
    lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    fill_ends(&mut lines);
    Ok((lines, suspect))
}

/// Dil kodunun ana parçası ("pt-BR" → "pt", "en-US" → "en").
pub fn lang_base(l: &str) -> String {
    l.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase()
}

/// Başlık ve sanatçıdan dil tahmini: yazı sistemi ve ayırt edici harfler.
pub fn guess_lang(text: &str) -> Option<&'static str> {
    if let Some(sc) = detect_script(text, false) {
        if let Some(lang) = sc.to_lang() {
            return Some(lang);
        }
    }
    if text.chars().any(|c| matches!(c, 'ğ' | 'Ğ' | 'ş' | 'Ş' | 'ı' | 'İ')) {
        return Some("tr");
    }
    if text.chars().any(|c| matches!(c, 'ñ' | 'Ñ' | '¿' | '¡')) {
        return Some("es");
    }
    if text.chars().any(|c| matches!(c, 'ã' | 'Ã' | 'õ' | 'Õ')) {
        return Some("pt");
    }
    None
}

/// Başlık tamamen Latin (diakritiksiz) ve belirgin İngilizce kelimeler içeriyor mu?
/// Evrensel video etiketleri (`live`, `official`, `video`, `mv`, `remix`, `cover`) hariç tutulur.
fn looks_clearly_english(title: &str) -> bool {
    // Latin dışı karakter ya da İngilizce dışı diakritik varsa İngilizce sayma.
    if detect_script(title, false) != Some(Script::Latin) {
        return false;
    }
    if title.chars().any(|c| !c.is_ascii() && !matches!(c, '’' | '‘' | '“' | '”' | '–' | '—' | '…' | '•')) {
        return false;
    }
    let (no_paren, _) = strip_noise_brackets(title);
    let cleaned = strip_trailing_noise(&no_paren);
    let norm = normalize_text(&cleaned);
    const ENGLISH_WORDS: &[&str] = &[
        "the", "and", "you", "your", "with", "from", "this", "that", "what", "when", "where",
        "never", "gonna", "give", "love", "white", "black", "red", "yellow", "blue", "green",
        "trailer", "song", "night", "light", "world", "time", "heart", "life", "our", "all",
        "for", "have", "not", "dont", "cant", "wont", "out", "down", "over", "back", "into",
        "just", "like", "know", "want", "need", "feel", "make", "take", "come", "home", "day",
        "way", "away", "again", "always", "forever", "broken", "dream", "dreams", "fire", "rain",
        "sky", "stars", "sun", "moon", "eyes", "mind", "soul", "hand", "hands", "alone",
        "falling", "running", "waiting", "crying", "dying", "fighting", "shining", "mirror",
        "shadow", "shadows", "silence", "thunder", "winter", "summer", "spring", "autumn",
        "story", "opening", "ending", "theme", "part", "episode", "volume", "strangers", "rules",
        "thriller", "blinding", "lights", "bohemian", "someone", "hello", "toxic", "yesterday",
    ];
    // Kısaltmalı İngilizce: "I'm", "We're", "Don't", "Can't", "It's"
    let low = cleaned.to_lowercase();
    if ["i'm", "we're", "you're", "don't", "can't", "won't", "it's", "that's", "there's"]
        .iter()
        .any(|c| low.contains(c))
    {
        return true;
    }
    norm.split_whitespace().any(|w| ENGLISH_WORDS.contains(&w))
}

/// Manuel altyazılardan doğru dildekini seçer.
/// Sıra: (1) otomatik izin (`asr`) dili → (2) başlık/sanatçı yazı sistemi → (3) diğer kaynaktan
/// gelen sözün dili (`hint_lang`) → (4) YouTube varsayılan iz bilgisi → (5) başlık Latin ve
/// belirgin İngilizceyse `en` → (6) tek manuel iz varsa kabul; aksi hâlde körlemesine ilk iz
/// ASLA seçilmez (`None`).
pub fn pick_caption<'a>(tracks: &'a [CaptionTrack], t: &TrackInfo, hint_lang: Option<&str>) -> Option<&'a CaptionTrack> {
    let manual: Vec<&CaptionTrack> = tracks.iter().filter(|c| !c.is_asr).collect();
    if manual.is_empty() {
        return None;
    }

    let find_by_lang = |want: &str| -> Option<&'a CaptionTrack> {
        let base = lang_base(want);
        if base.is_empty() {
            return None;
        }
        // Aynı ana dilde birden fazla iz varsa (ör. en, en-GB) tam eşleşeni veya varsayılanı tercih et.
        manual
            .iter()
            .copied()
            .find(|c| c.lang.eq_ignore_ascii_case(&base))
            .or_else(|| manual.iter().copied().find(|c| c.is_default && lang_base(&c.lang) == base))
            .or_else(|| manual.iter().copied().find(|c| lang_base(&c.lang) == base))
    };

    // 1. Otomatik (ASR) izin dili
    if let Some(asr) = tracks.iter().find(|c| c.is_asr && !c.lang.is_empty()) {
        return find_by_lang(&asr.lang);
    }

    // 2. Başlık / sanatçı yazı sistemi ve belirgin dil harfleri
    let ta = format!("{} {}", t.title, t.artist);
    if let Some(lang) = guess_lang(&ta) {
        return find_by_lang(lang);
    }

    // 3. Diğer kaynaktan gelen sözün dili
    if let Some(hint) = hint_lang.filter(|s| !s.is_empty()) {
        return find_by_lang(hint);
    }

    // 4. YouTube yanıtındaki varsayılan iz
    if let Some(def) = manual.iter().copied().find(|c| c.is_default) {
        return Some(def);
    }

    // 5. Başlık Latin ve belirgin İngilizceyse `en`
    if looks_clearly_english(&t.title) {
        return find_by_lang("en");
    }

    // 6. Hâlâ belirsizse yalnız tek manuel iz varsa kabul; çoklu çeviri paketinde reddet.
    if manual.len() == 1 {
        Some(manual[0])
    } else {
        None
    }
}

fn fetch_caption_body(base_url: &str, timeout: Duration) -> Result<String, FetchError> {
    let http = http_agent(timeout, false);
    let mut resp = http
        .get(with_json3_fmt(base_url))
        .header("User-Agent", ytfast::UA)
        .call()
        .map_err(|e| FetchError::Transient(format!("altyazı ağ: {e}")))?;
    let code = resp.status().as_u16();
    if is_transient_status(code) {
        return Err(FetchError::Transient(format!("altyazı HTTP {code}")));
    }
    if code != 200 {
        return Err(FetchError::NotFound(format!("altyazı HTTP {code}")));
    }
    resp.body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| FetchError::Transient(format!("altyazı okuma: {e}")))
}

/// YouTube videonun kendi manuel (otomatik olmayan) altyazılarını zamanlı söz olarak çeker.
pub fn from_youtube_captions(t: &TrackInfo, hint_lang: Option<&str>, timeout: Duration) -> Result<Lyrics, FetchError> {
    let deadline = Instant::now() + timeout;
    let tracks = ytfast::caption_tracks_with_timeout(&t.id, timeout).map_err(|e| match e {
        ResolveError::Transient(s) => FetchError::Transient(format!("altyazı ağ: {s}")),
        // Bot kontrolü geçicidir: "altyazı yok" diye önbelleğe girmesin.
        ResolveError::LoginRequired(s) => FetchError::Transient(format!("altyazı bot kontrolü: {s}")),
        other => FetchError::NotFound(other.to_string()),
    })?;
    let pick = pick_caption(&tracks, t, hint_lang)
        .ok_or_else(|| FetchError::NotFound("uygun dilde manuel altyazı yok".into()))?;
    let rem = deadline.saturating_duration_since(Instant::now());
    if rem < Duration::from_millis(150) {
        return Err(FetchError::Transient("altyazı zaman aşımı".into()));
    }
    let body = fetch_caption_body(&pick.base_url, rem)?;
    let (mut lines, suspect) = parse_yt_json3_heard(&body, &[]).map_err(FetchError::NotFound)?;
    let rem = deadline.saturating_duration_since(Instant::now());
    if let (true, Some(asr)) = (suspect && rem >= Duration::from_millis(150), tracks.iter().find(|c| c.is_asr)) {
        // Döküm alınamazsa satırlar dosyadaki sırayla kalır.
        if let Ok(asr_body) = fetch_caption_body(&asr.base_url, rem) {
            if let Ok((fixed, _)) = parse_yt_json3_heard(&body, &parse_asr_words(&asr_body)) {
                lines = fixed;
            }
        }
    }
    let source = if pick.lang.is_empty() { "YouTube CC".into() } else { format!("YouTube CC ({})", pick.lang) };
    Ok(Lyrics { synced: true, source, lines, credit: None })
}

// ---------------------------------------------------------------- Unison

/// Unison'dan gelen yanıt (söz + isteğe bağlı ETag).
struct UnisonHit {
    lyrics: Lyrics,
    etag: Option<String>,
    query: Vec<(String, String)>,
}

fn unison_query(t: &TrackInfo, cls: &TrackClass) -> (bool, Vec<(String, String)>) {
    if t.source == Source::Ytm && !t.id.is_empty() {
        (true, vec![("v".into(), t.id.clone())])
    } else {
        let title = cls.title_variants.first().cloned().unwrap_or_else(|| t.title.clone());
        let artist = cls.artist_variants.first().cloned().unwrap_or_else(|| t.artist.clone());
        let mut q = vec![("song".into(), title), ("artist".into(), artist)];
        if t.duration > 0.0 {
            q.push(("duration".into(), format!("{}", t.duration.round() as i64)));
        }
        (false, q)
    }
}

fn fetch_unison_inner(t: &TrackInfo, cls: &TrackClass, agent: &str, timeout: Duration) -> Result<UnisonHit, FetchError> {
    let (by_id, query) = unison_query(t, cls);
    let http = http_agent(timeout, false);
    let mut req = http.get(format!("{UNISON}/lyrics")).header("User-Agent", agent);
    for (k, v) in &query {
        req = req.query(k, v);
    }
    let mut resp = req.call().map_err(|e| FetchError::Transient(format!("Unison: {e}")))?;
    let code = resp.status().as_u16();
    if code == 404 {
        return Err(FetchError::NotFound("Unison: söz yok".into()));
    }
    if is_transient_status(code) {
        return Err(FetchError::Transient(format!("Unison: HTTP {code}")));
    }
    if code != 200 {
        return Err(FetchError::NotFound(format!("Unison: HTTP {code}")));
    }
    let new_etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|s| !s.is_empty());
    let body = resp
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| FetchError::Transient(format!("Unison okuma: {e}")))?;
    let (lyrics, primary) = checked_unison(&body, t, cls, by_id)?;
    Ok(UnisonHit { lyrics, etag: new_etag.filter(|_| primary), query })
}

/// Unison yanıtını doğrular ve söze çevirir; ikinci değer kaydın birincil sürüm olup olmadığı.
/// İlk getirme ve arka plan yenilemesi aynı denetimden geçer.
fn checked_unison(body: &str, t: &TrackInfo, cls: &TrackClass, by_id: bool) -> Result<(Lyrics, bool), FetchError> {
    let v: Value = serde_json::from_str(body).map_err(|e| FetchError::NotFound(format!("Unison json: {e}")))?;
    let data = v.get("data").ok_or_else(|| FetchError::NotFound("Unison: veri yok".into()))?;

    // Ad aramasında (kimliksiz) başlık/sanatçı/süre doğrulaması ve zamanlama düşürme uygula.
    let mut demote = false;
    if !by_id {
        let ct = data.get("song").or_else(|| data.get("title")).and_then(Value::as_str).unwrap_or("");
        let ca = data.get("artist").and_then(Value::as_str).unwrap_or("");
        let cd = data.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        if !ct.is_empty() || !ca.is_empty() {
            let (_, t_sim, a_sim, dur_diff) = score_match(cls, t.duration, ct, ca, cd);
            if !passes_gate(t_sim, a_sim, dur_diff) {
                return Err(FetchError::NotFound("Unison: ad eşleşmedi".into()));
            }
            demote = should_demote_sync(cls, dur_diff);
        } else if cls.is_speed_remix {
            demote = true;
        }
    }

    let mut ly = unison_lyrics(data, t).map_err(FetchError::NotFound)?;
    if demote {
        ly = demote_to_plain(ly);
    }
    let variant = data.get("variant").and_then(Value::as_str).unwrap_or("primary");
    Ok((ly, variant == "primary"))
}

/// Eski uyumluluk: Unison'dan doğrudan söz getir.
pub fn from_unison(t: &TrackInfo, agent: &str, _cache_dir: Option<&Path>) -> Result<Lyrics, String> {
    let cls = classify_track(t);
    fetch_unison_inner(t, &cls, agent, Duration::from_secs(8))
        .map(|h| h.lyrics)
        .map_err(|e| e.to_string())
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
        _ => text.lines().filter(|l| !l.trim().is_empty()).map(|l| Line { t: 0.0, end: 0.0, text: l.trim().into(), words: Vec::new(), duet: false }).collect(),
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

// ---------------------------------------------------------------- Disk Önbelleği

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
enum CachePayload {
    Found { lyrics: Lyrics },
    Instrumental,
    NotFound,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CacheEntry {
    version: u32,
    saved_at: u64,
    last_used: u64,
    payload: CachePayload,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unison_etag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unison_query: Vec<(String, String)>,
    /// Altyazıdaki ters yazılmış satır başları denetlendi mi ([`fix_leading_ltr`]); eski kayıtlarda yok.
    #[serde(default)]
    cc_order: bool,
}

/// Denetimden önce kaydedilmiş, iki yönlü satırı olan altyazı: bir kez yeniden indirilir.
fn needs_cc_order(entry_checked: bool, ly: &Lyrics) -> bool {
    !entry_checked
        && ly.source.starts_with("YouTube CC")
        && ly.lines.iter().any(|l| {
            let mut dirs = l.text.split_whitespace().filter_map(first_strong);
            dirs.next().is_some_and(|d| dirs.any(|x| x != d))
        })
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Parça için güvenli önbellek dosya anahtarı.
pub fn cache_key(t: &TrackInfo) -> String {
    if t.source == Source::Ytm && !t.id.is_empty() {
        let safe: String = t
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect();
        if !safe.is_empty() {
            return format!("ytm-{safe}");
        }
    }
    let dur_bucket = if t.duration > 0.0 {
        ((t.duration / 2.0).round() as i64) * 2
    } else {
        0
    };
    let raw = format!("{}|{}|{}", normalize_text(&t.title), normalize_text(&t.artist), dur_bucket);
    let digest = Sha1::digest(raw.as_bytes());
    let mut hex = String::with_capacity(16);
    for b in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!("meta-{hex}")
}

fn cache_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.json"))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp = path.with_extension(format!("json.tmp.{pid}.{seq}"));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

fn read_cache_at(dir: &Path, key: &str, now: u64) -> Option<CacheEntry> {
    let path = cache_path(dir, key);
    let raw = std::fs::read(&path).ok()?;
    let mut entry: CacheEntry = serde_json::from_slice(&raw).ok()?;
    if entry.version != CACHE_VERSION {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    let expired = match &entry.payload {
        CachePayload::Found { .. } => now.saturating_sub(entry.last_used) >= CACHE_FOUND_TTL_SECS,
        CachePayload::Instrumental | CachePayload::NotFound => {
            now.saturating_sub(entry.saved_at) >= CACHE_NEGATIVE_TTL_SECS
        }
    };
    if expired {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    // Bulunan söz okununca son kullanım tarihi yenilenir.
    if matches!(entry.payload, CachePayload::Found { .. }) && now > entry.last_used {
        entry.last_used = now;
        if let Ok(bytes) = serde_json::to_vec(&entry) {
            let _ = write_atomic(&path, &bytes);
        }
    }
    Some(entry)
}

fn write_cache_at(
    dir: &Path,
    key: &str,
    payload: CachePayload,
    unison_etag: Option<String>,
    unison_query: Vec<(String, String)>,
    now: u64,
) {
    let entry = CacheEntry {
        version: CACHE_VERSION,
        saved_at: now,
        last_used: now,
        payload,
        unison_etag,
        unison_query,
        cc_order: true,
    };
    if let Ok(bytes) = serde_json::to_vec(&entry) {
        let _ = write_atomic(&cache_path(dir, key), &bytes);
    }
}

/// Önbellekteki Unison kaydını arka planda ETag ile doğrular.
/// 404 gelirse yerel önbellek silinir; 200 gelirse güncellenir; ağ hatasında korunur.
fn revalidate_unison_bg(dir: PathBuf, key: String, t: TrackInfo, etag: String, query: Vec<(String, String)>, agent: String) {
    std::thread::spawn(move || {
        let http = http_agent(Duration::from_secs(6), false);
        let mut req = http
            .get(format!("{UNISON}/lyrics"))
            .header("User-Agent", &agent)
            .header("If-None-Match", &etag);
        for (k, v) in &query {
            req = req.query(k, v);
        }
        let Ok(mut resp) = req.call() else { return };
        match resp.status().as_u16() {
            304 => {}
            404 => {
                let _ = std::fs::remove_file(cache_path(&dir, &key));
            }
            200 => {
                let new_etag = resp
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
                    .filter(|s| !s.is_empty());
                let Ok(body) = resp.body_mut().with_config().limit(4 * 1024 * 1024).read_to_string() else { return };
                let cls = classify_track(&t);
                let (by_id, _) = unison_query(&t, &cls);
                match checked_unison(&body, &t, &cls, by_id) {
                    Ok((lyrics, primary)) => write_cache_at(
                        &dir,
                        &key,
                        CachePayload::Found { lyrics },
                        new_etag.filter(|_| primary),
                        query,
                        now_unix(),
                    ),
                    // Kayıt artık bu şarkıya uymuyor ya da gizlenmiş: sonraki çalışta baştan aransın.
                    Err(_) => {
                        let _ = std::fs::remove_file(cache_path(&dir, &key));
                    }
                }
            }
            _ => {}
        }
    });
}

/// ETag'siz eski kaydı arka planda yeniden arar; daha kötü sonuç eldekinin yerine geçmez.
/// Bağlantı hatasında kayıt olduğu gibi kalır, sonraki çalışta yeniden denenir.
fn refresh_cached_bg(dir: PathBuf, key: String, t: TrackInfo, old: Lyrics, opts: FetchOptions<'_>) {
    let agent = opts.user_agent.to_string();
    let (enable_captions, phase_timeout, phase_max) = (opts.enable_captions, opts.phase_timeout, opts.phase_max);
    std::thread::spawn(move || {
        let opts = FetchOptions { enable_captions, phase_timeout, phase_max, ..FetchOptions::new(&agent, None) };
        let fresh = resolve_network(&t, &opts, None);
        if fresh.cacheable {
            let (payload, etag, query) = refreshed_payload(old, fresh);
            write_cache_at(&dir, &key, payload, etag, query, now_unix());
        }
    });
}

fn refreshed_payload(old: Lyrics, fresh: Resolved) -> (CachePayload, Option<String>, Vec<(String, String)>) {
    match fresh.outcome {
        FetchOutcome::Found(new) if new.synced || !old.synced => {
            (CachePayload::Found { lyrics: new }, fresh.etag, fresh.query)
        }
        _ => (CachePayload::Found { lyrics: old }, None, Vec::new()),
    }
}

/// Belirli bir parçanın disk önbellek kaydını siler (kullanıcı "Yeniden dene" dediğinde).
pub fn clear_cache_entry(dir: &Path, t: &TrackInfo) {
    let _ = std::fs::remove_file(cache_path(dir, &cache_key(t)));
}

/// Açılışta arka planda çağrılır: süresi dolmuş/bozuk önbellek dosyalarını temizler ve üst
/// dosya sınırını (`CACHE_MAX_FILES`) uygular.
pub fn prune_cache(dir: &Path) {
    prune_cache_at(dir, now_unix(), CACHE_MAX_FILES);
}

fn prune_cache_at(dir: &Path, now: u64, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut kept: Vec<(PathBuf, u64)> = Vec::new();
    for ent in entries.flatten() {
        let path = ent.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.contains(".tmp.") {
            // Yarım kalmış geçici dosyaları temizle
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if !name.ends_with(".json") {
            continue;
        }
        let Ok(raw) = std::fs::read(&path) else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        let Ok(entry) = serde_json::from_slice::<CacheEntry>(&raw) else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        if entry.version != CACHE_VERSION {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let expired = match &entry.payload {
            CachePayload::Found { .. } => now.saturating_sub(entry.last_used) >= CACHE_FOUND_TTL_SECS,
            CachePayload::Instrumental | CachePayload::NotFound => {
                now.saturating_sub(entry.saved_at) >= CACHE_NEGATIVE_TTL_SECS
            }
        };
        if expired {
            let _ = std::fs::remove_file(&path);
        } else {
            kept.push((path, entry.last_used));
        }
    }
    if kept.len() > max_files {
        kept.sort_by_key(|(_, last)| *last);
        let remove_n = kept.len() - max_files;
        for (p, _) in kept.into_iter().take(remove_n) {
            let _ = std::fs::remove_file(p);
        }
    }
}

// ---------------------------------------------------------------- Paralel Çözümleyici (`resolve`)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SourceTag {
    Unison,
    Ytm,
    LrcGet,
    LrcSearch,
    Captions,
}

enum SourceMsg {
    Unison(Result<UnisonHit, FetchError>),
    Ytm(Result<Lyrics, FetchError>),
    LrcGet(Result<Option<LrcResult>, FetchError>),
    LrcSearch(Result<Option<LrcResult>, FetchError>),
    Captions(Result<Lyrics, FetchError>),
}

/// İki LRCLIB sonucundan (get / search) daha iyisini seçer; yerel alfabe tercihini korur.
fn pick_better_lrc(
    a: Option<(Lyrics, Option<f32>)>,
    b: Option<(Lyrics, Option<f32>)>,
    expected_non_latin: Option<Script>,
) -> Option<Lyrics> {
    match (a, b) {
        (None, None) => None,
        (Some((l, _)), None) | (None, Some((l, _))) => Some(l),
        (Some((la, da)), Some((lb, db))) => {
            let sa = lyrics_script(&la);
            let sb = lyrics_script(&lb);
            let exp = expected_non_latin
                .or_else(|| sa.filter(|s| s.is_non_latin()))
                .or_else(|| sb.filter(|s| s.is_non_latin()));
            let a_native = exp.is_none_or(|e| sa == Some(e) || sa.is_some_and(Script::is_non_latin));
            let b_native = exp.is_none_or(|e| sb == Some(e) || sb.is_some_and(Script::is_non_latin));
            if a_native != b_native {
                return Some(if a_native { la } else { lb });
            }
            if la.synced != lb.synced {
                return Some(if la.synced { la } else { lb });
            }
            if da.unwrap_or(999.0) <= db.unwrap_or(999.0) {
                Some(la)
            } else {
                Some(lb)
            }
        }
    }
}

/// Kaynaklardan biri hata verdiğinde yalnız zamanlı söz kalıcı sayılır.
fn cacheable_despite_error(o: &FetchOutcome) -> bool {
    matches!(o, FetchOutcome::Found(l) if l.synced)
}

/// Nihai seçim: öncelik sırası (Karar 3) ve bağlantı hatası ≠ söz yok ayrımı (Karar 7).
fn choose_final_outcome(
    is_video_or_live: bool,
    uni: Option<Lyrics>,
    ytm: Option<Lyrics>,
    lrc: Option<Lyrics>,
    cap: Option<Lyrics>,
    lrc_instrumental: bool,
    transient_err: Option<String>,
) -> FetchOutcome {
    // Zamanlılar arasında öncelik: (a) klip/canlıda altyazı, (b) Unison, (c) YTM, (d) LRCLIB, (e) normalde altyazı
    if is_video_or_live {
        if let Some(c) = cap.as_ref().filter(|l| l.synced) {
            return FetchOutcome::Found(c.clone());
        }
    }
    if let Some(u) = uni.as_ref().filter(|l| l.synced) {
        return FetchOutcome::Found(u.clone());
    }
    if let Some(y) = ytm.as_ref().filter(|l| l.synced) {
        return FetchOutcome::Found(y.clone());
    }
    if let Some(l) = lrc.as_ref().filter(|l| l.synced) {
        return FetchOutcome::Found(l.clone());
    }
    if let Some(c) = cap.filter(|l| l.synced) {
        return FetchOutcome::Found(c);
    }
    // Düz metin sırası: Unison → YouTube Music → LRCLIB
    if let Some(u) = uni {
        return FetchOutcome::Found(u);
    }
    if let Some(y) = ytm {
        return FetchOutcome::Found(y);
    }
    if let Some(l) = lrc {
        return FetchOutcome::Found(l);
    }
    if lrc_instrumental {
        return FetchOutcome::Instrumental;
    }
    if let Some(err) = transient_err {
        return FetchOutcome::TransientError(err);
    }
    FetchOutcome::NotFound
}

/// Ana ortak giriş noktası: disk önbelleği + 2 fazlı paralel çözümleme + isteğe bağlı aşamalı iyileştirme.
/// Geciken iş parçacıkları sonucu engellemez (kanal + süre sınırı).
pub fn resolve(
    t: &TrackInfo,
    opts: &FetchOptions<'_>,
    on_progress: Option<&(dyn Fn(Lyrics) + Send + Sync)>,
) -> FetchOutcome {
    let key = cache_key(t);
    let now = now_unix();

    // 1. Disk önbelleği (çevrimdışıyken de hemen açılır)
    if let Some(dir) = opts.cache_dir {
        if let Some(entry) = read_cache_at(dir, &key, now) {
            match entry.payload {
                CachePayload::Found { lyrics } => {
                    if let (Some(etag), false) = (entry.unison_etag, entry.unison_query.is_empty()) {
                        revalidate_unison_bg(
                            dir.to_path_buf(),
                            key,
                            t.clone(),
                            etag,
                            entry.unison_query,
                            opts.user_agent.to_string(),
                        );
                    } else if now.saturating_sub(entry.saved_at) >= CACHE_REFRESH_SECS || needs_cc_order(entry.cc_order, &lyrics) {
                        refresh_cached_bg(dir.to_path_buf(), key, t.clone(), lyrics.clone(), opts.clone());
                    }
                    return FetchOutcome::Found(lyrics);
                }
                CachePayload::Instrumental => return FetchOutcome::Instrumental,
                CachePayload::NotFound => return FetchOutcome::NotFound,
            }
        }
    }

    let r = resolve_network(t, opts, on_progress);
    if let (true, Some(dir)) = (r.cacheable, opts.cache_dir) {
        let payload = match &r.outcome {
            FetchOutcome::Found(ly) => Some(CachePayload::Found { lyrics: ly.clone() }),
            FetchOutcome::Instrumental => Some(CachePayload::Instrumental),
            FetchOutcome::NotFound => Some(CachePayload::NotFound),
            FetchOutcome::TransientError(_) => None,
        };
        if let Some(p) = payload {
            write_cache_at(dir, &key, p, r.etag, r.query, now);
        }
    }
    r.outcome
}

/// Ağdan çözümlenen sonuç ve diske yazılıp yazılamayacağı.
struct Resolved {
    outcome: FetchOutcome,
    etag: Option<String>,
    query: Vec<(String, String)>,
    cacheable: bool,
}

/// Önbelleğe bakmadan iki fazlı arama.
fn resolve_network(
    t: &TrackInfo,
    opts: &FetchOptions<'_>,
    on_progress: Option<&(dyn Fn(Lyrics) + Send + Sync)>,
) -> Resolved {
    let cls = classify_track(t);
    let is_ytm = t.source == Source::Ytm && !t.id.is_empty();
    let is_video_or_live = cls.is_video || cls.is_live;
    let ta_text = format!("{} {}", t.title, t.artist);
    let title_non_latin = detect_script(&ta_text, false).filter(|s| s.is_non_latin());
    // Kaynaklar üst sınıra kadar sürebilir; elde bir söz varsa döngüler daha erken bırakır.
    let timeout = opts.phase_max.max(opts.phase_timeout);
    let budget = |have: bool| if have { opts.phase_timeout } else { timeout };

    // -------------------------------- Faz 1 (paralel)
    let (tx1, rx1) = mpsc::channel::<SourceMsg>();
    let mut pending1: HashSet<SourceTag> = HashSet::new();

    // Unison
    {
        pending1.insert(SourceTag::Unison);
        let tx = tx1.clone();
        let t_c = t.clone();
        let cls_c = cls.clone();
        let ua = opts.user_agent.to_string();
        std::thread::spawn(move || {
            let _ = tx.send(SourceMsg::Unison(fetch_unison_inner(&t_c, &cls_c, &ua, timeout)));
        });
    }
    // YouTube Music
    if is_ytm {
        pending1.insert(SourceTag::Ytm);
        let tx = tx1.clone();
        let id = t.id.clone();
        std::thread::spawn(move || {
            let _ = tx.send(SourceMsg::Ytm(from_youtube_with_timeout(&id, timeout)));
        });
    }
    // LRCLIB /api/get
    {
        pending1.insert(SourceTag::LrcGet);
        let tx = tx1.clone();
        let t_c = t.clone();
        let cls_c = cls.clone();
        let ua = opts.user_agent.to_string();
        std::thread::spawn(move || {
            let _ = tx.send(SourceMsg::LrcGet(lrclib_get(&t_c, &cls_c, &ua, timeout)));
        });
    }
    // Klip/canlı kayıtta YouTube Captions Faz 1'de başlar
    let captions_in_phase1 = opts.enable_captions && is_ytm && is_video_or_live;
    if captions_in_phase1 {
        pending1.insert(SourceTag::Captions);
        let tx = tx1.clone();
        let t_c = t.clone();
        std::thread::spawn(move || {
            let _ = tx.send(SourceMsg::Captions(from_youtube_captions(&t_c, None, timeout)));
        });
    }
    drop(tx1);

    let mut uni_hit: Option<UnisonHit> = None;
    let mut ytm_hit: Option<Lyrics> = None;
    let mut lrc_get_hit: Option<(Lyrics, Option<f32>)> = None;
    let mut cap_hit: Option<Lyrics> = None;
    let mut lrc_instrumental = false;
    let mut transient_err: Option<String> = None;

    let start1 = Instant::now();
    while !pending1.is_empty() {
        let have = uni_hit.is_some() || ytm_hit.is_some() || lrc_get_hit.is_some() || cap_hit.is_some();
        let rem = budget(have).saturating_sub(start1.elapsed());
        if rem.is_zero() {
            if transient_err.is_none() {
                transient_err = Some("zaman aşımı".into());
            }
            break;
        }
        match rx1.recv_timeout(rem) {
            Ok(msg) => match msg {
                SourceMsg::Unison(r) => {
                    pending1.remove(&SourceTag::Unison);
                    match r {
                        Ok(h) => uni_hit = Some(h),
                        Err(FetchError::Transient(e)) => {
                            if transient_err.is_none() {
                                transient_err = Some(e);
                            }
                        }
                        Err(FetchError::NotFound(_)) => {}
                    }
                }
                SourceMsg::Ytm(r) => {
                    pending1.remove(&SourceTag::Ytm);
                    match r {
                        Ok(l) => ytm_hit = Some(l),
                        Err(FetchError::Transient(e)) => {
                            if transient_err.is_none() {
                                transient_err = Some(e);
                            }
                        }
                        Err(FetchError::NotFound(_)) => {}
                    }
                }
                SourceMsg::LrcGet(r) => {
                    pending1.remove(&SourceTag::LrcGet);
                    match r {
                        Ok(Some(LrcResult::Lyrics(l, d))) => lrc_get_hit = Some((l, d)),
                        Ok(Some(LrcResult::Instrumental)) => lrc_instrumental = true,
                        Ok(Some(LrcResult::Doubtful) | None) => {}
                        Err(FetchError::Transient(e)) => {
                            if transient_err.is_none() {
                                transient_err = Some(e);
                            }
                        }
                        Err(FetchError::NotFound(_)) => {}
                    }
                }
                SourceMsg::Captions(r) => {
                    pending1.remove(&SourceTag::Captions);
                    match r {
                        Ok(l) => cap_hit = Some(l),
                        Err(FetchError::Transient(e)) => {
                            if transient_err.is_none() {
                                transient_err = Some(e);
                            }
                        }
                        Err(FetchError::NotFound(_)) => {}
                    }
                }
                SourceMsg::LrcSearch(_) => {}
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if transient_err.is_none() {
                    transient_err = Some("zaman aşımı".into());
                }
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // Erken çıkış: daha öncelikli kaynak zamanlı cevap verdiyse diğerlerini bekleme.
        if is_video_or_live {
            if cap_hit.is_some() {
                break;
            }
            if !pending1.contains(&SourceTag::Captions) && uni_hit.as_ref().is_some_and(|h| h.lyrics.synced) {
                break;
            }
            if !pending1.contains(&SourceTag::Captions)
                && !pending1.contains(&SourceTag::Unison)
                && ytm_hit.as_ref().is_some_and(|l| l.synced)
            {
                break;
            }
        } else {
            if uni_hit.as_ref().is_some_and(|h| h.lyrics.synced) {
                break;
            }
            if !pending1.contains(&SourceTag::Unison) && ytm_hit.as_ref().is_some_and(|l| l.synced) {
                break;
            }
            if !pending1.contains(&SourceTag::Unison)
                && !pending1.contains(&SourceTag::Ytm)
                && lrc_get_hit.as_ref().is_some_and(|(l, _)| l.synced)
            {
                // Yerel alfabe kontrolü: beklenen alfabe Latin dışıyken Latin (romaji) geldiyse Faz 2'ye bırak.
                let expected = title_non_latin.or_else(|| ytm_hit.as_ref().and_then(lyrics_script).filter(|s| s.is_non_latin()));
                let lrc_is_latin = lrc_get_hit.as_ref().is_some_and(|(l, _)| lyrics_script(l) == Some(Script::Latin));
                if !(expected.is_some() && lrc_is_latin) {
                    break;
                }
            }
        }

        // Erken enstrümantal çıkışı
        if lrc_instrumental
            && !pending1.contains(&SourceTag::Unison)
            && !pending1.contains(&SourceTag::Ytm)
            && !pending1.contains(&SourceTag::Captions)
            && uni_hit.is_none()
            && ytm_hit.is_none()
            && cap_hit.is_none()
        {
            break;
        }
    }

    // Diğer kaynaklardan alfabe/dil ipucu
    let other_script = uni_hit
        .as_ref()
        .and_then(|h| lyrics_script(&h.lyrics))
        .or_else(|| ytm_hit.as_ref().and_then(lyrics_script));
    let expected_non_latin = title_non_latin.or_else(|| other_script.filter(|s| s.is_non_latin()));
    let hint_lang: Option<String> = other_script.and_then(Script::to_lang).map(str::to_string).or_else(|| {
        ytm_hit
            .as_ref()
            .and_then(|l| guess_lang(&lyrics_text_sample(l)))
            .map(str::to_string)
    });

    // Faz 1 kesin sonuç kontrolü
    let phase1_final: Option<(Lyrics, Option<String>, Vec<(String, String)>)> = if is_video_or_live {
        if let Some(cap) = cap_hit.clone() {
            Some((cap, None, Vec::new()))
        } else if let Some(h) = uni_hit.as_ref().filter(|h| h.lyrics.synced) {
            Some((h.lyrics.clone(), h.etag.clone(), h.query.clone()))
        } else if let Some(y) = ytm_hit.as_ref().filter(|l| l.synced) {
            Some((y.clone(), None, Vec::new()))
        } else {
            None
        }
    } else if let Some(h) = uni_hit.as_ref().filter(|h| h.lyrics.synced) {
        Some((h.lyrics.clone(), h.etag.clone(), h.query.clone()))
    } else if let Some(y) = ytm_hit.as_ref().filter(|l| l.synced) {
        Some((y.clone(), None, Vec::new()))
    } else if let Some((l, _)) = lrc_get_hit.as_ref().filter(|(l, _)| l.synced) {
        // LRCLIB /api/get Latin geldiyse ve beklenen alfabe Latin dışıysa Faz 2'de /api/search ile yerel alfabeyi ara.
        let lrc_is_latin = lyrics_script(l) == Some(Script::Latin);
        if expected_non_latin.is_some() && lrc_is_latin {
            None
        } else {
            Some((l.clone(), None, Vec::new()))
        }
    } else {
        None
    };

    if let Some((ly, etag, query)) = phase1_final {
        return Resolved { outcome: FetchOutcome::Found(ly), etag, query, cacheable: true };
    }

    if lrc_instrumental && uni_hit.is_none() && ytm_hit.is_none() && cap_hit.is_none() && transient_err.is_none() {
        return Resolved { outcome: FetchOutcome::Instrumental, etag: None, query: Vec::new(), cacheable: true };
    }

    // Aşamalı iyileştirme: Faz 1'de düz metin varsa hemen bildir, Faz 2 zamanlı aramaya devam etsin.
    // LRCLIB'in düz metni bildirilmez: başka şarkının sözü olabilir, Faz 2 araması doğrular (F17).
    if let Some(cb) = on_progress {
        if let Some(plain) = uni_hit.as_ref().map(|h| &h.lyrics).or(ytm_hit.as_ref()) {
            cb(plain.clone());
        }
    }

    // -------------------------------- Faz 2 (paralel)
    let (tx2, rx2) = mpsc::channel::<SourceMsg>();
    let mut pending2: HashSet<SourceTag> = HashSet::new();

    // LRCLIB /api/search
    {
        pending2.insert(SourceTag::LrcSearch);
        let tx = tx2.clone();
        let t_c = t.clone();
        let cls_c = cls.clone();
        let ua = opts.user_agent.to_string();
        std::thread::spawn(move || {
            let _ = tx.send(SourceMsg::LrcSearch(lrclib_search_scored(&t_c, &cls_c, expected_non_latin, &ua, timeout)));
        });
    }
    // YouTube Captions (Faz 1'de bakılmadıysa)
    if opts.enable_captions && is_ytm && !captions_in_phase1 {
        pending2.insert(SourceTag::Captions);
        let tx = tx2.clone();
        let t_c = t.clone();
        let hl = hint_lang.clone();
        std::thread::spawn(move || {
            let _ = tx.send(SourceMsg::Captions(from_youtube_captions(&t_c, hl.as_deref(), timeout)));
        });
    }
    drop(tx2);

    let mut lrc_search_hit: Option<(Lyrics, Option<f32>)> = None;
    let start2 = Instant::now();
    let have1 = uni_hit.is_some() || ytm_hit.is_some() || lrc_get_hit.is_some() || cap_hit.is_some();
    while !pending2.is_empty() {
        let have = have1 || lrc_search_hit.is_some() || cap_hit.is_some();
        let rem = budget(have).saturating_sub(start2.elapsed());
        if rem.is_zero() {
            if transient_err.is_none() {
                transient_err = Some("zaman aşımı".into());
            }
            break;
        }
        match rx2.recv_timeout(rem) {
            Ok(SourceMsg::LrcSearch(r)) => {
                pending2.remove(&SourceTag::LrcSearch);
                match r {
                    Ok(Some(LrcResult::Lyrics(l, d))) => lrc_search_hit = Some((l, d)),
                    Ok(Some(LrcResult::Instrumental)) => lrc_instrumental = true,
                    Ok(Some(LrcResult::Doubtful)) => {
                        lrc_instrumental = true;
                        lrc_get_hit = lrc_get_hit.take().filter(|(l, _)| l.synced);
                    }
                    Ok(None) => {}
                    Err(FetchError::Transient(e)) => {
                        if transient_err.is_none() {
                            transient_err = Some(e);
                        }
                    }
                    Err(FetchError::NotFound(_)) => {}
                }
                // Normal parçada LRCLIB zamanlı bulduysa Captions'ı beklemeye gerek yok (öncelik d > e).
                if !is_video_or_live && lrc_search_hit.as_ref().is_some_and(|(l, _)| l.synced) {
                    break;
                }
            }
            Ok(SourceMsg::Captions(r)) => {
                pending2.remove(&SourceTag::Captions);
                match r {
                    Ok(l) => cap_hit = Some(l),
                    Err(FetchError::Transient(e)) => {
                        if transient_err.is_none() {
                            transient_err = Some(e);
                        }
                    }
                    Err(FetchError::NotFound(_)) => {}
                }
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if transient_err.is_none() {
                    transient_err = Some("zaman aşımı".into());
                }
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    // -------------------------------- Nihai Seçim (Karar 3 & 7)
    let best_lrc = pick_better_lrc(lrc_get_hit, lrc_search_hit, expected_non_latin);
    let uni_meta = uni_hit.as_ref().map(|h| (h.etag.clone(), h.query.clone()));
    let had_error = transient_err.is_some();
    let outcome = choose_final_outcome(
        is_video_or_live,
        uni_hit.map(|h| h.lyrics),
        ytm_hit,
        best_lrc,
        cap_hit,
        lrc_instrumental,
        transient_err,
    );
    // Bir kaynağa ulaşılamadıysa düz metin ya da "sözsüz" sonucu kesin değil: bu oturumda gösterilir,
    // diske yazılmaz ki zamanlı söz sonra yeniden aransın. Bağlantı hatası hiç yazılmaz.
    let cacheable = !matches!(outcome, FetchOutcome::TransientError(_)) && (!had_error || cacheable_despite_error(&outcome));
    let (etag, query) = match &outcome {
        FetchOutcome::Found(ly) if ly.source == "Unison" => uni_meta.unwrap_or((None, Vec::new())),
        _ => (None, Vec::new()),
    };
    Resolved { outcome, etag, query, cacheable }
}

/// Eski uyumluluk giriş noktası: `resolve` üzerinden çalışır.
pub fn fetch(t: &TrackInfo, agent: &str, cache_dir: Option<&Path>) -> Result<Lyrics, String> {
    let opts = FetchOptions::new(agent, cache_dir);
    match resolve(t, &opts, None) {
        FetchOutcome::Found(l) => Ok(l),
        FetchOutcome::Instrumental => Err("enstrümantal".into()),
        FetchOutcome::NotFound => Err("söz bulunamadı".into()),
        FetchOutcome::TransientError(e) => Err(e),
    }
}

// ---------------------------------------------------------------- TTML & LRC Ayrıştırıcılar

/// Kelimenin söylenme ağırlığı: hece (ünlü) sayısı; ünlüsüz kelimeler 1 sayılır.
fn weight(w: &str) -> f32 {
    let vowels = w
        .chars()
        .filter(|c| "aeıioöuüâîûAEIİOÖUÜÂÎÛyàáäãèéêëìíòóôõùúû".contains(*c))
        .count() as f32;
    vowels.max(1.0) + 0.35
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

/// TTML ajanı ortak/grup şarkıcı mı? (`type="group"`/`"other"` ya da `v1000` benzeri kimlik).
fn is_group_agent(id: &str, types: &std::collections::HashMap<&str, &str>) -> bool {
    if let Some(ty) = types.get(id) {
        if ty.eq_ignore_ascii_case("group") || ty.eq_ignore_ascii_case("other") {
            return true;
        }
    }
    if let Some(rest) = id.strip_prefix('v').or_else(|| id.strip_prefix('V')) {
        if let Ok(n) = rest.parse::<u32>() {
            if n >= 1000 {
                return true;
            }
        }
    }
    false
}

/// TTML'den satırlar: her <p> bir satır; içindeki <span>'ler hece/kelime.
/// Aralarında boşluk olmayan ardışık span'ler aynı kelimenin heceleridir.
/// Arka vokal, çeviri ve okunuş (ttm:role'lü span'ler) atlanır.
/// `ttm:agent` (p, div veya body'den devralınan) okunur: ilk görülen kişi ajan birinci,
/// diğer kişi ajanlar ikinci (`duet = true`); grup/ortak ajanlar birinci tarafta kalır.
pub fn parse_ttml(src: &str) -> Result<Vec<Line>, String> {
    let doc = roxmltree::Document::parse(src).map_err(|e| format!("TTML: {e}"))?;
    let ttm = "http://www.w3.org/ns/ttml#metadata";
    let xml_ns = "http://www.w3.org/XML/1998/namespace";
    let mut agent_types: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    for n in doc.descendants().filter(|n| n.has_tag_name((ttm, "agent")) || n.has_tag_name("agent")) {
        if let Some(id) = n.attribute((xml_ns, "id")).or_else(|| n.attribute("id")).map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(ty) = n.attribute("type").map(str::trim).filter(|s| !s.is_empty()) {
                agent_types.insert(id, ty);
            }
        }
    }
    let mut out: Vec<(Line, Option<&str>)> = Vec::new();
    for p in doc.descendants().filter(|n| n.has_tag_name("p")) {
        let agent = p
            .ancestors()
            .find_map(|n| n.attribute((ttm, "agent")).or_else(|| n.attribute("agent")))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let begin = p.attribute("begin").and_then(ttml_time);
        let end = p.attribute("end").and_then(ttml_time);
        let mut words: Vec<Word> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        let mut joined = false;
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
                let tx: String = p.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
                let tx = tx.split_whitespace().collect::<Vec<_>>().join(" ");
                if !tx.is_empty() {
                    out.push((Line { t: 0.0, end: 0.0, text: tx, words: Vec::new(), duet: false }, agent));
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
        out.push((Line { t, end: e, text, words, duet: false }, agent));
    }
    out.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
    // İlk görülen kişi ajan birinci şarkıcı; diğer kişi ajanlar ikinci (düet) işaretlenir.
    let mut first_person: Option<&str> = None;
    for (_, ag) in &out {
        if let Some(id) = ag {
            if !is_group_agent(id, &agent_types) {
                first_person = Some(id);
                break;
            }
        }
    }
    let lines = out
        .into_iter()
        .map(|(mut line, ag)| {
            if let (Some(id), Some(first)) = (ag, first_person) {
                if !is_group_agent(id, &agent_types) && id != first {
                    line.duet = true;
                }
            }
            line
        })
        .collect();
    Ok(lines)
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
            out.push(Line { t, end: 0.0, text: rest.to_string(), words: Vec::new(), duet: false });
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// Bitiş zamanı olmayan satırlara bir sonrakinin başlangıcını ver (en çok ~11 harf/sn).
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

// ---------------------------------------------------------------- İlerleme, RTL & Çeviri

/// Etkin satırdaki ilerleme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub idx: usize,
    pub spoken: usize,
    pub fill: f32,
    pub target: f32,
    pub remain: f32,
}

/// İlk güçlü yönlü harfin yönü (Unicode bidi kuralı); metin çizicisi de satır yönünü böyle seçer.
fn first_strong(s: &str) -> Option<bool> {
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

/// Yazı yönü: kelimelerin çoğunluğu belirler, eşitlikte ilk harfli kelime. Yalnız ilk harfe
/// bakılınca "CEO" ile başlayan Arapça satır soldan sağa sayılıyordu.
pub fn dir(s: &str) -> Option<bool> {
    let (r, n) = s.split_whitespace().filter_map(first_strong).fold((0, 0), |(r, n), d| (r + d as usize, n + 1));
    if r * 2 == n { first_strong(s) } else { Some(r * 2 > n) }
}

/// Satırın çizim yönü: iki yönden de kelime varsa ("CEO ماشي", "زي Jürgen Klopp") ya da hiç harf
/// yoksa şarkının genel yönü, değilse kendi yönü.
pub fn line_rtl(s: &str, song_rtl: bool) -> bool {
    let mut dirs = s.split_whitespace().filter_map(first_strong);
    match dirs.next() {
        Some(d) if dirs.all(|x| x == d) => d,
        _ => song_rtl,
    }
}

/// Çizici satır yönünü ilk harften seçer; istenen yönden ayrışırsa başa görünmez yön işareti koyar.
pub fn with_dir_mark(s: &str, rtl: bool) -> String {
    match first_strong(s) {
        Some(d) if d != rtl => format!("{}{s}", if rtl { '\u{200F}' } else { '\u{200E}' }),
        _ => s.to_string(),
    }
}

/// [`with_dir_mark`] işaretini kaldırır (kopyalanan metin temiz kalsın).
pub fn strip_dir_mark(s: &str) -> &str {
    s.trim_start_matches(['\u{200E}', '\u{200F}'])
}

/// Bir görsel satırdaki kelimelerin soldan sağa çizim sırası. Sağdan sola satır ters dizilir;
/// içindeki ters yönlü kelime öbeği ("Pixel Boy") kendi okuma sırasını korur.
pub fn visual_order(words: &[&str], rtl: bool) -> Vec<usize> {
    let opposite = |k: usize| first_strong(words[k]).is_some_and(|d| d != rtl);
    let mut out = Vec::with_capacity(words.len());
    let mut k = 0;
    while k < words.len() {
        let mut end = k + 1;
        if opposite(k) {
            // Aradaki harfsiz kelimeler (sayı, işaret) öbeğe dahil, sondakiler değil.
            for j in k + 1..words.len() {
                if opposite(j) {
                    end = j + 1;
                } else if first_strong(words[j]).is_some() {
                    break;
                }
            }
            out.extend((k..end).rev());
        } else {
            out.push(k);
        }
        k = end;
    }
    if rtl {
        out.reverse();
    }
    out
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

/// Mini söz penceresi için satır seçimi (etkin + sonraki 2 satır).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiniSelection {
    pub active: Option<usize>,
    pub next: Option<usize>,
    pub next2: Option<usize>,
}

/// Zamanlı sözde `pos` konumuna göre mini pencerede gösterilecek satır indeksleri.
/// Başlangıç öncesinde `active` boş, ilk iki satır `next`/`next2` olarak döner.
pub fn mini_select(l: &Lyrics, pos: f32) -> MiniSelection {
    if !l.synced || l.lines.is_empty() {
        return MiniSelection { active: None, next: None, next2: None };
    }
    match locate(l, pos) {
        Some((idx, _, _)) => MiniSelection {
            active: Some(idx),
            next: (idx + 1 < l.lines.len()).then_some(idx + 1),
            next2: (idx + 2 < l.lines.len()).then_some(idx + 2),
        },
        None => MiniSelection {
            active: None,
            next: Some(0),
            next2: (1 < l.lines.len()).then_some(1),
        },
    }
}

/// Uzun müzik arası (≥ 4 sn): (arada mıyız, ilerleme 0..1).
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

const TRANSLATE_CHUNK: usize = 2000;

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
    let http = http_agent(Duration::from_secs(10), true);
    let mut resp = http
        .get("https://translate.googleapis.com/translate_a/single")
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

    fn mk_track(id: &str, title: &str, artist: &str, dur: f32) -> TrackInfo {
        TrackInfo {
            source: Source::Ytm,
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration: dur,
            thumb: String::new(),
            url: None,
        }
    }

    fn cap(lang: &str, asr: bool, is_default: bool) -> CaptionTrack {
        CaptionTrack { lang: lang.into(), base_url: format!("u-{lang}-{asr}"), is_asr: asr, is_default }
    }

    #[test]
    fn ttml_syllables_join_into_words() {
        let src = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
<p begin="2:33.757" end="2:37.159"><span begin="2:33.757" end="2:33.963">No</span><span begin="2:33.963" end="2:34.254">thing</span> <span begin="2:34.254" end="2:34.529">but</span> <span ttm:role="x-bg"><span begin="2:34.3" end="2:34.4">(ooh)</span></span> <span begin="2:34.529" end="2:34.924">plain</span></p>
<p begin="10.5s" end="12s"><span begin="10.5s" end="12s">iki kelime</span></p>
</div></body></tt>"#;
        let l = parse_ttml(src).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].text, "iki kelime");
        assert_eq!(l[1].text, "Nothing but plain");
        assert_eq!(l[1].words.len(), 3);
        assert_eq!(l[1].words[0].syl.len(), 2);
        assert!((l[1].t - 153.757).abs() < 0.001);
        assert_eq!(l[0].words.len(), 2);
        let ly = Lyrics { synced: true, source: String::new(), lines: l, credit: None };
        let (i, k, f) = locate(&ly, 153.86).unwrap();
        assert_eq!((i, k), (1, 0));
        assert!(f > 0.1 && f < 0.2, "{f}");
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

    #[test]
    fn caption_tags_and_json3() {
        assert!(is_caption_noise("[Music]"));
        assert!(is_caption_noise("[موسيقى]"));
        assert!(is_caption_noise("♪ [♪♪♪] ♪"));
        assert!(is_caption_noise("(Applause) [Music]"));
        assert_eq!(strip_caption_tags("السيفون و لو في شيلة انا حمال [موسيقى]"), "السيفون و لو في شيلة انا حمال");
        assert_eq!(strip_caption_tags("[Music] hold on (yeah)"), "hold on (yeah)");
        assert_eq!(strip_caption_tags("broken [bracket"), "broken [bracket");
        assert!(!is_caption_noise("(Ooh)"));
        assert!(is_caption_noise("(slow piano intro)"));
        assert!(is_caption_noise("[upbeat music]"));
        assert!(is_caption_noise("(hareketli müzik çalıyor)"));
        assert!(!is_caption_noise("(play that music)"));
        assert!(!is_caption_noise("(feel the beat)"));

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
    fn caption_language_rwby_31_tracks_and_ambiguity() {
        // Gerçek hata: RWBY "White" Trailer (Vt9vl8iAN5Q) — 31 elle yazılmış dil, ASR yok, ilk sıra Arapça.
        let rwby_langs = [
            "ar", "bg", "zh-CN", "zh-TW", "hr", "cs", "da", "nl", "en", "en-GB", "fi", "fr", "de",
            "el", "he", "hi", "hu", "id", "it", "ja", "ko", "no", "pl", "pt", "pt-BR", "ro", "ru",
            "es", "sv", "th", "tr",
        ];
        let tracks: Vec<CaptionTrack> = rwby_langs.iter().map(|l| cap(l, false, false)).collect();
        let rwby = mk_track("Vt9vl8iAN5Q", "RWBY \"White\" Trailer", "RWBY", 213.0);
        let picked = pick_caption(&tracks, &rwby, None).expect("İngilizce seçilmeli");
        assert_eq!(lang_base(&picked.lang), "en");

        // Belirsiz romanize Japonca video (Shinunoga E Wa Live): ASR yok, hi ve ja var → körlemesine hi seçilmemeli!
        let ja_vid = mk_track("ja1", "Shinunoga E Wa Live", "Fujii Kaze", 190.0);
        let ambig = [cap("hi", false, false), cap("ja", false, false)];
        assert!(pick_caption(&ambig, &ja_vid, None).is_none());
        // Başka kaynaktan dil ipucu ("ja") gelirse Japonca seçilir.
        assert_eq!(pick_caption(&ambig, &ja_vid, Some("ja")).unwrap().lang, "ja");

        // Bölge kodu eşleme: en-US → en
        let en_us = [cap("ar", false, false), cap("en-US", false, false)];
        assert_eq!(pick_caption(&en_us, &rwby, None).unwrap().lang, "en-US");

        // ASR Türkçe iken yalnız İngilizce manuel iz → reddet
        let susamam = mk_track("L5K3IxINr7A", "Susamam", "Şanışer", 895.0);
        assert!(pick_caption(&[cap("en", false, false), cap("tr", true, false)], &susamam, None).is_none());
        // Türkçe manuel iz varsa seç
        assert_eq!(pick_caption(&[cap("en", false, false), cap("tr", false, false), cap("tr", true, false)], &susamam, None).unwrap().lang, "tr");
        // Tek manuel iz varsa belirsiz başlıkta kabul
        let unk = mk_track("u1", "Xyzq", "Abcd", 180.0);
        assert_eq!(pick_caption(&[cap("fr", false, false)], &unk, None).unwrap().lang, "fr");
        // YouTube varsayılan iz bilgisi varsa onu seç
        let def_tracks = [cap("ar", false, false), cap("de", false, true), cap("fr", false, false)];
        assert_eq!(pick_caption(&def_tracks, &unk, None).unwrap().lang, "de");
    }

    #[test]
    fn lrclib_thresholds_instrumental_and_demotion() {
        // Aynı adlı farklı sanatçı (Hello: Adele vs Lionel Richie) reddedilir.
        let adele = mk_track("1", "Hello", "Adele", 295.0);
        let cls = classify_track(&adele);
        let (_, t_sim, a_sim, _) = score_match(&cls, 295.0, "Hello", "Lionel Richie", 251.0);
        assert!(t_sim > 0.9);
        assert!(a_sim < 0.55);
        assert!(!passes_gate(t_sim, a_sim, Some(44.0)));

        // Enstrümantal koruması: en yüksek puanlı aday enstrümantalse vokal kayda düşme.
        let inst = mk_track("i1", "Nuvole Bianche", "Ludovico Einaudi", 357.0);
        let icls = classify_track(&inst);
        let items = vec![
            json!({"trackName": "Nuvole Bianche", "artistName": "Ludovico Einaudi", "duration": 357.0, "instrumental": true}),
            json!({"trackName": "Nuvole Bianche", "artistName": "Ludovico Einaudi", "duration": 350.0, "instrumental": false, "plainLyrics": "yanlış vokal"}),
        ];
        assert!(matches!(select_lrclib_candidate(&items, &icls, 357.0, "Nuvole Bianche Ludovico Einaudi", None), Some(LrcResult::Instrumental)));

        // Sped up / slowed → zamanlı söz düz metne düşürülür.
        let sped = mk_track("s1", "After Dark (Sped Up + Reverb)", "Mr.Kitty", 210.0);
        let scls = classify_track(&sped);
        assert!(scls.is_speed_remix);
        let items = vec![json!({
            "trackName": "After Dark",
            "artistName": "Mr.Kitty",
            "duration": 259.0,
            "instrumental": false,
            "syncedLyrics": "[00:10.00] I see you",
            "plainLyrics": "I see you"
        })];
        let res = select_lrclib_candidate(&items, &scls, 210.0, "After Dark Mr.Kitty", None).unwrap();
        match res {
            LrcResult::Lyrics(l, _) => assert!(!l.synced, "sped up düz metne düşmeli"),
            _ => panic!("söz bekleniyordu"),
        }
    }

    #[test]
    fn lrclib_instrumental_with_foreign_lyrics() {
        // F17: "Force" sözsüz; LRCLIB'de aynı sanatçının "Lovesick" sözü girilmiş, biri enstrümantal işaretli.
        let t = mk_track("f1", "Force", "Alan Walker", 240.0);
        let cls = classify_track(&t);
        let item = |dur: f64, inst: bool, plain: &str, synced: &str| {
            json!({"trackName": "Force", "artistName": "Alan Walker", "duration": dur, "instrumental": inst, "plainLyrics": plain, "syncedLyrics": synced})
        };
        let pick = |items: &[Value]| select_lrclib_candidate(items, &cls, 240.0, "Force Alan Walker", None);
        let wrong = item(240.0, false, "başka şarkı", "");
        let flagged = item(240.0, true, "", "");
        assert!(matches!(pick(&[wrong.clone(), flagged.clone()]), Some(LrcResult::Doubtful)));
        // Enstrümantal işareti yoksa düz söz geçerli
        assert!(matches!(pick(&[wrong.clone()]), Some(LrcResult::Lyrics(..))));
        // Zamanlı kayıt varsa şarkı sözlüdür
        let timed = item(240.0, false, "söz", "[00:10.00] söz");
        assert!(matches!(pick(&[timed, flagged]), Some(LrcResult::Lyrics(l, _)) if l.synced));
        // Süresi tutmayan enstrümantal sürüm (karaoke, uzun mix) sözü düşürmez
        assert!(matches!(pick(&[wrong, item(300.0, true, "", "")]), Some(LrcResult::Lyrics(..))));
    }

    #[test]
    fn errors_keep_weak_results_out_of_disk_cache() {
        let ly = |synced| Lyrics { synced, source: "LRCLIB".into(), lines: Vec::new(), credit: None };
        assert!(cacheable_despite_error(&FetchOutcome::Found(ly(true))));
        assert!(!cacheable_despite_error(&FetchOutcome::Found(ly(false))));
        assert!(!cacheable_despite_error(&FetchOutcome::Instrumental));
    }

    #[test]
    #[ignore]
    fn live_force_is_instrumental() {
        let opts = FetchOptions::new("Vynz-test (https://github.com/LURIDD/vynz)", None);
        let mut force = mk_track("", "Force", "Alan Walker", 240.0);
        force.source = Source::Spotify;
        let shown = std::sync::Mutex::new(0);
        let r = resolve(&force, &opts, Some(&|_| *shown.lock().unwrap() += 1));
        assert!(matches!(r, FetchOutcome::Instrumental), "{r:?}");
        assert_eq!(*shown.lock().unwrap(), 0, "yanlış söz ara sonuç olarak gösterilmemeli");
        let mut love = mk_track("", "Lovesick", "Alan Walker", 129.0);
        love.source = Source::Spotify;
        assert!(matches!(resolve(&love, &opts, None), FetchOutcome::Found(l) if l.synced));
    }

    #[test]
    fn lrclib_prefers_native_script_over_romaji() {
        // ja_studio_2: Latin başlık ("Lemon" / "Kenshi Yonezu"), aday kümesinde hem Japonca hem romaji var.
        let lemon = mk_track("3NNhrqHZqlI", "Lemon", "Kenshi Yonezu", 257.0);
        let cls = classify_track(&lemon);
        let items = vec![
            json!({
                "trackName": "Lemon",
                "artistName": "Kenshi Yonezu",
                "duration": 257.0,
                "instrumental": false,
                "syncedLyrics": "[00:01.00] Yume naraba dore hodo yokatta deshou\n[00:05.00] Imada ni anata no koto wo yume ni miru"
            }),
            json!({
                "trackName": "Lemon",
                "artistName": "Kenshi Yonezu",
                "duration": 256.0,
                "instrumental": false,
                "syncedLyrics": "[00:01.00] 夢ならばどれほどよかったでしょう\n[00:05.00] 未だにあなたのことを夢にみる"
            }),
        ];
        let res = select_lrclib_candidate(&items, &cls, 257.0, "Lemon Kenshi Yonezu", None).unwrap();
        let LrcResult::Lyrics(ly, _) = res else { panic!("söz bekleniyordu") };
        assert_eq!(lyrics_script(&ly), Some(Script::Japanese));
        assert!(ly.synced);

        // Yalnız Latin aday varsa o kabul edilir.
        let only_latin = vec![items[0].clone()];
        let res2 = select_lrclib_candidate(&only_latin, &cls, 257.0, "Lemon Kenshi Yonezu", None).unwrap();
        assert!(matches!(res2, LrcResult::Lyrics(l, _) if lyrics_script(&l) == Some(Script::Latin)));
    }

    #[test]
    fn remix_keeps_sync_only_when_duration_matches() {
        let d = |title: &str, diff| should_demote_sync(&classify_track(&mk_track("x", title, "A", 200.0)), diff);
        assert!(!d("Song (X Remix)", Some(0.5)));
        assert!(d("Song (X Remix)", Some(5.0)));
        assert!(d("Song (X Remix)", None));
        // Hız değişince süre tutsa bile zamanlama güvenilmez.
        assert!(d("Song (Sped Up)", Some(0.0)));
        assert!(d("Song (Slowed + Reverb)", Some(0.0)));
        assert!(!d("Song", Some(0.5)));
    }

    #[test]
    fn unison_refresh_uses_same_checks_as_first_fetch() {
        let mut t = mk_track("", "After Dark (Sped Up)", "Mr.Kitty", 210.0);
        t.source = Source::SoundCloud;
        let cls = classify_track(&t);
        let body = |song: &str, artist: &str, variant: &str| {
            json!({"data": {"song": song, "artist": artist, "duration": 210.0, "format": "lrc", "variant": variant, "lyrics": "[00:10.00] I see you"}}).to_string()
        };
        let (ly, primary) = checked_unison(&body("After Dark", "Mr.Kitty", "primary"), &t, &cls, false).unwrap();
        assert!(!ly.synced && primary);
        assert!(!checked_unison(&body("After Dark", "Mr.Kitty", "alt"), &t, &cls, false).unwrap().1);
        assert!(checked_unison(&body("Hello", "Adele", "primary"), &t, &cls, false).is_err());
    }

    #[test]
    fn background_refresh_never_downgrades() {
        let ly = |synced, source: &str| Lyrics { synced, source: source.into(), lines: Vec::new(), credit: None };
        let run = |old, outcome| {
            let r = Resolved { outcome, etag: None, query: Vec::new(), cacheable: true };
            match refreshed_payload(old, r).0 {
                CachePayload::Found { lyrics } => lyrics.source,
                _ => panic!("söz silinmemeli"),
            }
        };
        assert_eq!(run(ly(false, "eski"), FetchOutcome::Found(ly(true, "yeni"))), "yeni");
        assert_eq!(run(ly(true, "eski"), FetchOutcome::Found(ly(false, "yeni"))), "eski");
        assert_eq!(run(ly(false, "eski"), FetchOutcome::NotFound), "eski");
    }

    #[test]
    fn disk_cache_ttl_touch_and_prune() {
        let dir = std::env::temp_dir().join(format!("vynz-lyrics-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let t_found = mk_track("abc123", "Test", "Artist", 200.0);
        let t_miss = mk_track("miss99", "Empty", "Artist", 200.0);
        let k_found = cache_key(&t_found);
        let k_miss = cache_key(&t_miss);

        let ly = Lyrics {
            synced: true,
            source: "Unison".into(),
            lines: vec![Line { t: 1.0, end: 3.0, text: "satır".into(), words: Vec::new(), duet: false }],
            credit: Some(Credit { user: "ali".into(), song_url: "https://unison.betterlyrics.org/song/abc123".into(), user_url: "https://unison.betterlyrics.org/curator/1".into() }),
        };

        let t0 = 1_700_000_000u64;
        write_cache_at(&dir, &k_found, CachePayload::Found { lyrics: ly }, Some("W/\"1\"".into()), vec![("v".into(), "abc123".into())], t0);
        write_cache_at(&dir, &k_miss, CachePayload::NotFound, None, Vec::new(), t0);

        // 20 gün sonra bulunan söz okunur, last_used yenilenir, Credit korunur.
        let t20 = t0 + 20 * 24 * 3600;
        let hit = read_cache_at(&dir, &k_found, t20).expect("20 günde taze olmalı");
        assert_eq!(hit.last_used, t20);
        if let CachePayload::Found { lyrics } = hit.payload {
            assert_eq!(lyrics.credit.unwrap().user, "ali");
        } else {
            panic!("Found bekleniyordu");
        }
        // NotFound 1 gün sonra düşer.
        assert!(read_cache_at(&dir, &k_miss, t0 + 25 * 3600).is_none());

        // t20'den 25 gün sonra (t0'dan 45 gün sonra) hâlâ geçerli çünkü t20'de okundu!
        assert!(read_cache_at(&dir, &k_found, t20 + 25 * 24 * 3600).is_some());
        // 31 gün kullanılmazsa silinir.
        assert!(read_cache_at(&dir, &k_found, t20 + 56 * 24 * 3600).is_none());

        // Bozuk dosya sessizce yok sayılır ve prune temizler.
        std::fs::write(cache_path(&dir, "corrupt"), b"{not json").unwrap();
        assert!(read_cache_at(&dir, "corrupt", t0).is_none());
        prune_cache_at(&dir, t0, 10);
        assert!(!cache_path(&dir, "corrupt").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_channel_does_not_wait_for_slow_thread() {
        // Kanal + süre sınırı: yavaş kaynak (2 sn) hızlı kaynağı (20 ms) engellememeli.
        let t0 = Instant::now();
        let (tx, rx) = mpsc::channel::<(&str, bool)>();
        let tx_fast = tx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            let _ = tx_fast.send(("fast", true));
        });
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let _ = tx.send(("slow", false));
        });
        let got = rx.recv_timeout(Duration::from_millis(500)).unwrap();
        assert_eq!(got, ("fast", true));
        assert!(t0.elapsed() < Duration::from_millis(300), "yavaş iş parçacığı bekletmiş: {:?}", t0.elapsed());
    }

    #[test]
    fn priority_order_and_error_distinction() {
        let mk = |src: &str, synced: bool| Lyrics {
            synced,
            source: src.into(),
            lines: vec![Line { t: if synced { 1.0 } else { 0.0 }, end: if synced { 3.0 } else { 0.0 }, text: "satır".into(), words: Vec::new(), duet: false }],
            credit: None,
        };
        // (a) Klip/canlıda altyazı Unison'dan önce gelir
        let r = choose_final_outcome(true, Some(mk("Unison", true)), Some(mk("YouTube Music", true)), Some(mk("LRCLIB", true)), Some(mk("YouTube CC (en)", true)), false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "YouTube CC (en)"));

        // (b) Normal parçada Unison > YTM > LRCLIB > Captions
        let r = choose_final_outcome(false, Some(mk("Unison", true)), Some(mk("YouTube Music", true)), Some(mk("LRCLIB", true)), Some(mk("YouTube CC (en)", true)), false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "Unison"));
        let r = choose_final_outcome(false, None, Some(mk("YouTube Music", true)), Some(mk("LRCLIB", true)), Some(mk("YouTube CC (en)", true)), false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "YouTube Music"));
        let r = choose_final_outcome(false, None, None, Some(mk("LRCLIB", true)), Some(mk("YouTube CC (en)", true)), false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "LRCLIB"));
        let r = choose_final_outcome(false, Some(mk("Unison", false)), None, None, Some(mk("YouTube CC (en)", true)), false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "YouTube CC (en)"));

        // Zamanlı yoksa düz metin sırası: Unison → YTM → LRCLIB
        let r = choose_final_outcome(false, Some(mk("Unison", false)), Some(mk("YouTube Music", false)), Some(mk("LRCLIB", false)), None, false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "Unison"));
        let r = choose_final_outcome(false, None, Some(mk("YouTube Music", false)), Some(mk("LRCLIB", false)), None, false, None);
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "YouTube Music"));

        // Bağlantı hatası ≠ söz yok
        let r = choose_final_outcome(false, None, None, None, None, false, Some("ağ koptu".into()));
        assert!(matches!(r, FetchOutcome::TransientError(_)));
        let r = choose_final_outcome(false, None, None, None, None, false, None);
        assert!(matches!(r, FetchOutcome::NotFound));
        let r = choose_final_outcome(false, None, None, None, None, true, None);
        assert!(matches!(r, FetchOutcome::Instrumental));
        // Bir kaynak hata verdi ama diğeri söz buldu → Found
        let r = choose_final_outcome(false, None, None, Some(mk("LRCLIB", true)), None, false, Some("Unison timeout".into()));
        assert!(matches!(r, FetchOutcome::Found(l) if l.source == "LRCLIB"));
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
        // Yabancı kelimeyle başlayan satır çoğunluğun yönünü alır.
        assert!(is_rtl("CEO ماشي كأني متقوليش يسطا"));
        assert!(!is_rtl("حبيبي come back to me"));
    }

    #[test]
    fn caption_leading_latin_follows_the_audio() {
        let body = |first: &str| {
            serde_json::json!({"events": [
                {"tStartMs": 39920, "dDurationMs": 5560, "segs": [{"utf8": first}]},
                {"tStartMs": 46000, "dDurationMs": 2000, "segs": [{"utf8": "زي الديكور"}]},
                {"tStartMs": 49000, "dDurationMs": 2000, "segs": [{"utf8": "باقوم و اشد"}]},
                {"tStartMs": 52000, "dDurationMs": 2000, "segs": [{"utf8": "لو فرس"}]},
            ]})
            .to_string()
        };
        let heard = |words: &[(&str, i32)]| {
            let segs: Vec<_> = words.iter().map(|(w, o)| serde_json::json!({"utf8": w, "tOffsetMs": o})).collect();
            parse_asr_words(&serde_json::json!({"events": [{"tStartMs": 39920, "segs": segs}]}).to_string())
        };
        let ceo = " CEO ماشي كأني\n متقوليش يسطا و يا برو";
        // Coolpix, Shahyn – CEO: şarkıcı "ماشي كأني CEO" diyor.
        let real = heard(&[
            (">> مش", 0), (" كإني", 200), (" سي", 560), (" إي", 920), (" أو،", 1080), (" [موسيقى]", 1345),
            (" بوليش", 1760), (" أسطى", 2160), (" يا", 2400),
        ]);
        let (lines, suspect) = parse_yt_json3_heard(&body(ceo), &real).unwrap();
        assert!(suspect);
        assert_eq!(lines[0].text, "ماشي كأني CEO متقوليش يسطا و يا برو");
        // Gerçekten başta söylenen kelime ve dökümü olmayan şarkı olduğu gibi kalır.
        let first = heard(&[("سي", 0), (" إي", 200), (" أو", 400), (" ماشي", 700), (" كأني", 900), (" متقوليش", 1300)]);
        for h in [&first[..], &[]] {
            assert_eq!(parse_yt_json3_heard(&body(ceo), h).unwrap().0[0].text, "CEO ماشي كأني متقوليش يسطا و يا برو");
        }
        assert!(!parse_yt_json3_heard(&body("ماشي كأني CEO"), &[]).unwrap().1);
        assert!(!parse_yt_json3_heard(&body("just like that"), &[]).unwrap().1);

        let mut ly = Lyrics { synced: true, source: "YouTube CC (ar)".into(), lines, credit: None };
        assert!(needs_cc_order(false, &ly) && !needs_cc_order(true, &ly));
        ly.source = "LRCLIB".into();
        assert!(!needs_cc_order(false, &ly));
    }

    #[test]
    fn mixed_direction_lines() {
        for s in ["CEO ماشي كأني", "زي Jürgen Klopp", "♪"] {
            assert!(line_rtl(s, true), "{s}");
            assert!(!line_rtl(s, false), "{s}");
        }
        assert!(line_rtl("ماشي كأني", false));
        assert!(!line_rtl("Drop, aye", true));
        assert_eq!(with_dir_mark("CEO ماشي كأني", true), "\u{200F}CEO ماشي كأني");
        assert_eq!(with_dir_mark("ماشي كأني", true), "ماشي كأني");
        assert_eq!(with_dir_mark("♪", true), "♪");
        assert_eq!(strip_dir_mark(&with_dir_mark("CEO ماشي كأني", true)), "CEO ماشي كأني");
        assert_eq!(visual_order(&["CEO", "ماشي", "كأني"], true), [2, 1, 0]);
        assert_eq!(visual_order(&["قولوا", "Pixel", "Boy", "ماشي"], true), [3, 1, 2, 0]);
        assert_eq!(visual_order(&["one", "two"], false), [0, 1]);
        assert_eq!(visual_order(&["say", "يا", "حبيبي", "now"], false), [0, 2, 1, 3]);
    }

    #[test]
    fn long_source_end_is_capped() {
        let mut lines = vec![
            Line { t: 114.33, end: 116.75, text: "Lokavt bir hak değil garabet çekip grev halayı".into(), words: Vec::new(), duet: false },
            Line { t: 116.75, end: 153.71, text: "Basın kime yarandı siktir, iş birlikçi alayı".into(), words: Vec::new(), duet: false },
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
        let mut lines = vec![Line { t: 10.0, end: 14.0, text: "bir iki üç dört".into(), words: Vec::new(), duet: false }];
        fill_ends(&mut lines);
        let ly = Lyrics { synced: true, source: String::new(), lines, credit: None };
        assert_eq!(locate(&ly, 9.0), None);
        assert_eq!(locate(&ly, 10.0).map(|x| x.1), Some(0));
        assert_eq!(locate(&ly, 14.0).map(|x| x.1), Some(4));
        let (_, k, f) = locate(&ly, 11.5).unwrap();
        assert!(k == 1 && f >= 0.0 && f <= 1.0);
        assert!(gap(&ly, 5.0).is_some());
        assert!(gap(&ly, 12.0).is_none());
    }

    /// Ağ ister: `cargo test -p vynz-core live_lyrics_checks -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_lyrics_checks() {
        let ua = "Vynz/0.5.7-test (https://github.com/LURIDD/vynz)";
        let opts = FetchOptions::new(ua, None);

        // 1. RWBY "White" Trailer → İngilizce (hem altyazı hem resolve)
        let rwby = mk_track("Vt9vl8iAN5Q", "RWBY \"White\" Trailer", "RWBY", 213.0);
        let raw_tracks = ytfast::caption_tracks_with_timeout(&rwby.id, Duration::from_secs(6));
        println!("RWBY tracks count={:?} first3={:?}", raw_tracks.as_ref().map(|v| v.len()), raw_tracks.as_ref().map(|v| v.iter().take(3).map(|c| (&c.lang, c.is_asr, c.is_default)).collect::<Vec<_>>()));
        let rwby_cap = from_youtube_captions(&rwby, None, Duration::from_secs(6));
        println!("RWBY cap: {:?}", rwby_cap.as_ref().map(|l| (&l.source, l.lines.len(), lyrics_script(l))));
        match resolve(&rwby, &opts, None) {
            FetchOutcome::Found(l) => {
                println!("RWBY: source={} synced={} lines={} script={:?}", l.source, l.synced, l.lines.len(), lyrics_script(&l));
                assert_eq!(lyrics_script(&l), Some(Script::Latin), "RWBY Arapça değil İngilizce olmalı");
                assert!(!l.source.contains("(ar)"), "RWBY Arapça altyazı olmamalı: {}", l.source);
            }
            other => panic!("RWBY beklenmedik sonuç: {other:?}"),
        }

        // 2. ja_studio_2 (Lemon / Kenshi Yonezu) LRCLIB → Japonca yazı
        let lemon = mk_track("3NNhrqHZqlI", "Lemon", "Kenshi Yonezu", 257.0);
        let lcls = classify_track(&lemon);
        let lres = lrclib_search_scored(&lemon, &lcls, None, ua, Duration::from_secs(6)).unwrap();
        let Some(LrcResult::Lyrics(lly, _)) = lres else { panic!("ja_studio_2 LRCLIB bulunamadı") };
        println!("ja_studio_2 LRCLIB: synced={} lines={} script={:?}", lly.synced, lly.lines.len(), lyrics_script(&lly));
        assert_eq!(lyrics_script(&lly), Some(Script::Japanese));

        // 3. ja_studio_3 (うっせぇわ - Usseewa / Ado) LRCLIB → Japonca yazı
        let usseewa = mk_track("GtPLYvYeZ_4", "うっせぇわ - Usseewa", "Ado", 207.0);
        let ucls = classify_track(&usseewa);
        let ures = lrclib_search_scored(&usseewa, &ucls, None, ua, Duration::from_secs(6)).unwrap();
        let Some(LrcResult::Lyrics(uly, _)) = ures else { panic!("ja_studio_3 LRCLIB bulunamadı") };
        println!("ja_studio_3 LRCLIB: synced={} lines={} script={:?}", uly.synced, uly.lines.len(), lyrics_script(&uly));
        assert_eq!(lyrics_script(&uly), Some(Script::Japanese));

        // 4. Arapça bir şarkı (Tamally Maak / Amr Diab)
        let ar = mk_track("UuADYIYRmA8", "Tamally Maak", "Amr Diab", 272.0);
        match resolve(&ar, &opts, None) {
            FetchOutcome::Found(l) => {
                println!("Tamally Maak: source={} synced={} lines={} script={:?}", l.source, l.synced, l.lines.len(), lyrics_script(&l));
                assert_eq!(lyrics_script(&l), Some(Script::Arabic));
            }
            other => panic!("Tamally Maak beklenmedik sonuç: {other:?}"),
        }

        // 5. Susamam (Şanışer)
        let susamam = mk_track("L5K3IxINr7A", "Susamam (feat. Deniz Tekin, Beta Berk Bayındır, Mirac & Sokrat St)", "Şanışer", 895.0);
        match resolve(&susamam, &opts, None) {
            FetchOutcome::Found(l) => {
                println!("Susamam: source={} synced={} lines={}", l.source, l.synced, l.lines.len());
                assert!(!l.source.contains("(en)") && !l.source.contains("(de"), "Susamam çeviri altyazı olmamalı: {}", l.source);
            }
            other => panic!("Susamam beklenmedik sonuç: {other:?}"),
        }
    }

    /// 53 şarkılık küme canlı ölçümü (söz metni yazdırılmaz):
    /// `cargo test -p vynz-core bench_dataset_53 -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_dataset_53() {
        let path = "/home/luridd/.ajanlar/devir/vynz-soz-bulma/dataset.json";
        let raw = std::fs::read_to_string(path).expect("dataset.json okunamadı");
        let rows: Vec<Value> = serde_json::from_str(&raw).expect("dataset.json ayrıştırılamadı");
        let ua = "Vynz/0.5.7-bench (https://github.com/LURIDD/vynz)";
        let opts = FetchOptions::new(ua, None);
        let mut times: Vec<u128> = Vec::with_capacity(rows.len());
        let (mut found_synced, mut found_plain, mut inst, mut not_found, mut net_err) = (0usize, 0usize, 0usize, 0usize, 0usize);

        println!("| # | Anahtar | Kategori | Sonuç | Kaynak | Zamanlı | Yazı | Satır | Süre (ms) |");
        println!("| ---: | :--- | :--- | :--- | :--- | :--- | :--- | ---: | ---: |");
        for (i, r) in rows.iter().enumerate() {
            let key = r["key"].as_str().unwrap_or("");
            let cat = r["category"].as_str().unwrap_or("");
            let src = match r["source"].as_str().unwrap_or("ytm") {
                "ytm" => Source::Ytm,
                "soundcloud" => Source::SoundCloud,
                _ => Source::Spotify,
            };
            let t = TrackInfo {
                source: src,
                id: r["id"].as_str().unwrap_or("").into(),
                title: r["title"].as_str().unwrap_or("").into(),
                artist: r["artist"].as_str().unwrap_or("").into(),
                album: r["album"].as_str().unwrap_or("").into(),
                duration: r["duration"].as_f64().unwrap_or(0.0) as f32,
                thumb: String::new(),
                url: None,
            };
            let t0 = Instant::now();
            let out = resolve(&t, &opts, None);
            let ms = t0.elapsed().as_millis();
            times.push(ms);
            match out {
                FetchOutcome::Found(l) => {
                    if l.synced {
                        found_synced += 1;
                    } else {
                        found_plain += 1;
                    }
                    let sc = lyrics_script(&l).map(|s| format!("{s:?}")).unwrap_or_else(|| "-".into());
                    println!(
                        "| {} | `{}` | {} | Found | {} | {} | {} | {} | {} |",
                        i + 1, key, cat, l.source, if l.synced { "evet" } else { "hayır" }, sc, l.lines.len(), ms
                    );
                }
                FetchOutcome::Instrumental => {
                    inst += 1;
                    println!("| {} | `{}` | {} | Instrumental | - | - | - | 0 | {} |", i + 1, key, cat, ms);
                }
                FetchOutcome::NotFound => {
                    not_found += 1;
                    println!("| {} | `{}` | {} | NotFound | - | - | - | 0 | {} |", i + 1, key, cat, ms);
                }
                FetchOutcome::TransientError(e) => {
                    net_err += 1;
                    println!("| {} | `{}` | {} | TransientError | {} | - | - | 0 | {} |", i + 1, key, cat, e.replace('|', "/"), ms);
                }
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        times.sort_unstable();
        let med = times.get(times.len() / 2).copied().unwrap_or(0);
        let p95 = times.get((times.len() * 95) / 100).copied().unwrap_or(0);
        let max = times.last().copied().unwrap_or(0);
        println!(
            "\nÖZET: toplam={} found_synced={} found_plain={} instrumental={} not_found={} transient_err={} | ortanca={}ms p95={}ms en_kötü={}ms",
            rows.len(), found_synced, found_plain, inst, not_found, net_err, med, p95, max
        );
    }

    #[test]
    fn ttml_duet_agents_two_persons_and_group() {
        let xml = r#"
        <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
          <head>
            <metadata>
              <ttm:agent xml:id="v1" type="person"/>
              <ttm:agent xml:id="v2" type="person"/>
              <ttm:agent xml:id="v1000" type="group"/>
              <ttm:agent xml:id="all" type="group"/>
            </metadata>
          </head>
          <body>
            <div>
              <p begin="0:01.0" end="0:03.0" ttm:agent="v1">Birinci şarkıcı</p>
              <p begin="0:04.0" end="0:06.0" ttm:agent="v2">İkinci şarkıcı</p>
              <p begin="0:07.0" end="0:09.0" ttm:agent="v1000">Hep birlikte</p>
              <p begin="0:10.0" end="0:12.0" ttm:agent="all">Koro ortak</p>
              <p begin="0:13.0" end="0:15.0" ttm:agent="v2">Tekrar ikinci</p>
            </div>
          </body>
        </tt>"#;
        let lines = parse_ttml(xml).unwrap();
        assert_eq!(lines.len(), 5);
        assert!(!lines[0].duet, "ilk kişi birinci tarafta");
        assert!(lines[1].duet, "ikinci kişi düet işaretli");
        assert!(!lines[2].duet, "v1000 ortak ajan birinci tarafta kalır");
        assert!(!lines[3].duet, "type=group ortak ajan birinci tarafta kalır");
        assert!(lines[4].duet, "ikinci kişi tekrar düet");
    }

    #[test]
    fn ttml_duet_agent_inheritance_and_single_agent() {
        // div/body'den devralma ve v1000 üstbilgisiz ortak ajan
        let xml = r#"
        <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
          <body ttm:agent="v1">
            <div>
              <p begin="0:01.0" end="0:02.0">Body'den devralınan</p>
            </div>
            <div ttm:agent="v2">
              <p begin="0:03.0" end="0:04.0">Div'den devralınan</p>
              <p begin="0:05.0" end="0:06.0" ttm:agent="v1000">Üstbilgisiz v1000</p>
            </div>
          </body>
        </tt>"#;
        let lines = parse_ttml(xml).unwrap();
        assert_eq!(lines.len(), 3);
        assert!(!lines[0].duet);
        assert!(lines[1].duet);
        assert!(!lines[2].duet);

        // Tek ajan varsa hiçbir satır düet olmaz
        let single = r#"
        <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
          <body>
            <div ttm:agent="v1">
              <p begin="0:01.0" end="0:02.0">Tek şarkıcı bir</p>
              <p begin="0:03.0" end="0:04.0">Tek şarkıcı iki</p>
            </div>
          </body>
        </tt>"#;
        let slines = parse_ttml(single).unwrap();
        assert_eq!(slines.len(), 2);
        assert!(slines.iter().all(|l| !l.duet));
    }

    #[test]
    fn old_cache_json_without_duet_field_deserializes() {
        let old_json = r#"{
            "version": 1,
            "saved_at": 1700000000,
            "last_used": 1700000000,
            "payload": {
                "kind": "Found",
                "lyrics": {
                    "synced": true,
                    "source": "Unison",
                    "lines": [
                        { "t": 1.0, "end": 3.0, "text": "eski satır", "words": [] }
                    ],
                    "credit": null
                }
            }
        }"#;
        let entry: CacheEntry = serde_json::from_str(old_json).expect("eski önbellek okunmalı");
        match entry.payload {
            CachePayload::Found { lyrics } => {
                assert_eq!(lyrics.lines.len(), 1);
                assert_eq!(lyrics.lines[0].text, "eski satır");
                assert!(!lyrics.lines[0].duet);
            }
            _ => panic!("Found bekleniyordu"),
        }
    }

    #[test]
    fn mini_select_before_middle_and_last() {
        let ly = Lyrics {
            synced: true,
            source: "Unison".into(),
            lines: vec![
                Line { t: 10.0, end: 13.0, text: "ilk".into(), words: Vec::new(), duet: false },
                Line { t: 14.0, end: 17.0, text: "orta".into(), words: Vec::new(), duet: false },
                Line { t: 18.0, end: 21.0, text: "son".into(), words: Vec::new(), duet: false },
            ],
            credit: None,
        };
        // Başlangıç öncesi
        assert_eq!(mini_select(&ly, 2.0), MiniSelection { active: None, next: Some(0), next2: Some(1) });
        // İlk satır
        assert_eq!(mini_select(&ly, 10.5), MiniSelection { active: Some(0), next: Some(1), next2: Some(2) });
        // Ara (orta satır)
        assert_eq!(mini_select(&ly, 15.0), MiniSelection { active: Some(1), next: Some(2), next2: None });
        // Son satır
        assert_eq!(mini_select(&ly, 25.0), MiniSelection { active: Some(2), next: None, next2: None });
        // Zamansız söz
        let plain = Lyrics { synced: false, ..ly };
        assert_eq!(mini_select(&plain, 15.0), MiniSelection { active: None, next: None, next2: None });
    }
}
