use vynz_core::innertube::parse_search_songs;

#[test]
fn songs_from_saved_response() {
    let raw = include_str!("data/search_songs.json");
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    let tracks = parse_search_songs(&v);
    assert_eq!(tracks.len(), 20);
    let t = &tracks[0];
    assert_eq!(t.id, "BSTsnWoslP4");
    assert_eq!(t.title, "Bohemian Rhapsody");
    assert_eq!(t.artist, "Queen");
    assert_eq!(t.album, "A Night At The Opera");
    assert_eq!(t.duration, 355.0);
    assert!(t.thumb.contains("w544-h544"));
    assert!(tracks.iter().all(|t| t.id.len() == 11 && !t.title.is_empty() && !t.artist.is_empty()));
}

/// Gerçek ağ isteği; `cargo test -- --ignored` ile çalışır.
#[test]
#[ignore]
fn live_search() {
    use vynz_core::source::MusicSource;
    let c = vynz_core::innertube::Client::new("en", "US");
    let tracks = c.search_songs("bohemian rhapsody").unwrap();
    assert!(!tracks.is_empty());
    println!("{:#?}", &tracks[..3]);
}

fn load_top(n: &str) -> serde_json::Value {
    let path = format!("{}/tests/data/{n}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// En iyi sonuç kartı; yanıtlar 2026-12-07'de kaydedildi (hl=tr, gl=TR), yalnız kart bırakıldı.
#[test]
fn search_top_song_and_artist() {
    let s = vynz_core::innertube::parse_search_top(&load_top("search_top_song")).unwrap();
    let t = s.track.unwrap();
    assert_eq!((s.label.as_str(), t.id.as_str(), t.title.as_str(), t.artist.as_str()), ("Video", "vaXrcHa_gYU", "Gidemem", "Sezen Aksu"));
    assert_eq!(t.duration, 329.0);
    let a = vynz_core::innertube::parse_search_top(&load_top("search_top_artist")).unwrap();
    let c = a.card.unwrap();
    assert_eq!((a.label.as_str(), c.kind.as_str(), c.title.as_str()), ("Sanatçı", "artist", "Tarkan"));
    assert!(c.sub.starts_with("Aylık kitle"));
}
