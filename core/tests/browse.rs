//! browse/next ayrıştırma testleri; yanıtlar 2026-12-06'da kaydedildi (hl=tr, gl=TR), izleme
//! alanları ve menüler küçültmek için ayıklandı.

use vynz_core::innertube::*;

fn load(n: &str) -> serde_json::Value {
    let path = format!("{}/tests/data/{n}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn home_first_page() {
    let h = parse_home(&load("home"));
    assert_eq!(h.sections.len(), 2);
    let pl = &h.sections[0];
    assert_eq!(pl.title, "Trend olan topluluk oynatma listeleri");
    assert_eq!(pl.style, 2);
    assert_eq!(pl.cards.len(), 10);
    assert_eq!(pl.cards[0].kind, "playlist");
    assert_eq!(pl.cards[0].key, "PL8BVGIGDrLq5BhO7l_vKl581Q-qoKEGbd", "VL öneki atılır");
    let songs = &h.sections[1];
    assert_eq!(songs.style, 0);
    assert_eq!(songs.items.len(), 20);
    assert_eq!((songs.items[0].id.as_str(), songs.items[0].artist.as_str()), ("WQvqf1lLQws", "BLOK3"));
    assert!(h.cont.is_some());
}

#[test]
fn home_continuation() {
    let h = parse_home(&load("home_cont"));
    assert_eq!(h.sections.len(), 3);
    assert_eq!(h.sections[1].title, "Günün hit şarkıları");
    assert!(h.sections.iter().all(|s| !s.cards.is_empty()));
    assert!(h.cont.is_some());
}

#[test]
fn album_page() {
    let (p, cont) = parse_collection(&load("album"));
    assert_eq!(p.title, "Sen Mühimsin");
    assert!(p.sub.starts_with("Nilüfer • Albüm • 1990"));
    assert_eq!(p.tracks.len(), 11);
    assert!(cont.is_none());
    let t = &p.tracks[0];
    assert_eq!((t.id.as_str(), t.artist.as_str(), t.album.as_str(), t.duration), ("2dDKrOsdAs8", "Nilüfer", "Sen Mühimsin", 221.0));
    assert_eq!(t.thumb, p.thumb, "albüm satırında kapak yok, albüm kapağı kullanılır");
}

#[test]
fn playlist_page() {
    let (p, _) = parse_collection(&load("playlist"));
    assert_eq!(p.title, "Türkçe Pop Hit Şarkılar 2025");
    assert_eq!(p.tracks.len(), 50);
    let t = &p.tracks[0];
    assert_eq!((t.id.as_str(), t.artist.as_str(), t.album.as_str(), t.duration), ("NDPWCGO7s6I", "manifest", "", 176.0));
    assert!(p.tracks.iter().all(|t| t.duration > 0.0 && !t.artist.is_empty() && !t.thumb.is_empty()));
}

#[test]
fn artist_page() {
    let (p, songs) = parse_artist(&load("artist"));
    assert_eq!(p.title, "Shawty");
    assert!(p.sub.contains("3,86"));
    assert_eq!(p.tracks.len(), 5);
    assert_eq!(p.tracks[0].artist, "Ebru Yaşar ve Shawty");
    assert_eq!(songs.as_deref(), Some("VLOLAK5uy_kZ6f2rOxzzHfHr8w208S3mrG7vGkxaXX8"));
    let similar = p.sections.iter().find(|s| s.title == "Benzer sanatçılar").unwrap();
    assert_eq!(similar.style, 3);
    assert!(similar.cards.iter().all(|c| c.kind == "artist" && c.key.starts_with("UC")));
    assert!(p.sections.iter().any(|s| s.cards.iter().any(|c| c.kind == "album" && c.key.starts_with("MPRE"))));
}

#[test]
fn radio_queue() {
    let r = parse_radio(&load("next_radio"));
    assert_eq!(r.len(), 50);
    let t = &r[1];
    assert_eq!((t.id.as_str(), t.title.as_str(), t.artist.as_str(), t.album.as_str(), t.duration), ("32C0ohT-JFU", "We Are the Champions", "Queen", "News Of The World", 180.0));
}

/// Gerçek ağ istekleri; `cargo test -- --ignored` ile çalışır.
#[test]
#[ignore]
fn live_browse() {
    let c = Client::new("tr", "TR");
    let h = c.home().unwrap();
    assert!(!h.sections.is_empty());
    let more = c.home_more(h.cont.as_deref().unwrap()).unwrap();
    assert!(!more.sections.is_empty(), "devam ilk sayfayı yeniden vermemeli");
    assert_ne!(more.sections[0].title, h.sections[0].title);
    let a = c.artist("UClqOw4yzPqeXiP7KgkOYCOw").unwrap();
    assert!(a.tracks.len() > 5, "en çok dinlenenler listesi açılmalı");
    let r = c.radio("BSTsnWoslP4").unwrap();
    assert!(r.len() > 20 && r.iter().all(|t| t.id != "BSTsnWoslP4"));
    println!("home {} + {} raf, sanatçı {} parça, radyo {}", h.sections.len(), more.sections.len(), a.tracks.len(), r.len());
}

#[test]
fn search_cards() {
    let c = parse_search_cards(&load("search_all"));
    let top = &c[0];
    assert_eq!((top.kind.as_str(), top.key.as_str(), top.title.as_str()), ("artist", "UCQm-Fc8TAF3c1hJffBPjxgw", "Tarkan"));
    assert!(c.iter().any(|x| x.kind == "album" && x.key == "MPREb_I9aW0u18UJ3" && x.title == "Adımı Kalbine Yaz"));
    assert!(c.iter().any(|x| x.kind == "playlist" && x.key == "PLOSWq66QRuQzX7ShTPc-pK-S6Gkedk_W4"));
    assert!(c.iter().all(|x| !x.key.starts_with("MPSP")), "podcastlar alınmaz");
}

/// Listeler sayfası (2026-12-07, hl=tr, gl=TR, kısaltıldı): yalnız sıralı raf kalır.
#[test]
fn charts_ranked_artists() {
    let s = parse_charts(&load("charts"));
    assert_eq!(s.len(), 1);
    let a = &s[0];
    assert_eq!(a.title, "Popüler sanatçılar");
    assert!(a.ranked);
    assert_eq!(a.rows, 4);
    assert_eq!(a.cards.len(), 6);
    assert!(a.cards.iter().all(|c| c.kind == "artist"));
    assert!(!a.cards[0].title.is_empty());
}

/// Hesabın kendi listesi: başlık `musicEditablePlaylistDetailHeaderRenderer` içinde (elle kurulmuş örnek).
#[test]
fn own_playlist_header() {
    let v = serde_json::json!({"contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{"tabRenderer": {"content": {"sectionListRenderer": {"contents": [
        {"musicEditablePlaylistDetailHeaderRenderer": {"header": {"musicResponsiveHeaderRenderer": {
            "title": {"runs": [{"text": "Favoriler"}]},
            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://x/a.jpg", "width": 544, "height": 544}]}}}
        }}}}
    ]}}}}]}}});
    let (p, _) = parse_collection(&v);
    assert_eq!(p.title, "Favoriler");
    assert!(!p.thumb.is_empty());
}
