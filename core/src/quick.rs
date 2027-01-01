// Ana sayfa "Hızlı erişim" ızgarası (masaüstü + Android ortak).
//
// Amaç: tek dokunuşla "şimdi açsam sarar" dedirten şarkılar; geçmişin kopyası değil (Kaldığın yer
// kartı ve Geçmiş sayfası o işi görür), saf keşif de değil (kişisel karışımlar ve raflar var).
//
// İlk sayfa (6): 3 güncel favori (son 30 günün en sevilen 12 şarkısından her gün başka üçü), 2 özlenen favori (beğenilmiş ya da en az 3 kez
// sonuna kadar dinlenmiş, 14+ gündür çalınmamış), 1 güvenilir öneri (kişisel karışımın başı).
// Kalan kutular: önce yine tanıdık şarkılar, son çeyrek "yeni" işaretli keşif.
// Aynı sanatçıdan ilk sayfada 1, toplamda 2 şarkı.
//
// Kas hafızası için ızgara bir anlık görüntü olarak saklanır ve QUICK_REFRESH_HOURS boyunca yerinde
// kalır; yalnız beğenilmeyen şarkının kutusu yedek adayla değişir, çalan şarkı yerinde kalır.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::model::{Section, TrackInfo};
use crate::recommend::{day_hash, weighted_day_order, Profile};

/// Izgaranın yeniden kurulma aralığı (saat).
pub const QUICK_REFRESH_HOURS: u64 = 4;
/// İlk sayfadaki kutu sayısı.
pub const FIRST_PAGE: usize = 6;
const DAY: u64 = 86400;
/// "Yeni" işareti ancak bu kadar tamamlanmış dinlemesi olan profilde anlamlı (yeni kullanıcıda her şey yenidir).
const MIN_LISTENS_FOR_FRESH: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickPick {
    pub track: TrackInfo,
    /// Hiç dinlenmemiş keşif şarkısı ("yeni" rozeti).
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuickSnapshot {
    pub made_at: u64,
    /// Kurulurken kişisel karışım var mıydı; yoksa karışımlar gelince hemen yeniden kurulur.
    #[serde(default)]
    pub had_personal: bool,
    pub picks: Vec<QuickPick>,
}

/// Aday havuzları; sıralı, en iyisi başta.
struct Pools {
    favorites: Vec<TrackInfo>,
    missed: Vec<TrackInfo>,
    suggested: Vec<TrackInfo>,
    discover: Vec<TrackInfo>,
    fallback: Vec<TrackInfo>,
    fresh_ok: bool,
}

/// Her gün içinden seçim yapılan favori havuzu.
const FAVORITE_POOL: usize = 12;

fn pools(p: &Profile, personal: &[Section], fallback: &[Section], at: u64) -> Pools {
    // Son 7 günde iki kez atlanan ya da son bir gün içinde atlanan dinlenir; tek eski atlama yasak değil.
    let mut skips: HashMap<String, (u32, u64)> = HashMap::new();
    for l in p.listens.iter().filter(|l| l.ts >= at.saturating_sub(7 * DAY) && l.skipped()) {
        let e = skips.entry(l.track.key()).or_default();
        e.0 += 1;
        e.1 = e.1.max(l.ts);
    }
    let skipped: HashSet<String> = skips.into_iter().filter(|(_, (n, last))| *n >= 2 || *last + DAY > at).map(|(k, _)| k).collect();
    let just_played = p.played_since_at(3, at);
    let liked: HashSet<String> = p.likes.iter().map(|t| t.key()).collect();
    let boosted: HashSet<String> = p.boosted_tracks.iter().map(|t| t.key()).collect();
    let ok = |t: &TrackInfo| !p.is_disliked(t) && !skipped.contains(&t.key()) && !just_played.contains(&t.key());

    // Şarkı başına: son çalınma, toplam tamamlanma, son 30 günde azalan ağırlıklı tamamlanma.
    struct Stat {
        track: TrackInfo,
        last: u64,
        done: u32,
        recent: f32,
    }
    let mut stats: HashMap<String, Stat> = HashMap::new();
    let month = at.saturating_sub(30 * DAY);
    let mut completed = 0usize;
    for l in &p.listens {
        let e = stats.entry(l.track.key()).or_insert(Stat { track: l.track.clone(), last: 0, done: 0, recent: 0.0 });
        e.last = e.last.max(l.ts);
        if l.skipped() {
            continue;
        }
        completed += 1;
        e.done += 1;
        if l.ts >= month {
            let days = at.saturating_sub(l.ts) as f64 / DAY as f64;
            e.recent += l.signal() * 0.5f64.powf(days / 14.0) as f32;
        }
    }

    let mut favorites: Vec<(f32, TrackInfo)> = stats
        .values()
        .filter(|s| s.recent > 0.0 && ok(&s.track))
        .map(|s| {
            let k = s.track.key();
            let bonus = if boosted.contains(&k) { 1.5 } else { 0.0 } + if liked.contains(&k) { 1.0 } else { 0.0 };
            // Az önce çalınan bir süre geri dursun: kutudan çalmak şarkıyı kutuya yapıştırmasın.
            let tired = if s.last + 36 * 3600 > at { 0.35 } else { 1.0 };
            ((s.recent + bonus) * tired, s.track.clone())
        })
        .collect();
    favorites.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.key().cmp(&b.1.key())));
    // En sevilenler arasından her gün başka üçü öne gelir: çok sevilen daha sık, ama her gün değil.
    let rest = favorites.split_off(favorites.len().min(FAVORITE_POOL));
    let favorites: Vec<TrackInfo> = weighted_day_order(favorites, at / DAY).into_iter().chain(rest.into_iter().map(|x| x.1)).collect();

    // Özlenen favoriler: beğenilmiş ya da en az 3 kez tamamlanmış, 14+ gündür (ya da hiç) çalınmamış.
    let day = at / DAY;
    let cutoff = at.saturating_sub(14 * DAY);
    let mut missed: Vec<(bool, u64, TrackInfo)> = Vec::new();
    let mut seen = HashSet::new();
    for t in p.likes.iter().rev() {
        let last = stats.get(&t.key()).map(|s| s.last).unwrap_or(0);
        if last < cutoff && ok(t) && seen.insert(t.key()) {
            missed.push((true, day_hash(&t.key(), day), t.clone()));
        }
    }
    for s in stats.values() {
        if s.done >= 3 && s.last < cutoff && ok(&s.track) && seen.insert(s.track.key()) {
            missed.push((false, day_hash(&s.track.key(), day), s.track.clone()));
        }
    }
    // Beğenilenler önce; kendi içinde günlük döner.
    missed.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

    let heard: HashSet<String> = stats.keys().cloned().collect();
    let unheard = |t: &&TrackInfo| !heard.contains(&t.key()) && !liked.contains(&t.key()) && !p.is_disliked(t);
    // Güvenilir öneri: her kişisel karışımın ilk dinlenmemiş şarkısı.
    let suggested: Vec<TrackInfo> =
        personal.iter().filter_map(|s| s.items.iter().find(|t| unheard(t)).cloned()).collect();
    // Keşif: karışımlardan sırayla (her karışımdan bir tur), sonra raflar.
    let mut discover = Vec::new();
    let longest = personal.iter().map(|s| s.items.len()).max().unwrap_or(0);
    for i in 0..longest.min(20) {
        for s in personal {
            if let Some(t) = s.items.get(i).filter(|t| unheard(t)) {
                discover.push(t.clone());
            }
        }
    }
    // Raflar: sırayla birer şarkı (tek rafın baştan doldurmaması için).
    let mut fb = Vec::new();
    let longest = fallback.iter().map(|s| s.items.len()).max().unwrap_or(0);
    for i in 0..longest.min(8) {
        for s in fallback {
            if let Some(t) = s.items.get(i).filter(|t| !p.is_disliked(t)) {
                fb.push(t.clone());
            }
        }
    }

    Pools {
        favorites,
        missed: missed.into_iter().map(|x| x.2).collect(),
        suggested,
        discover,
        fallback: fb,
        fresh_ok: completed >= MIN_LISTENS_FOR_FRESH,
    }
}

/// Sanatçı sınırı ve tekrarsızlıkla dolduran yardımcı.
struct Grid {
    picks: Vec<QuickPick>,
    keys: HashSet<String>,
    artists: HashMap<String, usize>,
}

impl Grid {
    fn new() -> Self {
        Self { picks: Vec::new(), keys: HashSet::new(), artists: HashMap::new() }
    }

    fn fits(&self, t: &TrackInfo, per_artist: usize) -> bool {
        !self.keys.contains(&t.key()) && self.artists.get(&t.artist_id()).copied().unwrap_or(0) < per_artist
    }

    /// `pool` içinden sığan ilk `want` şarkıyı ekler; eklenen sayıyı döner.
    fn take(&mut self, pool: &[TrackInfo], want: usize, per_artist: usize, fresh: bool) -> usize {
        let mut added = 0;
        for t in pool {
            if added >= want {
                break;
            }
            if self.fits(t, per_artist) {
                self.push(t.clone(), fresh);
                added += 1;
            }
        }
        added
    }

    fn push(&mut self, t: TrackInfo, fresh: bool) {
        self.keys.insert(t.key());
        *self.artists.entry(t.artist_id()).or_insert(0) += 1;
        self.picks.push(QuickPick { track: t, fresh });
    }
}

/// Izgarayı sıfırdan kurar (`n` kutu; Android 16, masaüstü 8).
pub fn build_quick(p: &Profile, personal: &[Section], fallback: &[Section], n: usize, at: u64) -> Vec<QuickPick> {
    let pl = pools(p, personal, fallback, at);
    let mut g = Grid::new();
    let first = FIRST_PAGE.min(n);

    // İlk sayfa: 3 favori, 2 özlenen, 1 öneri; eksik kalan kova sıradakilerden dolar.
    let mut want = [3usize, 2, 1];
    let order: [&[TrackInfo]; 3] = [&pl.favorites, &pl.missed, &pl.suggested];
    for (i, pool) in order.iter().enumerate() {
        let w = want[i].min(first - g.picks.len());
        let got = g.take(pool, w, 1, false);
        if i + 1 < want.len() {
            want[i + 1] += w - got;
        }
    }
    for pool in [&pl.favorites, &pl.missed, &pl.suggested, &pl.discover, &pl.fallback] {
        let left = first - g.picks.len();
        g.take(pool, left, 1, false);
    }

    // Kalan kutular: son çeyrek keşif, aradakiler tanıdık şarkılar (favori ve özlenen sırayla).
    if n > first {
        let fresh_slots = if pl.fresh_ok { (n / 4).max(1) } else { 0 };
        let familiar_end = n - fresh_slots;
        let mut fi = 0;
        let mut mi = 0;
        while g.picks.len() < familiar_end && (fi < pl.favorites.len() || mi < pl.missed.len()) {
            // İki favori, bir özlenen.
            let use_missed = g.picks.len() % 3 == 2 && mi < pl.missed.len() || fi >= pl.favorites.len();
            let t = if use_missed {
                mi += 1;
                &pl.missed[mi - 1]
            } else {
                fi += 1;
                &pl.favorites[fi - 1]
            };
            if g.fits(t, 2) {
                g.push(t.clone(), false);
            }
        }
        // Keşif kuyruğu; tanıdıklar yetmediyse sanatçı sınırı gevşetilerek kuyruğun ÖNÜNE eklenir.
        let mark = g.picks.len();
        g.take(&pl.discover, n.saturating_sub(mark), 2, pl.fresh_ok);
        let left = n.saturating_sub(g.picks.len());
        g.take(&pl.fallback, left, 2, false);
        if g.picks.len() < n {
            let tail = g.picks.split_off(mark);
            for pool in [&pl.favorites, &pl.missed, &pl.suggested, &pl.fallback] {
                let left = n.saturating_sub(tail.len() + g.picks.len());
                g.take(pool, left, 4, false);
            }
            g.picks.extend(tail);
        }
    }
    g.picks
}

/// Kayıtlı ızgarayı tazeler: süresi dolmadıysa yerinde tutar, yalnız beğenilmeyen kutuları değiştirir;
/// dolduysa (ya da karışımlar sonradan geldiyse, kutu sayısı değiştiyse) yeniden kurar.
pub fn refresh_quick(
    old: Option<QuickSnapshot>,
    p: &Profile,
    personal: &[Section],
    fallback: &[Section],
    n: usize,
    at: u64,
) -> QuickSnapshot {
    let has_personal = personal.iter().any(|s| !s.items.is_empty());
    let has_data = has_personal || fallback.iter().any(|s| !s.items.is_empty()) || !p.listens.is_empty() || !p.likes.is_empty();
    if let Some(mut old) = old {
        let fresh_enough = at >= old.made_at && at - old.made_at < QUICK_REFRESH_HOURS * 3600;
        let complete = old.picks.len() >= n || !has_data;
        if fresh_enough && complete && (old.had_personal || !has_personal) {
            old.picks.truncate(n);
            if old.picks.iter().any(|q| p.is_disliked(&q.track)) {
                let spare = build_quick(p, personal, fallback, n * 2, at);
                let used: HashSet<String> = old.picks.iter().map(|q| q.track.key()).collect();
                let mut spare = spare.into_iter().filter(|q| !used.contains(&q.track.key()));
                for slot in old.picks.iter_mut() {
                    if p.is_disliked(&slot.track) {
                        if let Some(r) = spare.next() {
                            *slot = r;
                        }
                    }
                }
                old.picks.retain(|q| !p.is_disliked(&q.track));
            }
            return old;
        }
    }
    QuickSnapshot { made_at: at, had_personal: has_personal, picks: build_quick(p, personal, fallback, n, at) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listens::Listen;
    use crate::model::Source;

    fn tr(id: &str, artist: &str) -> TrackInfo {
        TrackInfo { source: Source::Ytm, id: id.into(), title: id.into(), artist: artist.into(), album: String::new(), duration: 200.0, thumb: String::new(), url: None }
    }

    fn done(t: TrackInfo, ts: u64) -> Listen {
        Listen { ts, track: t, played: 200.0, extra: Default::default() }
    }

    const NOW: u64 = 1_800_000_000;

    fn shelf(items: Vec<TrackInfo>) -> Section {
        Section { title: "mix".into(), items, ..Default::default() }
    }

    #[test]
    fn most_played_song_leads_often_but_not_every_day() {
        let mut days = 0;
        for d in 0..30 {
            let at = NOW + d * DAY;
            let mut p = Profile::default();
            for i in 0..15 {
                for k in 0..if i == 0 { 12 } else { 4 } {
                    p.listens.push(done(tr(&format!("s{i}"), &format!("A{i}")), at - (3 + k) * DAY));
                }
            }
            let g = build_quick(&p, &[], &[], 8, at);
            days += g.iter().take(3).any(|q| q.track.id == "s0") as u32;
        }
        assert!((6..=24).contains(&days), "30 günün {days} günü");
    }

    #[test]
    fn one_old_skip_does_not_ban_a_favorite() {
        let mut p = Profile::default();
        for k in 0..3 {
            p.listens.push(done(tr("a", "A"), NOW - (6 + k) * DAY));
        }
        let skip = |ts| Listen { ts, track: tr("a", "A"), played: 4.0, extra: Default::default() };
        p.listens.push(skip(NOW - 3 * DAY));
        assert!(build_quick(&p, &[], &[], 6, NOW).iter().any(|q| q.track.id == "a"));
        p.listens.push(skip(NOW - 2 * DAY));
        assert!(!build_quick(&p, &[], &[], 6, NOW).iter().any(|q| q.track.id == "a"));
    }

    #[test]
    fn first_page_mixes_favorites_missed_and_a_suggestion() {
        let mut p = Profile::default();
        for (i, a) in ["A", "B", "C", "D"].iter().enumerate() {
            for k in 0..3 {
                p.listens.push(done(tr(&format!("f{i}"), a), NOW - (5 + k) * DAY));
            }
        }
        p.likes.push(tr("old1", "E"));
        p.likes.push(tr("old2", "F"));
        p.listens.push(done(tr("old1", "E"), NOW - 40 * DAY));
        let mix = shelf(vec![tr("f0", "A"), tr("new1", "G"), tr("new2", "H")]);
        let g = build_quick(&p, &[mix], &[], 6, NOW);
        let ids: Vec<&str> = g.iter().map(|q| q.track.id.as_str()).collect();
        assert_eq!(ids.len(), 6);
        assert_eq!(&ids[..3].iter().filter(|i| i.starts_with('f')).count(), &3);
        assert!(ids.contains(&"old1") && ids.contains(&"old2"));
        assert!(ids.contains(&"new1"));
        assert!(g.iter().all(|q| !q.fresh), "ilk sayfada yeni rozeti yok");
    }

    #[test]
    fn just_played_and_skipped_are_left_out() {
        let mut p = Profile::default();
        p.listens.push(done(tr("now", "A"), NOW - 600));
        p.listens.push(Listen { ts: NOW - DAY, track: tr("skip", "B"), played: 5.0, extra: Default::default() });
        p.listens.push(done(tr("ok", "C"), NOW - 2 * DAY));
        let ids: Vec<String> = build_quick(&p, &[], &[], 6, NOW).into_iter().map(|q| q.track.id).collect();
        assert_eq!(ids, vec!["ok"]);
    }

    #[test]
    fn tail_is_marked_fresh_and_artists_are_capped() {
        let mut p = Profile::default();
        for i in 0..12 {
            p.listens.push(done(tr(&format!("a{i}"), "Same"), NOW - DAY - i));
        }
        let mix = shelf((0..10).map(|i| tr(&format!("n{i}"), &format!("X{i}"))).collect());
        let g = build_quick(&p, &[mix], &[], 16, NOW);
        assert!(g.iter().filter(|q| q.track.artist == "Same").count() <= 4);
        let fresh: Vec<_> = g.iter().filter(|q| q.fresh).collect();
        assert!(fresh.len() >= 4);
        assert!(g.iter().rev().take(4).all(|q| q.fresh));
    }

    #[test]
    fn snapshot_stays_put_and_only_disliked_slot_changes() {
        let mut p = Profile::default();
        for i in 0..8 {
            p.listens.push(done(tr(&format!("t{i}"), &format!("A{i}")), NOW - 2 * DAY - i));
        }
        let s1 = refresh_quick(None, &p, &[], &[], 6, NOW);
        // Bir saat sonra yeni dinleme gelse de ızgara aynı kalır.
        p.listens.push(done(tr("t7", "A7"), NOW + 1800));
        let s2 = refresh_quick(Some(s1.clone()), &p, &[], &[], 6, NOW + 3600);
        let keys = |s: &QuickSnapshot| s.picks.iter().map(|q| q.track.key()).collect::<Vec<_>>();
        assert_eq!(keys(&s1), keys(&s2));
        // Üçüncü kutu beğenilmeyince yalnız o değişir.
        let gone = s2.picks[2].track.clone();
        p.disliked_tracks.push(gone.clone());
        let s3 = refresh_quick(Some(s2.clone()), &p, &[], &[], 6, NOW + 3700);
        assert_ne!(s3.picks[2].track.key(), gone.key());
        assert_eq!(s3.picks[0].track.key(), s2.picks[0].track.key());
        assert_eq!(s3.picks[5].track.key(), s2.picks[5].track.key());
        // Süre dolunca yeniden kurulur.
        let s4 = refresh_quick(Some(s3), &p, &[], &[], 6, NOW + 5 * 3600);
        assert_eq!(s4.made_at, NOW + 5 * 3600);
    }

    #[test]
    fn new_user_fills_from_shelves_without_badges() {
        let p = Profile::default();
        let shelves = vec![shelf((0..6).map(|i| tr(&format!("s{i}"), &format!("S{i}"))).collect())];
        let g = build_quick(&p, &[], &shelves, 6, NOW);
        assert_eq!(g.len(), 6);
        assert!(g.iter().all(|q| !q.fresh));
    }
}
