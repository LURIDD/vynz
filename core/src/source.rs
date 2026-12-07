//! Veri kaynağı soyutlaması. Masaüstü bu işleri bugün resolver.py (ytmusicapi) ile yapıyor;
//! Android'de Python olmadığı için `innertube::Client` kullanılır. İkisi aynı trait'i uygular,
//! çağıran taraf hangisinin arkada olduğunu bilmez.

use crate::model::TrackInfo;

pub type Result<T> = std::result::Result<T, String>;

pub trait MusicSource: Send + Sync {
    /// Şarkı araması (yalnız şarkılar; albüm, sanatçı, liste sonraki adımda).
    fn search_songs(&self, query: &str) -> Result<Vec<TrackInfo>>;
}
