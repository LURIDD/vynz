// Öneri algoritması: çekirdekteki (`vynz_core::recommend`) ortak mantığa ince masaüstü sarmalayıcısı.

use std::collections::{HashMap, HashSet};

use crate::history::History;
use crate::model::{Section, TrackInfo};
pub use vynz_core::recommend::{genre_query, GENRES, LISTEN_AGAIN};
#[cfg(test)]
pub use vynz_core::recommend::{is_junk, MAX_SEEDS};

fn to_profile(h: &History) -> vynz_core::recommend::Profile {
    let listens = h
        .listens
        .iter()
        .map(|l| {
            let mut extra = serde_json::Map::new();
            if let Some(d) = &l.device {
                extra.insert("device".into(), serde_json::Value::String(d.clone()));
            }
            vynz_core::listens::Listen {
                ts: l.ts,
                track: l.track.clone(),
                played: l.played,
                extra,
            }
        })
        .collect();
    vynz_core::recommend::Profile {
        listens,
        likes: h.likes.clone(),
        disliked_tracks: h.disliked_tracks.clone(),
        disliked_artists: h.disliked_artists.clone(),
        boosted_tracks: h.boosted_tracks.clone(),
    }
}

/// Radyosu alınacak tohum şarkılar ve ağırlıkları (yalnız YouTube Music: radyo oradan).
#[cfg(test)]
pub fn seeds(h: &History) -> Vec<(TrackInfo, f32)> {
    vynz_core::recommend::seeds(&to_profile(h))
}

/// Geçmiş ve kullanıcının Zevkler ekranında seçtiği örnek şarkıları harmanlar.
pub fn seeds_with_tastes(h: &History, taste_tracks: &[TrackInfo]) -> Vec<(TrackInfo, f32)> {
    vynz_core::recommend::seeds_with_tastes(&to_profile(h), taste_tracks)
}

/// Kişisel raflar. `radios`: tohum anahtarı -> o şarkının radyosu.
#[cfg(test)]
pub fn build(h: &History, seeds: &[(TrackInfo, f32)], radios: &HashMap<String, Vec<TrackInfo>>) -> Vec<Section> {
    vynz_core::recommend::build(&to_profile(h), seeds, radios)
}

/// Kişisel raflar + isteğe bağlı "Önerme" sanatçı filtresi (yalnızca Ana Sayfa).
pub fn build_with_blocked(
    h: &History,
    seeds: &[(TrackInfo, f32)],
    radios: &HashMap<String, Vec<TrackInfo>>,
    blocked_artists: &HashSet<String>,
) -> Vec<Section> {
    vynz_core::recommend::build_with_blocked(&to_profile(h), seeds, radios, blocked_artists)
}

/// "Yeniden dinle" rafı (kurallar core/src/recommend.rs).
pub fn listen_again(h: &History) -> Vec<TrackInfo> {
    vynz_core::recommend::listen_again_at(&to_profile(h), vynz_core::recommend::now_unix())
}

/// Hızlı erişim kutucukları (kurallar core/src/quick.rs). Izgara önbellekte saklanır ve
/// QUICK_REFRESH_HOURS boyunca yerinde kalır (kas hafızası).
pub fn quick_picks(h: &History, personal: &[Section], fallback: &[Section], n: usize) -> Vec<vynz_core::quick::QuickPick> {
    use vynz_core::quick::{refresh_quick, QuickSnapshot};
    let path = crate::paths::cache_dir().join("quick-picks.json");
    let old = std::fs::read_to_string(&path).ok().and_then(|j| serde_json::from_str::<QuickSnapshot>(&j).ok());
    let snap = refresh_quick(old, &to_profile(h), personal, fallback, n, vynz_core::recommend::now_unix());
    if let Ok(j) = serde_json::to_string(&snap) {
        let _ = std::fs::write(&path, j);
    }
    snap.picks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{artist_id, Listen};
    use crate::model::Source;

    fn tr(id: &str, artist: &str) -> TrackInfo {
        TrackInfo { source: Source::Ytm, id: id.into(), title: id.into(), artist: artist.into(), album: String::new(), duration: 200.0, thumb: String::new(), url: None }
    }

    fn listen(t: TrackInfo, played: f32) -> Listen {
        Listen { ts: crate::history::now(), track: t, played, device: None, src: None }
    }

    #[test]
    fn seeds_are_diverse_and_skips_ignored() {
        let mut h = History::default();
        for _ in 0..3 {
            h.listens.push(listen(tr("a1", "A"), 200.0));
            h.listens.push(listen(tr("a2", "A"), 200.0));
        }
        h.listens.push(listen(tr("b1", "B"), 190.0));
        h.listens.push(listen(tr("c1", "C"), 5.0)); // atlandı
        let s = seeds(&h);
        let artists: Vec<String> = s.iter().map(|(t, _)| t.artist.clone()).collect();
        assert!(artists.contains(&"A".to_string()) && artists.contains(&"B".to_string()));
        assert!(!artists.contains(&"C".to_string()));
        assert_eq!(artists.iter().filter(|a| *a == "A").count(), 1);
    }

    #[test]
    fn mix_excludes_skipped_and_limits_artists() {
        let mut h = History::default();
        h.listens.push(listen(tr("seed", "S"), 200.0));
        h.listens.push(listen(tr("bad", "X"), 4.0));
        let radio = vec![tr("seed", "S"), tr("bad", "X"), tr("r1", "R"), tr("r2", "R"), tr("r3", "R"), tr("q1", "Q")];
        let mut radios = HashMap::new();
        radios.insert(tr("seed", "S").key(), radio);
        let secs = build(&h, &[(tr("seed", "S"), 1.0)], &radios);
        let mix = &secs.iter().find(|s| s.title == "Senin için karışım").unwrap().items;
        assert!(!mix.iter().any(|t| t.id == "bad" || t.id == "seed"));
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
    fn boost_makes_track_a_seed() {
        let mut h = History::default();
        let rare = tr("rare", "Rare");
        h.listens.push(listen(rare.clone(), 40.0)); // az dinlendi; son dinlenen de değil
        for i in 0..10 {
            for _ in 0..2 {
                h.listens.push(listen(tr(&format!("h{i}"), &format!("Art{i}")), 200.0));
            }
        }
        assert!(!seeds(&h).iter().any(|(t, _)| t.id == "rare"));
        h.boosted_tracks.push(rare);
        let s = seeds(&h);
        assert!(s.iter().any(|(t, _)| t.id == "rare"));
        assert!(s.len() <= MAX_SEEDS);
    }

    #[test]
    fn tastes_blend_with_history_and_block_filters_artists() {
        let h = History::default();
        let tastes = vec![tr("t1", "RockBand"), tr("t2", "SynthDuo")];
        let s = seeds_with_tastes(&h, &tastes);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].0.id, "t1");

        let radio = vec![tr("good", "IndieAct"), tr("blocked_song", "UnwantedArtist")];
        let mut radios = HashMap::new();
        radios.insert(tr("t1", "RockBand").key(), radio);
        let mut blocked = HashSet::new();
        blocked.insert(artist_id(&tr("x", "UnwantedArtist")));
        let secs = build_with_blocked(&h, &s, &radios, &blocked);
        let mix = &secs.iter().find(|s| s.title == "Bugün için karışım").unwrap().items;
        assert!(mix.iter().any(|t| t.id == "good"));
        assert!(!mix.iter().any(|t| t.id == "blocked_song"));
    }
}
