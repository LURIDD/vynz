// Öneri algoritması: dinleme geçmişinden kişisel ana sayfa rafları (masaüstü + Android ortak).
//
// 1. Tohumlar: puanı en yüksek şarkılar (her sanatçıdan en çok bir tane, en çok 8;
//    "Bunu daha çok öner" +4 ile en üste çıkar).
// 2. Her tohum için YouTube Music radyosu (benzer şarkılar).
// 3. Aday puanı = Σ tohum ağırlığı × radyodaki yakınlık
//                 + sevilen sanatçı bonusu − sevilmeyen sanatçı cezası
//                 − yakın zamanda çalındıysa ceza; atlananlar ve beğenilmeyenler elenir.
// 4. Çeşitlilik: her sanatçıdan en çok 2 şarkı.

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::listens::Listen;
use crate::model::{norm_artist, Section, Source, TrackInfo};
use crate::sync::Dislikes;

/// Sinyallerin yarı ömrü (gün): eski dinlemeler daha az sayılır.
pub const HALF_LIFE_DAYS: f64 = 21.0;

/// "Daha çok öner" ağırlığı (beğeni +3, İlgilenmiyorum −2.5).
pub const BOOST: f32 = 4.0;

/// En fazla tohum sayısı.
pub const MAX_SEEDS: usize = 8;

/// Zevkler ekranındaki müzik türleri: (kimlik, görünen ad, örnek şarkı arama sorgusu).
pub const GENRES: &[(&str, &str, &str)] = &[
    ("tr-rock", "Türkçe Rock", "Türkçe rock en iyi şarkılar"),
    ("tr-pop", "Türkçe Pop", "Türkçe pop hit şarkılar"),
    ("tr-rap", "Türkçe Rap", "Türkçe rap hip hop"),
    ("indie", "Indie & Alternatif", "indie alternative songs"),
    ("lofi", "Lo-Fi & Chill", "lofi chill beats"),
    ("synthwave", "Elektronik & Synthwave", "synthwave electronic retrowave"),
    ("metal", "Metal & Hard Rock", "metal hard rock songs"),
    ("hiphop", "Hip-Hop & R&B", "hip hop r&b songs"),
    ("jazz", "Caz & Blues", "jazz blues songs"),
    ("classical", "Klasik & Piyano", "classical piano music"),
    ("arabesk", "Arabesk & Fantazi", "arabesk klasik şarkılar"),
    ("phonk", "Phonk & Drift", "phonk drift music"),
    ("anime", "Anime & Oyun", "anime ost game soundtrack"),
    ("retro", "80'ler & 90'lar", "80s 90s retro hits"),
];

pub fn genre_query(id: &str) -> Option<&'static str> {
    GENRES.iter().find(|(gid, _, _)| *gid == id).map(|(_, _, q)| *q)
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Dosya sisteminden bağımsız dinleme ve zevk profili (masaüstü History ve Android için ortak girdi).
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub listens: Vec<Listen>,
    pub likes: Vec<TrackInfo>,
    pub disliked_tracks: Vec<TrackInfo>,
    pub disliked_artists: Vec<String>,
    pub boosted_tracks: Vec<TrackInfo>,
}

impl Profile {
    /// Ham `history.jsonl` satırları, beğeniler, beğenmemeler ve öne çıkarılanlardan profil kurar.
    pub fn from_lines(
        lines: &[String],
        likes: Vec<TrackInfo>,
        dislikes: Dislikes,
        boosted_tracks: Vec<TrackInfo>,
    ) -> Self {
        let listens = lines.iter().filter_map(|l| Listen::parse(l)).collect();
        Self {
            listens,
            likes,
            disliked_tracks: dislikes.tracks,
            disliked_artists: dislikes.artists,
            boosted_tracks,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.listens.is_empty() && self.likes.is_empty() && self.boosted_tracks.is_empty()
    }

    pub fn disliked_track_keys(&self) -> HashSet<String> {
        self.disliked_tracks.iter().map(TrackInfo::key).collect()
    }

    pub fn disliked_artist_ids(&self) -> HashSet<String> {
        self.disliked_artists.iter().map(|a| norm_artist(a)).filter(|s| !s.is_empty()).collect()
    }

    pub fn is_disliked(&self, t: &TrackInfo) -> bool {
        let key = t.key();
        if self.disliked_tracks.iter().any(|x| x.key() == key) {
            return true;
        }
        let aid = t.artist_id();
        !aid.is_empty() && self.disliked_artists.iter().any(|a| norm_artist(a) == aid)
    }

    fn decay(ts: u64, at: u64) -> f32 {
        let days = at.saturating_sub(ts) as f64 / 86400.0;
        0.5f64.powf(days / HALF_LIFE_DAYS) as f32
    }

    /// Şarkı puanları (zamanla azalan dinleme sinyalleri + beğeni − beğenmeme + öne çıkarma).
    pub fn track_scores_at(&self, at: u64) -> HashMap<String, (f32, TrackInfo)> {
        let mut m: HashMap<String, (f32, TrackInfo)> = HashMap::new();
        for l in &self.listens {
            let e = m.entry(l.track.key()).or_insert((0.0, l.track.clone()));
            e.0 += l.signal() * Self::decay(l.ts, at);
        }
        for t in &self.likes {
            m.entry(t.key()).or_insert((0.0, t.clone())).0 += 3.0;
        }
        for t in &self.disliked_tracks {
            m.entry(t.key()).or_insert((0.0, t.clone())).0 -= 2.5;
        }
        for t in &self.boosted_tracks {
            m.entry(t.key()).or_insert((0.0, t.clone())).0 += BOOST;
        }
        m
    }

    pub fn track_scores(&self) -> HashMap<String, (f32, TrackInfo)> {
        self.track_scores_at(now_unix())
    }

    /// Sanatçı yakınlığı: şarkı puanlarının toplamı.
    pub fn artist_scores_at(&self, at: u64) -> HashMap<String, f32> {
        let mut m: HashMap<String, f32> = HashMap::new();
        for (score, t) in self.track_scores_at(at).values() {
            *m.entry(t.artist_id()).or_insert(0.0) += *score;
        }
        m
    }

    /// Son dinlenenler (tekrarsız, yeniden eskiye, engellenenler ve atlananlar hariç).
    pub fn recent(&self, n: usize) -> Vec<TrackInfo> {
        let mut seen = HashSet::new();
        self.listens
            .iter()
            .rev()
            .filter(|l| !l.skipped() && !self.is_disliked(&l.track))
            .filter(|l| seen.insert(l.track.key()))
            .take(n)
            .map(|l| l.track.clone())
            .collect()
    }

    /// Son `days` gün içinde atlanan şarkılar.
    pub fn recently_skipped_at(&self, days: u64, at: u64) -> HashSet<String> {
        let since = at.saturating_sub(days * 86400);
        self.listens.iter().filter(|l| l.ts >= since && l.skipped()).map(|l| l.track.key()).collect()
    }

    /// Son `hours` saatte çalınanlar.
    pub fn played_since_at(&self, hours: u64, at: u64) -> HashSet<String> {
        let since = at.saturating_sub(hours * 3600);
        self.listens.iter().filter(|l| l.ts >= since).map(|l| l.track.key()).collect()
    }
}

/// Radyosu alınacak tohum şarkılar ve ağırlıkları (yalnız YouTube Music: radyo oradan).
pub fn seeds(p: &Profile) -> Vec<(TrackInfo, f32)> {
    seeds_with_tastes(p, &[])
}

/// Geçmiş ve kullanıcının Zevkler ekranında seçtiği örnek şarkıları harmanlar.
/// Not: Yalnızca Ana Sayfa önerileri içindir; kullanıcının başlattığı Radyo özelliğini etkilemez.
pub fn seeds_with_tastes(p: &Profile, taste_tracks: &[TrackInfo]) -> Vec<(TrackInfo, f32)> {
    let at = now_unix();
    let mut scored: Vec<(f32, TrackInfo)> = p.track_scores_at(at).into_values().filter(|(s, t)| *s > 0.0 && t.source == Source::Ytm).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    // En son dinlenen şarkı da güncel ruh halini yansıtır.
    if let Some(last) = p.recent(1).into_iter().next().filter(|t| t.source == Source::Ytm) {
        if !scored.iter().take(MAX_SEEDS).any(|(_, t)| t.key() == last.key()) {
            scored.insert(0, (scored.first().map(|s| s.0).unwrap_or(1.0), last));
        }
    }
    let mut artists = HashSet::new();
    let max = scored.first().map(|s| s.0).unwrap_or(1.0).max(0.01);
    let hist_seeds: Vec<(TrackInfo, f32)> = scored
        .into_iter()
        .filter(|(_, t)| artists.insert(t.artist_id()))
        .take(MAX_SEEDS)
        .map(|(s, t)| (t, (s / max).clamp(0.2, 1.0)))
        .collect();

    if taste_tracks.is_empty() {
        return hist_seeds;
    }

    // Dinleme geçmişi azken Zevkler ağırlıklı, geçmiş büyüdükçe geçmiş ağırlıklı (~%70 geçmiş + %30 zevkler).
    let listen_count = p.listens.len() + p.likes.len() * 2;
    let max_from_hist = if listen_count < 6 { 2 } else if listen_count < 20 { 4 } else { 6 };
    let taste_weight = if listen_count < 6 { 0.9 } else if listen_count < 20 { 0.65 } else { 0.45 };

    let mut out = Vec::new();
    let mut used_artists = HashSet::new();
    for (t, w) in hist_seeds.into_iter().take(max_from_hist) {
        if used_artists.insert(t.artist_id()) {
            out.push((t, w));
        }
    }
    for t in taste_tracks.iter().filter(|t| t.source == Source::Ytm) {
        if out.len() >= MAX_SEEDS {
            break;
        }
        if used_artists.insert(t.artist_id()) {
            out.push((t.clone(), taste_weight));
        }
    }
    out
}

/// Öneriye uygun olmayan kayıtlar: çeviri/söz videoları, hızlandırılmış/yavaşlatılmış
/// yeniden yüklemeler, karaoke, çok kısa ya da çok uzun (mix/derleme) parçalar.
pub fn is_junk(t: &TrackInfo) -> bool {
    let title: String = t
        .title
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ç' => 'c',
            'ş' => 's',
            'ğ' => 'g',
            'ı' | 'İ' => 'i',
            'ö' => 'o',
            'ü' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    const BAD: &[&str] = &[
        "ceviri", "translation", "lyrics", "lyric video", "sozleri", "altyazi", "slowed", "sped up", "speed up",
        "nightcore", "8d audio", "reverb", "karaoke", "bass boosted", "1 hour", "1 saat", "full album", "mashup",
    ];
    if BAD.iter().any(|b| title.contains(b)) {
        return true;
    }
    t.duration > 0.0 && (t.duration < 75.0 || t.duration > 600.0)
}

/// Tanıdık ve yeni şarkıları sırayla harmanla (3 tanıdık : 2 yeni); biri biterse öteki sürer.
pub fn blend(familiar: Vec<TrackInfo>, fresh: Vec<TrackInfo>, n: usize) -> Vec<TrackInfo> {
    let (mut a, mut b) = (familiar.into_iter(), fresh.into_iter());
    let mut out = Vec::with_capacity(n);
    let mut k = 0usize;
    while out.len() < n {
        let pick = if k % 5 < 3 { a.next().or_else(|| b.next()) } else { b.next().or_else(|| a.next()) };
        match pick {
            Some(t) => out.push(t),
            None => break,
        }
        k += 1;
    }
    out
}

pub fn diversify(list: Vec<(f32, TrackInfo)>, per_artist: usize, n: usize) -> Vec<TrackInfo> {
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (_, t) in list {
        let c = count.entry(t.artist_id()).or_insert(0);
        if *c >= per_artist {
            continue;
        }
        *c += 1;
        out.push(t);
        if out.len() >= n {
            break;
        }
    }
    out
}

/// Kişisel raflar. `radios`: tohum anahtarı -> o şarkının radyosu.
pub fn build(p: &Profile, seeds: &[(TrackInfo, f32)], radios: &HashMap<String, Vec<TrackInfo>>) -> Vec<Section> {
    build_with_blocked(p, seeds, radios, &HashSet::new())
}

/// Kişisel raflar + isteğe bağlı "Önerme" sanatçı filtresi (yalnızca Ana Sayfa).
pub fn build_with_blocked(
    p: &Profile,
    seeds: &[(TrackInfo, f32)],
    radios: &HashMap<String, Vec<TrackInfo>>,
    blocked_artists: &HashSet<String>,
) -> Vec<Section> {
    let at = now_unix();
    let mut out = Vec::new();
    let artist_score = p.artist_scores_at(at);
    let skipped = p.recently_skipped_at(14, at);
    let disliked_tracks = p.disliked_track_keys();
    let disliked_artists = p.disliked_artist_ids();
    let fresh = p.played_since_at(36, at);
    let seed_keys: HashSet<String> = seeds.iter().map(|s| s.0.key()).collect();
    let known_artists: HashSet<&String> = artist_score.iter().filter(|(_, s)| **s > 0.0).map(|(a, _)| a).collect();

    // Aday havuzu
    let mut pool: HashMap<String, (f32, usize, TrackInfo)> = HashMap::new();
    for (seed, w) in seeds {
        let Some(list) = radios.get(&seed.key()) else { continue };
        let len = list.len().max(1) as f32;
        for (rank, t) in list.iter().enumerate() {
            let key = t.key();
            let aid = t.artist_id();
            if seed_keys.contains(&key) || skipped.contains(&key) || disliked_tracks.contains(&key) || disliked_artists.contains(&aid) {
                continue;
            }
            // Çok atlanan sanatçılar karışıma girmesin; çeviri/hızlandırılmış kopyalar da.
            if artist_score.get(&aid).is_some_and(|s| *s < -1.5) || is_junk(t) {
                continue;
            }
            if !blocked_artists.is_empty() && blocked_artists.contains(&aid) && !known_artists.contains(&aid) {
                continue;
            }
            let e = pool.entry(key).or_insert((0.0, 0, t.clone()));
            e.0 += w * (1.0 - rank as f32 / len);
            e.1 += 1;
        }
    }
    let mut ranked: Vec<(f32, TrackInfo)> = pool
        .values()
        .map(|(s, hits, t)| {
            let a = artist_score.get(&t.artist_id()).copied().unwrap_or(0.0);
            let mut score = *s + 0.15 * (*hits as f32 - 1.0);
            if a > 0.0 {
                score += 0.25 * (a / 5.0).min(1.0);
            } else if a < -0.5 {
                score -= 0.5;
            }
            if fresh.contains(&t.key()) {
                score *= 0.4;
            }
            (score, t.clone())
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    // Kaç farklı tohumun radyosunda çıktı: ortak öneri, tek radyonun rastgele uzantısından güvenilir.
    let hits: HashMap<String, usize> = pool.iter().map(|(k, (_, h, _))| (k.clone(), *h)).collect();
    let multi_seed = seeds.len() >= 3;

    // Senin için karışım: tanıdık sanatçılardan (sevdiğin) ve ortak önerilerden (yeni) dengeli
    let familiar: Vec<(f32, TrackInfo)> = ranked.iter().filter(|(_, t)| known_artists.contains(&t.artist_id())).cloned().collect();
    let fresh_picks: Vec<(f32, TrackInfo)> = ranked
        .iter()
        .filter(|(_, t)| !known_artists.contains(&t.artist_id()))
        .filter(|(_, t)| !multi_seed || hits.get(&t.key()).copied().unwrap_or(0) >= 2)
        .cloned()
        .collect();
    let mut mix = blend(diversify(familiar, 2, 12), diversify(fresh_picks, 1, 12), 20);
    if mix.len() < 12 {
        mix = diversify(ranked.clone(), 2, 20); // az veri: eski davranış
    }
    let mix_keys: HashSet<String> = mix.iter().map(TrackInfo::key).collect();
    if !mix.is_empty() {
        // Geçmiş henüz yoksa tohumlar YouTube Music'in sana özel önerilerinden gelir.
        let title = if p.is_empty() { "Bugün için karışım" } else { "Senin için karışım" };
        out.push(Section { style: 0, cards: Vec::new(), title: title.into(), items: mix, ..Default::default() });
    }

    // Kaldığın yerden
    let recent = p.recent(14);
    if !recent.is_empty() {
        out.push(Section { style: 0, cards: Vec::new(), title: "Kaldığın yerden".into(), items: recent, ..Default::default() });
    }

    // "<Sanatçı> ve benzerleri": en sevilen iki sanatçının radyosu
    for (seed, _) in seeds.iter().take(2) {
        let Some(list) = radios.get(&seed.key()) else { continue };
        let items = diversify(
            list.iter()
                .map(|t| (0.0, t.clone()))
                .filter(|(_, t)| !skipped.contains(&t.key()) && !disliked_tracks.contains(&t.key()) && !disliked_artists.contains(&t.artist_id()) && !is_junk(t))
                .collect(),
            2,
            14,
        );
        if items.len() >= 4 && !p.is_empty() {
            let name = seed.artist.split(',').next().unwrap_or("").trim().to_string();
            out.push(Section { style: 0, cards: Vec::new(), title: format!("{name} ve benzerleri"), items, ..Default::default() });
        }
    }

    // Yeni keşifler: hiç dinlemediğin sanatçılar, karışımda olmayanlar. Önce en az iki
    // tohumun ortak önerdikleri; yetmezse tek tohumlu en yüksek puanlılarla tamamla.
    let unknown: Vec<(f32, TrackInfo)> = ranked
        .iter()
        .filter(|(_, t)| !known_artists.contains(&t.artist_id()) && !mix_keys.contains(&t.key()))
        .cloned()
        .collect();
    let (strong, weak): (Vec<_>, Vec<_>) = unknown.into_iter().partition(|(_, t)| !multi_seed || hits.get(&t.key()).copied().unwrap_or(0) >= 2);
    let mut discover = diversify(strong, 1, 16);
    if discover.len() < 10 {
        let have: HashSet<String> = discover.iter().map(|t| t.artist_id()).collect();
        let extra = diversify(weak.into_iter().filter(|(_, t)| !have.contains(&t.artist_id())).collect(), 1, 16 - discover.len());
        discover.extend(extra);
    }
    if discover.len() >= 4 {
        out.push(Section { style: 0, cards: Vec::new(), title: "Yeni keşifler".into(), items: discover, ..Default::default() });
    }

    // En çok dinlediklerin
    let mut top: Vec<(f32, TrackInfo)> = p.track_scores_at(at).into_values().filter(|(s, _)| *s > 0.5).collect();
    top.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top: Vec<TrackInfo> = top.into_iter().take(14).map(|(_, t)| t).collect();
    if top.len() >= 3 {
        out.push(Section { style: 0, cards: Vec::new(), title: "En çok dinlediklerin".into(), items: top, ..Default::default() });
    }

    if !p.likes.is_empty() {
        out.push(Section { style: 0, cards: Vec::new(), title: "Beğendiklerin".into(), items: p.likes.iter().take(20).cloned().collect(), ..Default::default() });
    }
    out
}

/// Hızlı erişim kutucukları: son dinlenenler + en sevilenler + karışımdan, 16 tane.
pub fn quick_picks(p: &Profile, personal: &[Section], fallback: &[Section]) -> Vec<TrackInfo> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |t: &TrackInfo, out: &mut Vec<TrackInfo>| {
        if out.len() < 16 && !p.is_disliked(t) && seen.insert(t.key()) {
            out.push(t.clone());
        }
    };
    for t in p.recent(6) {
        push(&t, &mut out);
    }
    for s in personal.iter().chain(fallback.iter()) {
        for t in s.items.iter().take(4) {
            push(t, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(id: &str, artist: &str) -> TrackInfo {
        TrackInfo { source: Source::Ytm, id: id.into(), title: id.into(), artist: artist.into(), album: String::new(), duration: 200.0, thumb: String::new(), url: None }
    }

    fn listen(t: TrackInfo, played: f32) -> Listen {
        Listen { ts: now_unix(), track: t, played, extra: Default::default() }
    }

    #[test]
    fn seeds_are_diverse_and_skips_ignored() {
        let mut p = Profile::default();
        for _ in 0..3 {
            p.listens.push(listen(tr("a1", "A"), 200.0));
            p.listens.push(listen(tr("a2", "A"), 200.0));
        }
        p.listens.push(listen(tr("b1", "B"), 190.0));
        p.listens.push(listen(tr("c1", "C"), 5.0)); // atlandı
        let s = seeds(&p);
        let artists: Vec<String> = s.iter().map(|(t, _)| t.artist.clone()).collect();
        assert!(artists.contains(&"A".to_string()) && artists.contains(&"B".to_string()));
        assert!(!artists.contains(&"C".to_string()));
        assert_eq!(artists.iter().filter(|a| *a == "A").count(), 1);
    }

    #[test]
    fn mix_excludes_skipped_disliked_and_limits_artists() {
        let mut p = Profile::default();
        p.listens.push(listen(tr("seed", "S"), 200.0));
        p.listens.push(listen(tr("bad", "X"), 4.0));
        p.disliked_tracks.push(tr("dis1", "D"));
        p.disliked_artists.push("BlockedArt".into());
        let radio = vec![
            tr("seed", "S"),
            tr("bad", "X"),
            tr("dis1", "D"),
            tr("dis2", "BlockedArt"),
            tr("r1", "R"),
            tr("r2", "R"),
            tr("r3", "R"),
            tr("q1", "Q"),
        ];
        let mut radios = HashMap::new();
        radios.insert(tr("seed", "S").key(), radio);
        let secs = build(&p, &[(tr("seed", "S"), 1.0)], &radios);
        let mix = &secs.iter().find(|s| s.title == "Senin için karışım").unwrap().items;
        assert!(!mix.iter().any(|t| matches!(t.id.as_str(), "bad" | "seed" | "dis1" | "dis2")));
        assert!(mix.iter().filter(|t| t.artist == "R").count() <= 2);
        assert_eq!(mix.first().map(|t| t.id.as_str()), Some("r1"));
    }

    #[test]
    fn junk_uploads_are_filtered() {
        let mut t = tr("x", "Someone");
        t.title = "Tame Impala - Loser (Türkçe Çeviri)".into();
        assert!(is_junk(&t));
        t.title = "Let It Happen".into();
        assert!(!is_junk(&t));
        t.title = "Song (Slowed + Reverb)".into();
        assert!(is_junk(&t));
        t.title = "Long Mix".into();
        t.duration = 3600.0;
        assert!(is_junk(&t));
    }

    #[test]
    fn discover_excludes_known_artists_and_mix() {
        let mut p = Profile::default();
        p.listens.push(listen(tr("s1", "Known"), 200.0));
        let mut radio = vec![tr("k1", "Known"), tr("k2", "Known")];
        for i in 0..25 {
            radio.push(tr(&format!("n{i}"), &format!("New{i}")));
        }
        let mut radios = HashMap::new();
        radios.insert(tr("s1", "Known").key(), radio);
        let secs = build(&p, &[(tr("s1", "Known"), 1.0)], &radios);
        let mix = &secs.iter().find(|s| s.title == "Senin için karışım").unwrap().items;
        let disc = &secs.iter().find(|s| s.title == "Yeni keşifler").unwrap().items;
        let mix_ids: HashSet<&str> = mix.iter().map(|t| t.id.as_str()).collect();
        assert!(disc.len() >= 4);
        assert!(disc.iter().all(|t| t.artist != "Known" && !mix_ids.contains(t.id.as_str())));
    }
}
