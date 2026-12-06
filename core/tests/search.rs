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
