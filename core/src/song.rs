// Şarkı kimliği: aynı kaydın farklı yüklemeleri (klip, albüm, "Topic") tek şarkı sayılır.
// Farklı kayıtlar (remix, canlı, akustik, cover, hızlandırılmış) ayrı kalır.

use std::collections::{HashMap, HashSet};

use crate::model::{norm_artist, TrackInfo};

/// Farklı bir kayıt olduğunu gösteren ekler: başlıkta kalır, kimliği ayırır.
const VERSION: &[&str] = &[
    "remix", "mix", "live", "canli", "konser", "concert", "acoustic", "akustik", "cover", "instrumental", "karaoke",
    "slowed", "sped", "speed", "nightcore", "reverb", "8d", "vip", "extended", "edit", "version", "versiyon", "ver",
    "demo", "session", "unplugged", "mashup", "bootleg", "flip", "phonk", "ライブ", "라이브", "カバー", "커버",
];

/// Yalnız yüklemeyi anlatan ekler: kimliğe girmez.
const NOISE: &[&str] = &[
    "official", "resmi", "video", "audio", "lyric", "lyrics", "mv", "m v", "hd", "hq", "4k", "remaster", "remastered",
    "visualizer", "visualiser", "klip", "clip", "clipe", "explicit", "clean", "뮤직비디오",
];

/// Konuk ve yapımcı adları: aynı kayıtta yazılıp yazılmaması yüklemeye göre değişir.
const CREDIT: &[&str] = &["feat", "ft", "featuring", "prod"];

/// Küçük harf, Türkçe harfler sade, noktalama boşluk.
fn fold(s: &str) -> String {
    let s: String = s
        .to_lowercase()
        .chars()
        .filter(|c| *c != '\u{307}') // "İ" küçülünce kalan birleşen nokta
        .map(|c| match c {
            'ç' => 'c',
            'ğ' => 'g',
            'ı' | 'î' | 'í' => 'i',
            'ö' | 'ó' | 'ô' => 'o',
            'ş' => 's',
            'ü' | 'ú' | 'û' => 'u',
            'â' | 'á' | 'à' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'ñ' => 'n',
            '\'' | '’' => '\'',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .filter(|c| *c != '\'')
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has(folded: &str, words: &[&str]) -> bool {
    let padded = format!(" {folded} ");
    words.iter().any(|w| padded.contains(&format!(" {w} ")))
}

/// Parantez içi ya da " - " sonrası ek kimliğe girsin mi?
fn keeps(extra: &str) -> bool {
    let f = fold(extra);
    if f.is_empty() {
        return false;
    }
    let first = f.split(' ').next().unwrap_or("");
    if CREDIT.contains(&first) {
        return false;
    }
    has(&f, VERSION) || !has(&f, NOISE)
}

/// Başlığın kimlik biçimi: yükleme gürültüsü atılmış, sürüm ekleri korunmuş.
fn title_id(title: &str, lead: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut main = String::new();
    let mut inner = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' | '【' | '（' => {
                depth += 1;
                inner.push(' ');
            }
            ')' | ']' | '】' | '）' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if keeps(&inner) {
                        parts.push(fold(&inner));
                    }
                    inner.clear();
                }
            }
            _ if depth > 0 => inner.push(c),
            _ => main.push(c),
        }
    }
    if keeps(&inner) {
        parts.push(fold(&inner)); // kapanmamış parantez
    }
    let mut segs: Vec<String> = main
        .split(" - ")
        .flat_map(|s| s.split(" | "))
        .enumerate()
        .filter(|(i, s)| *i == 0 || keeps(s))
        .map(|(_, s)| fold(s))
        .filter(|s| !s.is_empty())
        .collect();
    // "Sanatçı - Şarkı" biçimindeki video başlıkları
    if segs.len() > 1 && segs[0] == lead {
        segs.remove(0);
    }
    let mut out = segs.join(" ");
    for m in CREDIT {
        if let Some(i) = out.find(&format!(" {m} ")) {
            out.truncate(i);
        }
    }
    // Sıra farkı kimliği ayırmasın.
    parts.sort();
    for p in parts {
        out.push(' ');
        out.push_str(&p);
    }
    out.trim().to_string()
}

/// Kaynaktan ve yüklemeden bağımsız şarkı kimliği. Ad ya da sanatçı yoksa parça anahtarı.
pub fn song_id(t: &TrackInfo) -> String {
    let lead = norm_artist(&t.artist);
    let title = title_id(&t.title, &lead);
    if lead.is_empty() || title.is_empty() {
        return t.key();
    }
    // "A ve B" ile "A, B" aynı şarkının iki yazımı: kimliğe yalnız ilk ad girer.
    let first = joint_parts(t.artist.split(',').next().unwrap_or("")).into_iter().next().unwrap_or(lead);
    format!("{first}\t{title}")
}

/// Virgül ve "feat." ile ayrılmış adlar, yazıldığı gibi.
fn raw_credits(artist: &str) -> Vec<String> {
    let mut s = artist.to_string();
    for sep in [" feat. ", " ft. ", " Feat. ", " Ft. "] {
        s = s.replace(sep, ",");
    }
    s.split(',').map(str::to_string).collect()
}

/// Parçada adı geçen bütün sanatçılar (asıl sanatçı başta), sadeleştirilmiş.
/// " & " ve " ve " burada ayrılmaz ("Simon & Garfunkel" tek addır); kanıtla ayırma: `ArtistBook`.
pub fn credited_artists(t: &TrackInfo) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in raw_credits(&t.artist).iter().map(|a| norm_artist(a)) {
        if !a.is_empty() && !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// YouTube Music'in iki sanatçıyı tek ad gibi yazarken kullandığı bağlaçlar (arayüz diline göre).
const JOINT: &[&str] = &[" ve ", " & ", " e "];

fn joint_parts(name: &str) -> Vec<String> {
    let mut s = name.to_string();
    for sep in JOINT {
        s = s.replace(sep, "\n");
    }
    s.split('\n').map(norm_artist).filter(|a| !a.is_empty()).collect()
}

/// Parçada geçebilecek bütün adlar, "ve" ile yazılanlar da kanıt aranmadan bölünmüş. Yalnız
/// "bu sanatçı daha önce dinlendi mi?" sorusu için: kaynaklar aynı ikiliyi iki türlü yazıyor.
pub fn possible_artists(t: &TrackInfo) -> Vec<String> {
    raw_credits(&t.artist).iter().flat_map(|a| joint_parts(a)).collect()
}

/// Birlikte yazılan sanatçıları ayırır: "KoruSe ve mzmff" iki kişi, "mor ve ötesi" tek gruptur.
/// Ad yalnız kanıt varsa bölünür: parçalardan biri başka bir şarkıda ötekiler olmadan geçiyorsa.
#[derive(Default)]
pub struct ArtistBook {
    /// Sanatçı -> adının geçtiği künyeler (her künye, parçalarına ayrılmış adlar).
    credits: HashMap<String, Vec<HashSet<String>>>,
}

impl ArtistBook {
    pub fn new<'a>(tracks: impl IntoIterator<Item = &'a TrackInfo>) -> Self {
        let mut seen = HashSet::new();
        let mut credits: HashMap<String, Vec<HashSet<String>>> = HashMap::new();
        for t in tracks {
            if !seen.insert(t.artist.as_str()) {
                continue;
            }
            let names: HashSet<String> = raw_credits(&t.artist).iter().flat_map(|a| joint_parts(a)).collect();
            for n in &names {
                credits.entry(n.clone()).or_default().push(names.clone());
            }
        }
        Self { credits }
    }

    /// Parçada adı geçen bütün sanatçılar (asıl sanatçı başta).
    pub fn artists(&self, t: &TrackInfo) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for raw in raw_credits(&t.artist) {
            let parts = joint_parts(&raw);
            let apart = parts.len() > 1
                && parts.iter().any(|p| self.credits.get(p).is_some_and(|sets| sets.iter().any(|s| parts.iter().any(|q| !s.contains(q)))));
            for a in if apart { parts } else { vec![norm_artist(&raw)] } {
                if !a.is_empty() && !out.contains(&a) {
                    out.push(a);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn id(title: &str, artist: &str) -> String {
        song_id(&TrackInfo {
            source: Source::Ytm,
            id: format!("{title}{artist}"),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration: 200.0,
            thumb: String::new(),
            url: None,
        })
    }

    #[test]
    fn uploads_of_the_same_recording_share_an_id() {
        let base = id("Gece Işığı", "Örnek");
        for t in [
            "Gece Işığı (Official Video)",
            "Örnek - Gece Işığı [Official Music Video]",
            "Gece Işığı (Resmi Klip)",
            "Gece Işığı - Remastered 2011",
            "GECE IŞIĞI (feat. Başkası)",
            "Gece Işığı ft. Başkası",
            "Gece Işığı (Lyrics)",
        ] {
            // Türkçe büyük I küçülünce "i" olur; sadeleştirme ikisini eşitler.
            assert_eq!(id(t, "Örnek"), base, "{t}");
        }
        assert_eq!(id("Gece Işığı", "Örnek, Başkası"), base);
    }

    #[test]
    fn different_recordings_stay_apart() {
        let titles = [
            "Song", "Song (Remix)", "Song (Other Remix)", "Song (Live)", "Song - Live at Arena", "Song (Acoustic)", "Song (Cover)",
            "Song (Slowed + Reverb)", "Song (Instrumental)", "Song (Part 2)", "Song (Official Live Video)",
        ];
        let ids: std::collections::HashSet<String> = titles.iter().map(|t| id(t, "A")).collect();
        assert_eq!(ids.len(), titles.len());
        assert_ne!(id("Song", "A"), id("Song", "B"));
    }

    #[test]
    fn missing_names_fall_back_to_the_key() {
        assert_ne!(id("", "A"), id("", ""));
        assert_ne!(id("(Official Video)", "A"), id("[Audio]", "A"));
        assert_ne!(id("夜に駆ける", "YOASOBI"), id("群青", "YOASOBI"));
    }

    #[test]
    fn joint_names_split_only_with_evidence() {
        let t = |artist: &str| TrackInfo { artist: artist.into(), title: "x".into(), id: artist.into(), ..blank() };
        let list = [t("KoruSe ve mzmff"), t("mzmff ve baitiki"), t("mor ve ötesi"), t("mor, ötesi"), t("Simon & Garfunkel"), t("ALRT ve Liam Elliott"), t("ALRT")];
        let b = ArtistBook::new(&list);
        assert_eq!(b.artists(&list[0]), ["koruse", "mzmff"]);
        assert_eq!(b.artists(&list[1]), ["mzmff", "baitiki"]);
        assert_eq!(b.artists(&list[2]).len(), 1);
        assert_eq!(b.artists(&list[4]).len(), 1);
        assert_eq!(b.artists(&list[5]), ["alrt", "liam elliott"]);
    }

    #[test]
    fn joint_and_comma_spellings_are_the_same_song() {
        assert_eq!(id("Seven Nation Army", "Gaullin ve Julian Perretta"), id("Seven Nation Army", "Gaullin, Julian Perretta"));
        assert_eq!(id("Yaz Yaz Yaz", "mor ve ötesi"), id("Yaz Yaz Yaz", "mor, ötesi"));
        assert_ne!(id("Creep", "Radiohead"), id("Creep", "TLC"));
    }

    fn blank() -> TrackInfo {
        TrackInfo { source: Source::Ytm, id: String::new(), title: String::new(), artist: String::new(), album: String::new(), duration: 200.0, thumb: String::new(), url: None }
    }

    #[test]
    fn credited_artists_include_guests() {
        let mut t = TrackInfo { source: Source::Ytm, id: "x".into(), title: "S".into(), artist: "A, B feat. C".into(), album: String::new(), duration: 0.0, thumb: String::new(), url: None };
        assert_eq!(credited_artists(&t), ["a", "b", "c"]);
        t.artist = "Simon & Garfunkel".into();
        assert_eq!(credited_artists(&t).len(), 1);
    }
}
