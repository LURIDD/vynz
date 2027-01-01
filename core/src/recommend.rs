// Öneri algoritması: dinleme geçmişinden kişisel ana sayfa rafları (masaüstü + Android ortak).
//
// 1. Tohumlar (en çok 8, her sanatçıdan bir): güncel favoriler, özlenen beğeniler, son
//    dinlenenler ve yeni tanışılan bir sanatçı. Her grup güne göre döner; "Bunu daha çok
//    öner" denenler güncel gruba önce girer.
// 2. Her tohum için YouTube Music radyosu (benzer şarkılar).
// 3. Aday puanı = Σ tohum ağırlığı × radyodaki yakınlık
//                 + sevilen sanatçı bonusu − sevilmeyen sanatçı cezası
//                 − yakın zamanda çalındıysa ceza; atlananlar ve beğenilmeyenler elenir.
// 4. Karışım üç katmandan kurulur (sevilen, yakın, yeni sanatçı); her sanatçıdan en çok 2 şarkı.
// 5. Aynı kaydın farklı yüklemeleri tek şarkı sayılır (song.rs).

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::listens::Listen;
use crate::model::{norm_artist, Section, Source, TrackInfo};
use crate::song::{possible_artists, song_id, ArtistBook};
use crate::sync::Dislikes;

/// Sinyallerin yarı ömrü (gün): eski dinlemeler daha az sayılır.
pub const HALF_LIFE_DAYS: f64 = 21.0;

/// "Daha çok öner" ağırlığı (beğeni +3, İlgilenmiyorum −2.5).
pub const BOOST: f32 = 4.0;

/// En fazla tohum sayısı.
pub const MAX_SEEDS: usize = 8;

/// "Senin için karışım" uzunluğu.
pub const MIX_LEN: usize = 20;

/// Karışımın her 20 şarkısında: sevilen sanatçının bilinen şarkısı 8, yakın 5, yeni sanatçı 7.
const MIX_PATTERN: [Tier; 20] = {
    use Tier::{Core as C, Edge as E, New as N};
    [C, N, C, E, N, C, C, N, E, C, N, E, C, N, C, E, N, C, E, N]
};

/// Sevilen ama son günlerde açılmamış şarkıların rafı.
pub const LISTEN_AGAIN: &str = "Yeniden dinle";

/// Bu puanın altındaki sanatçı sevilen değil, yalnız tanışılmış sayılır.
const CORE_ARTIST: f32 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tier {
    /// Sevilen sanatçının daha önce dinlenmiş ya da beğenilmiş şarkısı.
    Core,
    /// Sevilen sanatçının dinlenmemiş şarkısı ya da az tanınan sanatçı.
    Edge,
    /// Hiç dinlenmemiş sanatçı.
    New,
}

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
            .filter(|l| seen.insert(song_id(&l.track)))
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

/// Gün içinde sabit, günden güne değişen sözde rastgele sayı. FNV-1a: sürümden sürüme aynı
/// sonucu verir (std hasher garanti etmez).
pub(crate) fn day_hash(key: &str, day: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ day.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for b in key.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Güne göre değişen kararlı sıra: aynı gün aynı sonuç, ertesi gün başka.
fn day_order(t: &TrackInfo, day: u64) -> u64 {
    let h = day_hash(&t.key(), day);
    h ^ (h >> 29)
}

/// Ağırlıklı günlük sıra: ağırlığı büyük olan daha sık öne gelir, ama her gün aynısı değil.
pub(crate) fn weighted_day_order(list: Vec<(f32, TrackInfo)>, day: u64) -> Vec<TrackInfo> {
    let mut v: Vec<(f64, TrackInfo)> = list
        .into_iter()
        .map(|(w, t)| {
            // Karıştırma (splitmix64 sonu): benzer anahtarlar ve ardışık günler birbirine yapışmasın.
            let mut h = day_hash(&t.key(), day);
            h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            h ^= h >> 31;
            let u = ((h >> 11) as f64 + 1.0) / (1u64 << 53) as f64;
            (-u.ln() / (w as f64).max(0.01), t)
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.into_iter().map(|x| x.1).collect()
}

/// "Yeniden dinle" rafının uzunluğu.
const AGAIN_LEN: usize = 12;

/// "Yeniden dinle": sevilen ama son iki günde çalınmamış şarkılar. Yarısı son iki haftadan,
/// yarısı daha eskiden; her gün başka seçim, her sanatçıdan bir şarkı.
pub fn listen_again_at(p: &Profile, at: u64) -> Vec<TrackInfo> {
    const DAY: u64 = 86400;
    struct Stat {
        track: TrackInfo,
        last: u64,
        done: u32,
        /// En son dinlemesi atlama mıydı?
        dropped: bool,
    }
    let liked: HashSet<String> = p.likes.iter().map(song_id).collect();
    let mut songs: HashMap<String, Stat> = HashMap::new();
    for l in &p.listens {
        let e = songs.entry(song_id(&l.track)).or_insert(Stat { track: l.track.clone(), last: 0, done: 0, dropped: false });
        if l.ts >= e.last {
            e.last = l.ts;
            e.dropped = l.skipped();
        }
        if l.fraction() >= 0.5 {
            e.done += 1;
        }
    }
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for (id, s) in songs {
        let fond = liked.contains(&id);
        if s.last + 2 * DAY > at || s.dropped || p.is_disliked(&s.track) || s.done < if fond { 1 } else { 2 } {
            continue;
        }
        let w = (s.done as f32).ln_1p() + if fond { 0.5 } else { 0.0 };
        if s.last + 14 * DAY > at { near.push((w, s.track)) } else { far.push((w, s.track)) }
    }
    let book = ArtistBook::new(p.listens.iter().map(|l| &l.track).chain(&p.likes));
    let mut lists = [weighted_day_order(near, at / DAY).into_iter(), weighted_day_order(far, at / DAY).into_iter()];
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    let mut turn = 0;
    let mut dry = 0;
    while out.len() < AGAIN_LEN && dry < 2 {
        let next = lists[turn % 2].find(|t| !book.artists(t).iter().any(|a| used.contains(a)));
        turn += 1;
        match next {
            Some(t) => {
                used.extend(book.artists(&t));
                out.push(t);
                dry = 0;
            }
            None => dry += 1,
        }
    }
    out
}

fn rotate(mut list: Vec<TrackInfo>, day: u64) -> Vec<TrackInfo> {
    list.sort_by_key(|t| day_order(t, day));
    list
}

/// Radyosu alınacak tohum şarkılar ve ağırlıkları (yalnız YouTube Music: radyo oradan).
pub fn seeds(p: &Profile) -> Vec<(TrackInfo, f32)> {
    seeds_with_tastes(p, &[])
}

/// Geçmiş ve kullanıcının Zevkler ekranında seçtiği örnek şarkıları harmanlar.
/// Not: Yalnızca Ana Sayfa önerileri içindir; kullanıcının başlattığı Radyo özelliğini etkilemez.
pub fn seeds_with_tastes(p: &Profile, taste_tracks: &[TrackInfo]) -> Vec<(TrackInfo, f32)> {
    seeds_at(p, taste_tracks, now_unix())
}

/// Dinleme geçmişinden sırayla doldurulan tohum grupları: (en çok kaç tohum, ağırlık, adaylar).
fn seed_groups(p: &Profile, at: u64) -> Vec<(usize, f32, Vec<TrackInfo>)> {
    const DAY: u64 = 86400;
    let day = at / DAY;
    let ok = |t: &TrackInfo| t.source == Source::Ytm && !p.is_disliked(t);

    struct Stat {
        track: TrackInfo,
        score: f32,
        last: u64,
    }
    let mut songs: HashMap<String, Stat> = HashMap::new();
    let mut artist_first: HashMap<String, u64> = HashMap::new();
    for l in &p.listens {
        let first = artist_first.entry(l.track.artist_id()).or_insert(l.ts);
        *first = (*first).min(l.ts);
        let e = songs.entry(song_id(&l.track)).or_insert(Stat { track: l.track.clone(), score: 0.0, last: 0 });
        e.score += l.signal() * Profile::decay(l.ts, at);
        e.last = e.last.max(l.ts);
    }

    // Güncel favoriler: yalnız dinlemeden gelen puan. Beğeni burada sayılmaz, yoksa eski
    // beğeniler her gün aynı yerleri kaplar.
    let mut current: Vec<(f32, TrackInfo)> = songs.values().filter(|s| s.score > 0.0 && ok(&s.track)).map(|s| (s.score, s.track.clone())).collect();
    current.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.key().cmp(&b.1.key())));
    let boosted = rotate(p.boosted_tracks.iter().filter(|t| ok(t)).cloned().collect(), day);
    // Boş kalan yerler puan sırasıyla dolar. Yarım dinlenmiş şarkı favori sayılmaz.
    let rest: Vec<TrackInfo> = current.iter().map(|x| x.1.clone()).collect();
    let top = rotate(current.into_iter().filter(|x| x.0 > 0.5).take(12).map(|x| x.1).collect(), day);

    // Özlenenler: 14 gündür çalınmayan ya da burada hiç çalınmamış beğeniler.
    let missed = rotate(
        p.likes
            .iter()
            .filter(|t| ok(t))
            .filter(|t| songs.get(&song_id(t)).is_none_or(|s| s.last + 14 * DAY < at && s.score >= 0.0))
            .cloned()
            .collect(),
        day,
    );

    let recent: Vec<TrackInfo> = p.recent(6).into_iter().filter(|t| ok(t)).collect();

    // Yeni tanışılan: ilk kez son 14 günde dinlenen sanatçıların sevilen şarkıları.
    let met = rotate(
        songs
            .values()
            .filter(|s| s.score > 0.5 && ok(&s.track) && artist_first.get(&s.track.artist_id()).is_some_and(|f| f + 14 * DAY >= at))
            .map(|s| s.track.clone())
            .collect(),
        day,
    );

    vec![(2, 1.0, boosted), (3, 1.0, top), (2, 0.9, recent), (2, 0.7, missed), (1, 0.7, met), (MAX_SEEDS, 0.6, rest)]
}

pub fn seeds_at(p: &Profile, taste_tracks: &[TrackInfo], at: u64) -> Vec<(TrackInfo, f32)> {
    // Örnek şarkılar geçmiş azken ağırlıklı; geçmiş büyüdükçe söner, sonunda günde bir tanesi kalır.
    let listen_count = p.listens.iter().filter(|l| !l.skipped()).count() + p.likes.len() * 2;
    let (taste_slots, taste_weight) = match listen_count {
        0..6 => (6, 0.9),
        6..20 => (4, 0.65),
        20..50 => (2, 0.45),
        _ => (1, 0.45),
    };
    let tastes: Vec<TrackInfo> = taste_tracks.iter().filter(|t| t.source == Source::Ytm && !p.is_disliked(t)).cloned().collect();
    // Yeni kullanıcıda seçim sırası korunur; sonra her gün başka örnek.
    let tastes = if listen_count < 6 { tastes } else { rotate(tastes, at / 86400) };

    let mut out: Vec<(TrackInfo, f32)> = Vec::new();
    let mut artists = HashSet::new();
    let mut take = |out: &mut Vec<(TrackInfo, f32)>, list: Vec<TrackInfo>, want: usize, weight: f32, limit: usize| {
        let mut got = 0;
        for t in list {
            if got >= want || out.len() >= limit {
                break;
            }
            if artists.insert(t.artist_id()) {
                out.push((t, weight));
                got += 1;
            }
        }
    };
    let reserved = if tastes.is_empty() { 0 } else { taste_slots.min(tastes.len()) };
    for (want, weight, list) in seed_groups(p, at) {
        take(&mut out, list, want, weight, MAX_SEEDS - reserved);
    }
    take(&mut out, tastes, MAX_SEEDS, taste_weight, MAX_SEEDS);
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

/// Üç katmanı MIX_PATTERN sırasıyla harmanla. Katman biterse yeri en yakın katmandan dolar:
/// karışım kısa kalmaz. Yeni sanatçıdan en çok 1, diğerlerinden en çok 2 şarkı.
fn blend_tiers(ranked: &[(Tier, TrackInfo)], n: usize, book: &ArtistBook) -> Vec<TrackInfo> {
    let names: Vec<Vec<String>> = ranked.iter().map(|(_, t)| book.artists(t)).collect();
    let mut used: HashSet<usize> = HashSet::new();
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<TrackInfo> = Vec::with_capacity(n);
    let mut last: Vec<String> = Vec::new();
    for k in 0..n {
        let order = match MIX_PATTERN[k % MIX_PATTERN.len()] {
            Tier::Core => [Tier::Core, Tier::Edge, Tier::New],
            Tier::Edge => [Tier::Edge, Tier::Core, Tier::New],
            Tier::New => [Tier::New, Tier::Edge, Tier::Core],
        };
        let find = |avoid_last: bool| {
            order.iter().find_map(|tier| {
                ranked.iter().enumerate().position(|(i, (t, _))| {
                    let cap = if *tier == Tier::New { 1 } else { 2 };
                    t == tier
                        && !used.contains(&i)
                        && names[i].iter().all(|a| count.get(a).copied().unwrap_or(0) < cap && !(avoid_last && last.contains(a)))
                })
            })
        };
        let Some(i) = find(true).or_else(|| find(false)) else { break };
        used.insert(i);
        for a in &names[i] {
            *count.entry(a.clone()).or_insert(0) += 1;
        }
        last = names[i].clone();
        out.push(ranked[i].1.clone());
    }
    out
}

fn diversify(list: Vec<(f32, TrackInfo)>, per_artist: usize, n: usize, book: &ArtistBook) -> Vec<TrackInfo> {
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (_, t) in list {
        let names = book.artists(&t);
        if names.iter().any(|a| count.get(a).copied().unwrap_or(0) >= per_artist) {
            continue;
        }
        for a in names {
            *count.entry(a).or_insert(0) += 1;
        }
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
    // Şarkı kimlikleri: atlanan ya da az önce çalınan şarkının başka yüklemesi de aynı sayılır.
    let since = |secs: u64| at.saturating_sub(secs);
    let skipped: HashSet<String> = p.listens.iter().filter(|l| l.ts >= since(14 * 86400) && l.skipped()).map(|l| song_id(&l.track)).collect();
    let fresh: HashSet<String> = p.listens.iter().filter(|l| l.ts >= since(36 * 3600)).map(|l| song_id(&l.track)).collect();
    let disliked_tracks: HashSet<String> = p.disliked_tracks.iter().map(song_id).collect();
    let disliked_artists = p.disliked_artist_ids();
    let seed_keys: HashSet<String> = seeds.iter().map(|s| song_id(&s.0)).collect();
    let heard: HashSet<String> = p.listens.iter().filter(|l| !l.skipped()).map(|l| song_id(&l.track)).chain(p.likes.iter().map(song_id)).collect();
    // Konuk olarak dinlenen sanatçı da tanınır; yeni keşif sayılmaz.
    let book = ArtistBook::new(p.listens.iter().map(|l| &l.track).chain(&p.likes).chain(&p.boosted_tracks).chain(radios.values().flatten()));
    let met_artists: HashSet<String> = p.listens.iter().map(|l| &l.track).chain(&p.likes).chain(&p.boosted_tracks).flat_map(possible_artists).collect();
    let known_artists: HashSet<&String> = artist_score.iter().filter(|(_, s)| **s > 0.0).map(|(a, _)| a).collect();

    // Aday havuzu
    let mut pool: HashMap<String, (f32, usize, TrackInfo)> = HashMap::new();
    for (seed, w) in seeds {
        let Some(list) = radios.get(&seed.key()) else { continue };
        let len = list.len().max(1) as f32;
        let mut in_this = HashSet::new(); // aynı radyodaki ikinci yükleme ortak öneri sayılmasın
        for (rank, t) in list.iter().enumerate() {
            let key = song_id(t);
            if !in_this.insert(key.clone()) {
                continue;
            }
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
            if fresh.contains(&song_id(t)) {
                score *= 0.4;
            }
            (score, t.clone())
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.key().cmp(&b.1.key())));

    // Kaç farklı tohumun radyosunda çıktı: ortak öneri, tek radyonun rastgele uzantısından güvenilir.
    let hits: HashMap<String, usize> = pool.iter().map(|(k, (_, h, _))| (k.clone(), *h)).collect();
    let multi_seed = seeds.len() >= 3;

    // Senin için karışım: sevilen, yakın ve yeni sanatçılardan sabit oranda. Ortak çıkma
    // (hits) yalnız puanı artırır, şart değildir: farklı türden tohumların radyoları kesişmez.
    let tiered: Vec<(Tier, TrackInfo)> = ranked
        .iter()
        .map(|(_, t)| {
            let tier = if !possible_artists(t).iter().any(|a| met_artists.contains(a)) {
                Tier::New
            } else if heard.contains(&song_id(t)) && artist_score.get(&t.artist_id()).is_some_and(|s| *s >= CORE_ARTIST) {
                Tier::Core
            } else {
                Tier::Edge
            };
            (tier, t.clone())
        })
        .collect();
    let mix = blend_tiers(&tiered, MIX_LEN, &book);
    let mix_keys: HashSet<String> = mix.iter().map(song_id).collect();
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

    // Yeniden dinle: sevdiğin ama son günlerde açmadığın şarkılar.
    let again = listen_again_at(p, at);
    if again.len() >= 4 {
        out.push(Section { style: 0, cards: Vec::new(), title: LISTEN_AGAIN.into(), items: again, ..Default::default() });
    }

    // "<Sanatçı> ve benzerleri": bu ay dinlenen tohumlardan her gün başka ikisi. Hep ilk iki
    // tohum olursa bu raflar Hızlı erişim ile aynı şarkılara dayanır.
    let lately: HashSet<String> = p.listens.iter().filter(|l| l.ts >= since(30 * 86400) && !l.skipped()).map(|l| l.track.artist_id()).collect();
    let mut hosts: Vec<&TrackInfo> = seeds.iter().map(|s| &s.0).filter(|t| radios.contains_key(&t.key())).collect();
    hosts.sort_by_key(|t| (!lately.contains(&t.artist_id()), day_order(t, at / 86400)));
    for seed in hosts.into_iter().take(2) {
        let Some(list) = radios.get(&seed.key()) else { continue };
        // Bu raf keşif içindir: önce dinlenmemişler, bilinenler yalnız boş kalan yere.
        let (known, unheard): (Vec<&TrackInfo>, Vec<&TrackInfo>) = list.iter().partition(|t| heard.contains(&song_id(t)));
        let items = diversify(
            unheard
                .into_iter()
                .chain(known)
                .map(|t| (0.0, t.clone()))
                .filter(|(_, t)| !skipped.contains(&song_id(t)) && !disliked_tracks.contains(&song_id(t)) && !disliked_artists.contains(&t.artist_id()) && !is_junk(t))
                .collect(),
            2,
            14,
            &book,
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
        .filter(|(_, t)| !possible_artists(t).iter().any(|a| met_artists.contains(a)) && !mix_keys.contains(&song_id(t)))
        .cloned()
        .collect();
    let (strong, weak): (Vec<_>, Vec<_>) = unknown.into_iter().partition(|(_, t)| !multi_seed || hits.get(&song_id(t)).copied().unwrap_or(0) >= 2);
    let mut discover = diversify(strong, 1, 16, &book);
    if discover.len() < 10 {
        let have: HashSet<String> = discover.iter().flat_map(|t| book.artists(t)).collect();
        let weak = weak.into_iter().filter(|(_, t)| !book.artists(t).iter().any(|a| have.contains(a))).collect();
        let extra = diversify(weak, 1, 16 - discover.len(), &book);
        discover.extend(extra);
    }
    if discover.len() >= 4 {
        out.push(Section { style: 0, cards: Vec::new(), title: "Yeni keşifler".into(), items: discover, ..Default::default() });
    }

    // En çok dinlediklerin
    let mut top: Vec<(f32, TrackInfo)> = p.track_scores_at(at).into_values().filter(|(s, _)| *s > 0.5).collect();
    top.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = HashSet::new();
    let top: Vec<TrackInfo> = top.into_iter().map(|(_, t)| t).filter(|t| seen.insert(song_id(t))).take(14).collect();
    if top.len() >= 3 {
        out.push(Section { style: 0, cards: Vec::new(), title: "En çok dinlediklerin".into(), items: top, ..Default::default() });
    }

    if !p.likes.is_empty() {
        out.push(Section { style: 0, cards: Vec::new(), title: "Beğendiklerin".into(), items: p.likes.iter().take(20).cloned().collect(), ..Default::default() });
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
    fn listen_again_skips_last_two_days_and_dropped_songs() {
        const DAY: u64 = 86400;
        let at = 1_800_000_000;
        let mut p = Profile::default();
        for i in 0..10u64 {
            for k in 0..2 {
                p.listens.push(listen_at(tr(&format!("s{i}"), &format!("A{i}")), 200.0, at - (i * 3 + k) * DAY - 60));
            }
        }
        p.listens.sort_by_key(|l| l.ts);
        p.listens.push(listen_at(tr("s5", "A5"), 4.0, at - 3 * DAY));
        let ids: Vec<String> = listen_again_at(&p, at).into_iter().map(|t| t.id).collect();
        assert!(!ids.contains(&"s0".to_string()) && !ids.contains(&"s5".to_string()));
        assert_eq!(ids.len(), 8);
        assert_eq!(ids, listen_again_at(&p, at + 60).into_iter().map(|t| t.id).collect::<Vec<_>>());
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

    const DAY: u64 = 86400;

    fn listen_at(t: TrackInfo, played: f32, ts: u64) -> Listen {
        Listen { ts, track: t, played, extra: Default::default() }
    }

    fn mix_of(secs: &[Section]) -> Vec<TrackInfo> {
        secs.iter().find(|s| s.title.ends_with("için karışım")).map(|s| s.items.clone()).unwrap_or_default()
    }

    /// Kesişmeyen radyolar: her tohumunda biraz tanıdık, çok yeni sanatçı.
    fn disjoint_radios(seeds: &[(TrackInfo, f32)], familiar: &[TrackInfo]) -> HashMap<String, Vec<TrackInfo>> {
        seeds
            .iter()
            .enumerate()
            .map(|(k, (s, _))| {
                let mut list: Vec<TrackInfo> = familiar.iter().skip(k).step_by(seeds.len()).cloned().collect();
                list.extend((0..20).map(|i| tr(&format!("n{k}-{i}"), &format!("Yeni {k} {i}"))));
                (s.key(), list)
            })
            .collect()
    }

    /// Çok dinleyen kullanıcı: 40 sanatçı, 60 gün.
    fn heavy() -> (Profile, u64) {
        let at = now_unix();
        let mut p = Profile::default();
        for d in (0..60u64).rev() {
            for i in 0..12u64 {
                let a = (d * 7 + i * 3) % 40;
                p.listens.push(listen_at(tr(&format!("s{a}-{}", i % 3), &format!("Art{a}")), 200.0, at - d * DAY - i * 300 - 60));
            }
        }
        p.likes = (0..200).map(|i| tr(&format!("like{i}"), &format!("Eski{i}"))).collect();
        (p, at)
    }

    #[test]
    fn eclectic_mix_is_full_and_a_third_new() {
        // Radyolar hiç kesişmiyor; eskiden karışım 12 tanıdık şarkıda kalıyordu.
        let (p, at) = heavy();
        let seeds = seeds_at(&p, &[], at);
        assert_eq!(seeds.len(), MAX_SEEDS);
        let familiar: Vec<TrackInfo> = (0..40).flat_map(|a| (0..3).map(move |k| tr(&format!("s{a}-{k}"), &format!("Art{a}")))).collect();
        let mix = mix_of(&build(&p, &seeds, &disjoint_radios(&seeds, &familiar)));
        assert_eq!(mix.len(), MIX_LEN);
        let new = mix.iter().filter(|t| t.artist.starts_with("Yeni")).count();
        assert!((6..=8).contains(&new), "yeni: {new}");
        assert!(mix.windows(2).all(|w| w[0].artist != w[1].artist));
    }

    #[test]
    fn seeds_rotate_daily_but_hold_within_a_day() {
        let (p, at) = heavy();
        let at = at / DAY * DAY + 3600;
        let set = |t: u64| seeds_at(&p, &[], t).into_iter().map(|s| s.0.key()).collect::<HashSet<_>>();
        assert_eq!(set(at), set(at + 7200));
        let mut total = 0.0;
        for d in 0..14 {
            let (a, b) = (set(at + d * DAY), set(at + (d + 1) * DAY));
            total += a.intersection(&b).count() as f32 / a.union(&b).count() as f32;
        }
        assert!(total / 14.0 < 0.55, "ortalama benzerlik {}", total / 14.0);
    }

    #[test]
    fn old_likes_do_not_crowd_out_current_listening() {
        // YouTube Music'ten 1000 eski beğeni, yerelde 10 dinleme
        let at = now_unix();
        let mut p = Profile::default();
        p.likes = (0..1000).map(|i| tr(&format!("l{i}"), &format!("Eski{i}"))).collect();
        for i in 0..10 {
            p.listens.push(listen_at(tr(&format!("c{i}"), &format!("Simdi{i}")), 200.0, at - i * 600 - 60));
        }
        let s = seeds_at(&p, &[], at);
        assert_eq!(s.len(), MAX_SEEDS);
        assert!(s.iter().filter(|(t, _)| t.artist.starts_with("Simdi")).count() >= 5);
        assert!(s.iter().any(|(t, _)| t.artist.starts_with("Eski")));
    }

    #[test]
    fn every_taste_track_gets_its_turn() {
        let (p, at) = heavy();
        let tastes: Vec<TrackInfo> = (0..30).map(|i| tr(&format!("z{i}"), &format!("Zevk{i}"))).collect();
        let mut used = HashSet::new();
        for d in 0..60 {
            let s = seeds_at(&p, &tastes, at + d * DAY);
            assert!(s.len() <= MAX_SEEDS);
            let mine: Vec<_> = s.iter().filter(|(t, _)| t.artist.starts_with("Zevk")).collect();
            assert_eq!(mine.len(), 1);
            used.insert(mine[0].0.key());
        }
        assert!(used.len() >= 20, "kullanılan örnek: {}", used.len());
    }

    #[test]
    fn single_artist_listener_still_gets_a_mix() {
        let mut p = Profile::default();
        for i in 0..30 {
            p.listens.push(listen(tr(&format!("o{i}"), "Tek"), 200.0));
        }
        let s = seeds(&p);
        assert_eq!(s.len(), 1);
        let mut radio: Vec<TrackInfo> = (0..10).map(|i| tr(&format!("o{i}"), "Tek")).collect();
        radio.extend((0..30).map(|i| tr(&format!("n{i}"), &format!("Yeni{i}"))));
        let mix = mix_of(&build(&p, &s, &HashMap::from([(s[0].0.key(), radio)])));
        assert_eq!(mix.len(), MIX_LEN);
        assert!(mix.iter().filter(|t| t.artist == "Tek").count() <= 2);
    }

    #[test]
    fn impatient_listener_does_not_get_an_empty_page() {
        let mut p = Profile::default();
        for i in 0..100 {
            p.listens.push(listen(tr(&format!("i{i}"), &format!("Art{i}")), if i % 5 < 3 { 6.0 } else { 200.0 }));
        }
        let s = seeds(&p);
        let familiar: Vec<TrackInfo> = (0..100).map(|i| tr(&format!("i{i}"), &format!("Art{i}"))).collect();
        let mix = mix_of(&build(&p, &s, &disjoint_radios(&s, &familiar)));
        assert_eq!(mix.len(), MIX_LEN);
        let skipped: HashSet<String> = p.listens.iter().filter(|l| l.skipped()).map(|l| l.track.key()).collect();
        assert!(!mix.iter().any(|t| skipped.contains(&t.key())));
    }

    #[test]
    fn other_uploads_of_a_skipped_song_stay_out() {
        let mut p = Profile::default();
        p.listens.push(listen(tr("seed", "S"), 200.0));
        let mut skipped = tr("v1", "X");
        skipped.title = "Şarkı".into();
        p.listens.push(listen(skipped, 5.0));
        let mut clip = tr("v2", "X");
        clip.title = "X - Şarkı (Official Video)".into();
        let mut remix = tr("v3", "X");
        remix.title = "Şarkı (Remix)".into();
        let radios = HashMap::from([(tr("seed", "S").key(), vec![clip, remix])]);
        let mix = mix_of(&build(&p, &[(tr("seed", "S"), 1.0)], &radios));
        assert_eq!(mix.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["v3"]);
    }
}
