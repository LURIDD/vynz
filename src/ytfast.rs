// visionOS InnerTube çözücüsü artık ortak çekirdekte (core/src/ytfast.rs).
// Burada yalnız masaüstünün visitorData klasörü bağlanır.

use std::sync::Once;

pub use vynz_core::ytfast::{CaptionTrack, UA, enabled, now, status_of, video_id};

use crate::resolve::Resolved;

fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| vynz_core::ytfast::set_state_dir(crate::paths::cache_dir()));
}

pub fn resolve(page_url: &str) -> Result<Resolved, String> {
    init();
    vynz_core::ytfast::resolve(page_url)
}

pub fn caption_tracks(id: &str) -> Result<Vec<CaptionTrack>, String> {
    init();
    vynz_core::ytfast::caption_tracks(id)
}

pub(crate) fn load_visitor() -> Option<String> {
    init();
    vynz_core::ytfast::load_visitor()
}

pub(crate) fn store_visitor(vd: &str) {
    init();
    vynz_core::ytfast::store_visitor(vd)
}

pub(crate) fn forget_visitor() {
    init();
    vynz_core::ytfast::forget_visitor()
}
