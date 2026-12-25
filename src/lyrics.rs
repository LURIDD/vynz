//! Masaüstü söz arayüzü: tüm arama, öncelik, altyazı, önbellek ve ayrıştırma ortak
//! çekirdekte (`vynz_core::lyrics`) yapılır; burası yalnızca önbellek yolunu ve User-Agent'ı verir.

use std::path::PathBuf;

use crate::model::TrackInfo;
pub use vynz_core::lyrics::{
    dir, gap, line_rtl, mini_select, progress, song_rtl, strip_dir_mark, translate, visual_order, with_dir_mark, word_spans, FetchOptions, FetchOutcome, Lyrics, Progress,
};

/// Uygulamanın kimliği (Unison ve LRCLIB istekleri için).
pub const USER_AGENT: &str = concat!("Vynz/", env!("CARGO_PKG_VERSION"), " (https://github.com/LURIDD/vynz)");

pub fn cache_dir() -> PathBuf {
    crate::paths::cache_dir().join("lyrics")
}

/// Açılışta arka planda süresi dolmuş söz önbelleğini temizler.
pub fn prune_cache_bg() {
    let dir = cache_dir();
    std::thread::spawn(move || {
        vynz_core::lyrics::prune_cache(&dir);
        // 0.5.x'in Unison önbelleği: artık okunmuyor.
        let _ = std::fs::remove_dir_all(crate::paths::cache_dir().join("unison"));
    });
}

/// Kullanıcı "Yeniden dene" dediğinde ilgili parçanın disk önbelleğini temizler.
pub fn clear_cache_entry(t: &TrackInfo) {
    vynz_core::lyrics::clear_cache_entry(&cache_dir(), t);
}

/// Ortak çekirdekte söz çözümleme (disk önbelleği + 2 fazlı paralel arama).
pub fn resolve(t: &TrackInfo, on_progress: Option<&(dyn Fn(Lyrics) + Send + Sync)>) -> FetchOutcome {
    crate::ytfast::init();
    let dir = cache_dir();
    let opts = FetchOptions::new(USER_AGENT, Some(&dir));
    vynz_core::lyrics::resolve(t, &opts, on_progress)
}
