//! vynz-core'un Kotlin'e açılan yüzü. Çekirdek UniFFI'den habersiz kalsın diye tipler burada
//! aynalanır; çağrılar engelleyicidir, Kotlin tarafı Dispatchers.IO üzerinden çağırır.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use vynz_core::model::{Feed as CoreFeed, Page as CorePage, Section, TrackInfo};
use vynz_core::source::MusicSource;

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
pub enum VynzError {
    Failed { detail: String },
}

impl std::fmt::Display for VynzError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VynzError::Failed { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for VynzError {}

#[derive(uniffi::Record)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Saniye; bilinmiyorsa 0.
    pub duration: f32,
    pub thumb: String,
}

impl From<TrackInfo> for Track {
    fn from(t: TrackInfo) -> Self {
        Self { id: t.id, title: t.title, artist: t.artist, album: t.album, duration: t.duration, thumb: t.thumb }
    }
}

/// Albüm, çalma listesi ya da sanatçı kartı.
#[derive(uniffi::Record)]
pub struct Card {
    /// "album" | "playlist" | "artist"
    pub kind: String,
    /// Albüm `MPRE...`, liste öneksiz kimlik, sanatçı `UC...`.
    pub key: String,
    pub title: String,
    pub sub: String,
    pub thumb: String,
}

/// Yatay raf: şarkılar ya da kartlar.
#[derive(uniffi::Record)]
pub struct Shelf {
    pub title: String,
    pub tracks: Vec<Track>,
    pub cards: Vec<Card>,
}

impl From<Section> for Shelf {
    fn from(s: Section) -> Self {
        Self {
            title: s.title,
            tracks: s.items.into_iter().map(Track::from).collect(),
            cards: s
                .cards
                .into_iter()
                .map(|c| Card { kind: c.kind, key: c.key, title: c.title, sub: c.sub, thumb: c.thumb })
                .collect(),
        }
    }
}

#[derive(uniffi::Record)]
pub struct Feed {
    pub shelves: Vec<Shelf>,
    /// Sonraki parçanın belirteci; `None` ise akış bitti.
    pub cont: Option<String>,
}

impl From<CoreFeed> for Feed {
    fn from(f: CoreFeed) -> Self {
        Self { shelves: f.sections.into_iter().map(Shelf::from).collect(), cont: f.cont }
    }
}

#[derive(uniffi::Record)]
pub struct Page {
    pub title: String,
    pub sub: String,
    pub thumb: String,
    pub tracks: Vec<Track>,
    pub shelves: Vec<Shelf>,
}

impl From<CorePage> for Page {
    fn from(p: CorePage) -> Self {
        Self {
            title: p.title,
            sub: p.sub,
            thumb: p.thumb,
            tracks: p.tracks.into_iter().map(Track::from).collect(),
            shelves: p.sections.into_iter().map(Shelf::from).collect(),
        }
    }
}

fn fail(detail: String) -> VynzError {
    VynzError::Failed { detail }
}

/// Çalınabilir ses adresi.
#[derive(uniffi::Record, Clone)]
pub struct Stream {
    pub url: String,
    /// Unix saniyesi.
    pub expire: u64,
    /// Bayt; bilinmiyorsa `None`.
    pub content_length: Option<u64>,
    /// "webm" | "m4a"
    pub ext: Option<String>,
}

/// Adresin bitmesine bu kadar kala yeniden çöz (masaüstündeki EXPIRY_MARGIN ile aynı).
const EXPIRY_MARGIN: u64 = 120;

#[derive(uniffi::Object)]
pub struct Ytm {
    inner: vynz_core::innertube::Client,
    streams: Mutex<HashMap<String, Stream>>,
}

#[uniffi::export]
impl Ytm {
    /// `state_dir`: visitorData gibi küçük durum dosyalarının klasörü (uygulamanın filesDir'i).
    #[uniffi::constructor]
    pub fn new(hl: String, gl: String, state_dir: String) -> Arc<Self> {
        vynz_core::ytfast::set_state_dir(PathBuf::from(state_dir));
        Arc::new(Self { inner: vynz_core::innertube::Client::new(&hl, &gl), streams: Mutex::new(HashMap::new()) })
    }

    /// Video kimliğinin ses adresi (visionOS istemcisi). Süresi dolmamışsa önbellekten döner.
    pub fn resolve_stream(&self, video_id: String) -> Result<Stream, VynzError> {
        let now = vynz_core::ytfast::now();
        if let Some(s) = self.streams.lock().unwrap().get(&video_id) {
            if s.expire > now + EXPIRY_MARGIN {
                return Ok(s.clone());
            }
        }
        let r = vynz_core::ytfast::resolve(&format!("https://music.youtube.com/watch?v={video_id}"))
            .map_err(|detail| VynzError::Failed { detail })?;
        let s = Stream { url: r.stream, expire: r.expire, content_length: r.content_length, ext: r.ext };
        self.streams.lock().unwrap().insert(video_id, s.clone());
        Ok(s)
    }

    /// Adres reddedildiyse (ör. HTTP 403) önbellekten at; sonraki çağrı yeniden çözer.
    pub fn forget_stream(&self, video_id: String) {
        self.streams.lock().unwrap().remove(&video_id);
    }

    pub fn search_songs(&self, query: String) -> Result<Vec<Track>, VynzError> {
        self.inner
            .search_songs(&query)
            .map(|v| v.into_iter().map(Track::from).collect())
            .map_err(|detail| VynzError::Failed { detail })
    }

    /// Aramadaki sanatçı, albüm ve liste kartları.
    pub fn search_cards(&self, query: String) -> Result<Vec<Card>, VynzError> {
        self.inner
            .search_cards(&query)
            .map(|v| v.into_iter().map(|c| Card { kind: c.kind, key: c.key, title: c.title, sub: c.sub, thumb: c.thumb }).collect())
            .map_err(fail)
    }

    pub fn home(&self) -> Result<Feed, VynzError> {
        self.inner.home().map(Feed::from).map_err(fail)
    }

    pub fn home_more(&self, cont: String) -> Result<Feed, VynzError> {
        self.inner.home_more(&cont).map(Feed::from).map_err(fail)
    }

    pub fn album(&self, id: String) -> Result<Page, VynzError> {
        self.inner.album(&id).map(Page::from).map_err(fail)
    }

    pub fn playlist(&self, id: String) -> Result<Page, VynzError> {
        self.inner.playlist(&id).map(Page::from).map_err(fail)
    }

    pub fn artist(&self, id: String) -> Result<Page, VynzError> {
        self.inner.artist(&id).map(Page::from).map_err(fail)
    }

    /// Parçadan başlayan radyo sırası (parçanın kendisi hariç).
    /// YouTube Music oturum çerezini bağlar (`None`: çıkış). Ana sayfa hesaba göre gelir.
    pub fn set_cookie(&self, cookie: Option<String>) -> Result<(), VynzError> {
        self.inner.set_cookie(cookie).map_err(fail)
    }

    pub fn account_name(&self) -> Result<String, VynzError> {
        self.inner.account_name().map_err(fail)
    }

    /// Dinlemeyi hesabın YouTube Music geçmişine yazar.
    pub fn add_history(&self, video_id: String) -> Result<(), VynzError> {
        self.inner.add_history(&video_id).map_err(fail)
    }

    /// Hesapta beğen ya da beğeniyi kaldır.
    pub fn rate(&self, video_id: String, like: bool) -> Result<(), VynzError> {
        self.inner.rate(&video_id, like).map_err(fail)
    }

    pub fn radio(&self, video_id: String) -> Result<Vec<Track>, VynzError> {
        self.inner.radio(&video_id).map(|v| v.into_iter().map(Track::from).collect()).map_err(fail)
    }
}

/// Zamanlı söz satırı (saniye).
#[derive(uniffi::Record)]
pub struct LyricLine {
    pub t: f32,
    pub end: f32,
    pub text: String,
}

#[derive(uniffi::Record)]
pub struct Lyrics {
    /// Satırlar zamanlı mı; değilse `t` ve `end` 0.
    pub synced: bool,
    /// Kaynağın adı ("LRCLIB").
    pub source: String,
    pub lines: Vec<LyricLine>,
}

/// Şarkının sözleri (LRCLIB; zamanlı olan, sonra süresi en yakın). `agent`: uygulamanın kimliği.
#[uniffi::export]
pub fn lyrics(track: Track, agent: String) -> Result<Lyrics, VynzError> {
    let t = TrackInfo {
        source: vynz_core::model::Source::Ytm,
        id: track.id,
        title: track.title,
        artist: track.artist,
        album: track.album,
        duration: track.duration,
        thumb: track.thumb,
        url: None,
    };
    let (l, _) = vynz_core::lyrics::lrclib(&t, &agent).map_err(fail)?;
    Ok(Lyrics {
        synced: l.synced,
        source: l.source,
        lines: l.lines.into_iter().map(|x| LyricLine { t: x.t, end: x.end, text: x.text }).collect(),
    })
}

#[derive(uniffi::Record)]
pub struct Translation {
    /// Algılanan kaynak dil.
    pub lang: String,
    /// Satır satır çeviri; şarkı zaten hedef dildeyse boş.
    pub lines: Vec<String>,
}

/// Satırları `target` diline çevir.
#[uniffi::export]
pub fn translate(lines: Vec<String>, target: String) -> Result<Translation, VynzError> {
    vynz_core::lyrics::translate(&lines, &target).map(|(lang, lines)| Translation { lang, lines }).map_err(fail)
}

// ---------------------------------------------------------------- Vynz Hesap (bulut yedeği)

fn ytm_info(t: Track) -> TrackInfo {
    TrackInfo {
        source: vynz_core::model::Source::Ytm,
        id: t.id,
        title: t.title,
        artist: t.artist,
        album: t.album,
        duration: t.duration,
        thumb: t.thumb,
        url: None,
    }
}

/// Masaüstünden gelen kayıtlı liste; yalnız YouTube Music şarkıları (telefonda çalınabilenler).
#[derive(uniffi::Record)]
pub struct CloudPlaylist {
    pub name: String,
    pub origin: String,
    pub hidden: bool,
    pub tracks: Vec<Track>,
    /// Listede telefonda çalınamayan (SoundCloud vb.) şarkı sayısı.
    pub skipped: u32,
}

#[derive(uniffi::Record)]
pub struct CloudSync {
    /// Birleşmiş beğeniler (yalnız YouTube Music); yerel kayıt bununla değiştirilir.
    pub likes: Vec<Track>,
    /// Bir sonraki eşitlemede verilecek ortak taban.
    pub base: Vec<String>,
    pub playlists: Vec<CloudPlaylist>,
    pub has_backup: bool,
    /// Yükleme sıklık sınırına takıldıysa saniye.
    pub retry_after: Option<u64>,
}

#[derive(uniffi::Record)]
pub struct CloudStatus {
    pub has_backup: bool,
    pub max_bytes: u64,
    pub days_left: u32,
}

#[uniffi::export]
pub fn cloud_login_url(provider: String) -> String {
    vynz_core::sync::login_url(&provider)
}

#[uniffi::export]
pub fn cloud_status(token: String) -> Result<CloudStatus, VynzError> {
    let s = vynz_core::sync::check_me(&token).map_err(fail)?;
    Ok(CloudStatus { has_backup: s.has_backup, max_bytes: s.max_bytes as u64, days_left: s.days_left })
}

/// Beğenileri bulutla iki yönlü eşitler ve buluttaki listeleri döndürür. Bulutta telefonda
/// çalınamayan (YouTube Music dışı) beğeniler korunur: telefonda hiç silinmemiş sayılır.
#[uniffi::export]
pub fn cloud_sync(token: String, base: Vec<String>, likes: Vec<Track>) -> Result<CloudSync, VynzError> {
    use vynz_core::model::Source;
    use vynz_core::sync as s;
    let remote = s::download(&token).map_err(fail)?;
    let mut local: Vec<TrackInfo> = likes.into_iter().map(ytm_info).collect();
    if let Some(b) = &remote {
        local.extend(s::bundle_likes(b).into_iter().filter(|t| t.source != Source::Ytm));
    }
    let r = s::sync_likes_with(&token, &base, &local, remote).map_err(fail)?;
    let playlists = r
        .bundle
        .as_ref()
        .and_then(|b| b.library.as_ref())
        .and_then(serde_json::Value::as_array)
        .map(|lists| {
            lists
                .iter()
                .filter_map(|p| {
                    let name = p["name"].as_str()?.to_string();
                    let all: Vec<TrackInfo> = p["tracks"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect())
                        .unwrap_or_default();
                    let total = all.len();
                    let tracks: Vec<Track> = all.into_iter().filter(|t| t.source == Source::Ytm).map(Track::from).collect();
                    Some(CloudPlaylist {
                        name,
                        origin: p["origin"].as_str().unwrap_or_default().to_string(),
                        hidden: p["hidden"].as_bool().unwrap_or(false),
                        skipped: (total - tracks.len()) as u32,
                        tracks,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(CloudSync {
        likes: r.likes.into_iter().filter(|t| t.source == Source::Ytm).map(Track::from).collect(),
        base: r.base,
        playlists,
        has_backup: r.bundle.is_some(),
        retry_after: r.retry_after,
    })
}

#[uniffi::export]
pub fn cloud_logout(token: String) {
    vynz_core::sync::logout_remote(&token);
}

#[uniffi::export]
pub fn cloud_delete(token: String) -> Result<(), VynzError> {
    vynz_core::sync::delete_remote(&token).map_err(fail)
}
