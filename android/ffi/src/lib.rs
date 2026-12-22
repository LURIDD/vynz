//! vynz-core'un Kotlin'e açılan yüzü. Çekirdek UniFFI'den habersiz kalsın diye tipler burada
//! aynalanır; çağrılar engelleyicidir, Kotlin tarafı Dispatchers.IO üzerinden çağırır.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use vynz_core::model::{Feed as CoreFeed, Page as CorePage, Section, TrackInfo};
use vynz_core::source::MusicSource;

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
pub enum VynzError {
    Failed { detail: String },
    AgeRestricted { detail: String },
    Unavailable { detail: String },
    LoginRequired { detail: String },
    Transient { detail: String },
}

impl std::fmt::Display for VynzError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VynzError::Failed { detail }
            | VynzError::AgeRestricted { detail }
            | VynzError::Unavailable { detail }
            | VynzError::LoginRequired { detail }
            | VynzError::Transient { detail } => f.write_str(detail),
        }
    }
}

impl From<vynz_core::ytfast::ResolveError> for VynzError {
    fn from(err: vynz_core::ytfast::ResolveError) -> Self {
        use vynz_core::ytfast::ResolveError;
        match err {
            ResolveError::AgeRestricted(detail) => VynzError::AgeRestricted { detail },
            ResolveError::Unavailable(detail) => VynzError::Unavailable { detail },
            ResolveError::LoginRequired(detail) => VynzError::LoginRequired { detail },
            ResolveError::Transient(detail) => VynzError::Transient { detail },
            ResolveError::Other(detail) => VynzError::Failed { detail },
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
pub struct TrackLinks {
    pub artist_id: String,
    pub album_id: String,
}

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

/// Aramanın en iyi sonucu ve kartları (tek istek).
#[derive(uniffi::Record)]
pub struct SearchTop {
    /// Türün yerel adı ("Sanatçı", "Şarkı", "Video"); en iyi sonuç yoksa boş.
    pub label: String,
    pub card: Option<Card>,
    pub track: Option<Track>,
    pub cards: Vec<Card>,
}

/// Yatay raf: şarkılar ya da kartlar.
#[derive(uniffi::Record)]
pub struct Shelf {
    pub title: String,
    pub tracks: Vec<Track>,
    pub cards: Vec<Card>,
    /// Sütun başına satır (liste rafları 3–4; kart rafları 0).
    pub rows: u32,
    /// Sıralı liste (sıra numarası gösterilir).
    pub ranked: bool,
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
            rows: s.rows,
            ranked: s.ranked,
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

fn write_cache(path: &str, sections: &[Section]) {
    if let Ok(s) = serde_json::to_string(sections) {
        let tmp = format!("{path}.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// `home_cached`/`charts_cached`'in yazdığı raflar; dosya yoksa ya da bozuksa boş.
#[uniffi::export]
pub fn cached_shelves(path: String) -> Vec<Shelf> {
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Section>>(&b).ok())
        .map(|v| v.into_iter().map(Shelf::from).collect())
        .unwrap_or_default()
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

// arm64'te JNA, yazmaçlara sığmayan çok sayıda yapı (RustBuffer) argümanını bozuk geçiriyor
// (yığın bozulması, rastgele çökme). Bu yüzden çok argümanlı çağrılar tek bir kayıt alır.
#[derive(uniffi::Record)]
pub struct PersonalMixesInput {
    pub history_lines: Vec<String>,
    pub likes: Vec<Track>,
    pub dislikes_tracks: Vec<Track>,
    pub dislikes_artists: Vec<String>,
    pub fallback_tracks: Vec<Track>,
    pub cache: String,
}

#[derive(uniffi::Object)]
pub struct Ytm {
    inner: vynz_core::innertube::Client,
    streams: vynz_core::stream_cache::StreamCache,
}

#[uniffi::export]
impl Ytm {
    /// `state_dir`: visitorData gibi küçük durum dosyalarının klasörü (uygulamanın filesDir'i).
    #[uniffi::constructor]
    pub fn new(hl: String, gl: String, state_dir: String) -> Arc<Self> {
        vynz_core::ytfast::set_state_dir(PathBuf::from(state_dir));
        Arc::new(Self {
            inner: vynz_core::innertube::Client::new(&hl, &gl),
            streams: vynz_core::stream_cache::StreamCache::new(),
        })
    }

    /// Video kimliğinin ses adresi (visionOS istemcisi). Süresi dolmamışsa önbellekten döner;
    /// aynı video için eşzamanlı istekler çekirdekte tekilleştirilir.
    pub fn resolve_stream(&self, video_id: String) -> Result<Stream, VynzError> {
        let page = format!("https://music.youtube.com/watch?v={video_id}");
        let r = self
            .streams
            .resolve_with(&video_id, vynz_core::ytfast::now(), || vynz_core::ytfast::resolve_typed(&page))
            .map_err(VynzError::from)?;
        Ok(Stream { url: r.stream, expire: r.expire, content_length: r.content_length, ext: r.ext })
    }

    /// Adres reddedildiyse (ör. HTTP 403/410) aynı IP'ye bağlı tüm önbellek kayıtlarını at;
    /// ziyaretçi kimliğini (`visitorData`) yalnızca sorun IP değişikliği değilse sil.
    pub fn forget_stream(&self, video_id: String) {
        let out = self.streams.forget_stale(&video_id);
        if out.should_forget_visitor {
            vynz_core::ytfast::forget_visitor();
        }
    }

    pub fn search_songs(&self, query: String) -> Result<Vec<Track>, VynzError> {
        self.inner
            .search_songs(&query)
            .map(|v| v.into_iter().map(Track::from).collect())
            .map_err(|detail| VynzError::Failed { detail })
    }

    /// Aramanın en iyi sonucu ve sanatçı, albüm, liste kartları.
    pub fn search_top(&self, query: String) -> Result<SearchTop, VynzError> {
        let card = |c: vynz_core::model::Card| Card { kind: c.kind, key: c.key, title: c.title, sub: c.sub, thumb: c.thumb };
        let (top, cards) = self.inner.search_top(&query).map_err(fail)?;
        let (label, top_card, track) = match top {
            Some(t) => (t.label, t.card.map(card), t.track.map(Track::from)),
            None => (String::new(), None, None),
        };
        Ok(SearchTop { label, card: top_card, track, cards: cards.into_iter().map(card).collect() })
    }

    /// Aramadaki sanatçı, albüm ve liste kartları.
    pub fn search_cards(&self, query: String) -> Result<Vec<Card>, VynzError> {
        self.inner
            .search_cards(&query)
            .map(|v| v.into_iter().map(|c| Card { kind: c.kind, key: c.key, title: c.title, sub: c.sub, thumb: c.thumb }).collect())
            .map_err(fail)
    }

    /// Türe göre süzgeçli arama: "album", "artist" ya da "playlist" kartları.
    pub fn search_kind(&self, query: String, kind: String) -> Result<Vec<Card>, VynzError> {
        self.inner
            .search_kind(&query, &kind)
            .map(|v| v.into_iter().map(|c| Card { kind: c.kind, key: c.key, title: c.title, sub: c.sub, thumb: c.thumb }).collect())
            .map_err(fail)
    }

    /// Yazarken arama önerileri.
    pub fn search_suggestions(&self, input: String) -> Result<Vec<String>, VynzError> {
        self.inner.search_suggestions(&input).map_err(fail)
    }

    pub fn home(&self) -> Result<Feed, VynzError> {
        self.inner.home().map(Feed::from).map_err(fail)
    }

    /// Ana sayfa; başarılıysa raflar `cache` dosyasına da yazılır (açılışta hemen çizmek için).
    pub fn home_cached(&self, cache: String) -> Result<Feed, VynzError> {
        let f = self.inner.home().map_err(fail)?;
        write_cache(&cache, &f.sections);
        Ok(Feed::from(f))
    }

    /// Listeler sayfasının sıralı rafları; başarılıysa `cache` dosyasına da yazılır.
    pub fn charts_cached(&self, country: String, cache: String) -> Result<Vec<Shelf>, VynzError> {
        let v = self.inner.charts(&country).map_err(fail)?;
        write_cache(&cache, &v);
        Ok(v.into_iter().map(Shelf::from).collect())
    }

    /// Listeler sayfasındaki sıralı raflar (ör. popüler sanatçılar); `country` "TR" gibi.
    pub fn charts(&self, country: String) -> Result<Vec<Shelf>, VynzError> {
        self.inner.charts(&country).map(|v| v.into_iter().map(Shelf::from).collect()).map_err(fail)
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

    /// Parçanın sanatçı ve albüm kimlikleri (şarkının kendi kaydından); bulunamayan boş dize.
    pub fn track_links(&self, video_id: String, artist: String) -> Result<TrackLinks, VynzError> {
        let (artist_id, album_id) = self.inner.track_links(&video_id, &artist).map_err(fail)?;
        Ok(TrackLinks { artist_id: artist_id.unwrap_or_default(), album_id: album_id.unwrap_or_default() })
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

    /// YouTube Music beğenileri (LM), tamamı; Beğendiklerim'e katılmak için.
    pub fn liked_music(&self) -> Result<Vec<Track>, VynzError> {
        Ok(self.inner.liked_music().map_err(fail)?.into_iter().map(Track::from).collect())
    }

    /// Hesapta beğen ya da beğeniyi kaldır.
    pub fn rate(&self, video_id: String, like: bool) -> Result<(), VynzError> {
        self.inner.rate(&video_id, like).map_err(fail)
    }

    pub fn radio(&self, video_id: String) -> Result<Vec<Track>, VynzError> {
        self.inner.radio(&video_id).map(|v| v.into_iter().map(Track::from).collect()).map_err(fail)
    }

    /// Dinleme geçmişi ve beğenilerden kişisel ana sayfa karışımlarını üretir ("Senin için karışım"
    /// / "Bugün için karışım" ve "Yeni keşifler"). Radyo istekleri paralel gider; sonuç `cache`
    /// dosyasına da yazılır.
    pub fn personal_mixes(&self, input: PersonalMixesInput) -> Result<Vec<Shelf>, VynzError> {
        let PersonalMixesInput { history_lines, likes, dislikes_tracks, dislikes_artists, fallback_tracks, cache } = input;
        use std::collections::HashSet;
        use vynz_core::recommend::{build_with_blocked, seeds_with_tastes, Profile};
        use vynz_core::sync::Dislikes;

        let profile = Profile::from_lines(
            &history_lines,
            likes.into_iter().map(ytm_info).collect(),
            Dislikes {
                tracks: dislikes_tracks.into_iter().map(ytm_info).collect(),
                artists: dislikes_artists,
            },
            Vec::new(),
        );
        let mut seeds = seeds_with_tastes(&profile, &[]);
        if seeds.is_empty() {
            seeds = fallback_tracks
                .into_iter()
                .map(ytm_info)
                .filter(|t| !profile.is_disliked(t))
                .take(3)
                .map(|t| (t, 0.6))
                .collect();
        }
        // Mobilde ağ gecikmesini kısa tutmak için en fazla 6 tohum paralel istenir.
        seeds.truncate(6);
        if seeds.is_empty() {
            return Ok(Vec::new());
        }
        let radios: HashMap<String, Vec<TrackInfo>> = std::thread::scope(|s| {
            let handles: Vec<_> = seeds
                .iter()
                .map(|(seed, _)| {
                    let key = seed.key();
                    let id = seed.id.clone();
                    let client = &self.inner;
                    s.spawn(move || (key, client.radio(&id)))
                })
                .collect();
            let mut map = HashMap::new();
            for h in handles {
                if let Ok((key, Ok(list))) = h.join() {
                    map.insert(key, list);
                }
            }
            map
        });
        let sections = build_with_blocked(&profile, &seeds, &radios, &HashSet::new());
        let mut picked: Vec<Section> = Vec::new();
        if let Some(m) = sections.iter().find(|s| s.title.ends_with("için karışım") && !s.items.is_empty()) {
            picked.push(m.clone());
        }
        if let Some(d) = sections.iter().find(|s| s.title == "Yeni keşifler" && !s.items.is_empty()) {
            picked.push(d.clone());
        }
        if !cache.is_empty() && !picked.is_empty() {
            write_cache(&cache, &picked);
        }
        Ok(picked.into_iter().map(Shelf::from).collect())
    }
}

/// Kelimenin söylendiği aralık (saniye).
#[derive(uniffi::Record)]
pub struct WordSpan {
    pub t: f32,
    pub end: f32,
}

/// Zamanlı söz satırı (saniye).
#[derive(uniffi::Record)]
pub struct LyricLine {
    pub t: f32,
    pub end: f32,
    pub text: String,
    /// Kelime aralıkları (sayısı boşlukla ayrılmış kelime sayısı). Kaynak kelime zamanı
    /// vermiyorsa satır süresine hece ağırlığıyla bölünmüş tahmin (masaüstüyle aynı).
    pub words: Vec<WordSpan>,
    /// `words` gerçek kelime zamanı mı (tahmin değil).
    pub timed_words: bool,
}

#[derive(uniffi::Record)]
pub struct Lyrics {
    /// Satırlar zamanlı mı; değilse `t` ve `end` 0.
    pub synced: bool,
    /// Kaynağın adı ("Unison", "LRCLIB").
    pub source: String,
    pub lines: Vec<LyricLine>,
    /// Unison sözlerinde zorunlu atıf (yoksa null).
    pub credit: Option<LyricsCredit>,
}

/// Unison atfı: "Lyrics from Unison", gönderen kişi ve bağlantılar.
#[derive(uniffi::Record)]
pub struct LyricsCredit {
    pub user: String,
    pub song_url: String,
    pub user_url: String,
}

/// Ortak söz çözümleme sonucu (söz yok ≠ bağlantı hatası).
#[derive(uniffi::Enum)]
pub enum LyricsOutcome {
    Found { lyrics: Lyrics },
    Instrumental,
    NotFound,
    NetworkError { detail: String },
}

fn core_to_ffi_lyrics(l: vynz_core::lyrics::Lyrics) -> Lyrics {
    Lyrics {
        synced: l.synced,
        source: l.source,
        credit: l.credit.map(|c| LyricsCredit { user: c.user, song_url: c.song_url, user_url: c.user_url }),
        lines: l
            .lines
            .into_iter()
            .map(|x| {
                let words = if l.synced {
                    vynz_core::lyrics::word_spans(&x).into_iter().map(|(t, end)| WordSpan { t, end }).collect()
                } else {
                    Vec::new()
                };
                LyricLine { timed_words: !x.words.is_empty(), t: x.t, end: x.end, text: x.text, words }
            })
            .collect(),
    }
}

/// Ortak paralel söz çözümleyici (`cache_dir`: `cacheDir/lyrics`, boşsa önbelleksiz).
#[uniffi::export]
pub fn resolve_lyrics(track: Track, agent: String, cache_dir: String) -> LyricsOutcome {
    let t = ytm_info(track);
    let dir = (!cache_dir.is_empty()).then(|| std::path::PathBuf::from(&cache_dir));
    let opts = vynz_core::lyrics::FetchOptions::new(&agent, dir.as_deref());
    match vynz_core::lyrics::resolve(&t, &opts, None) {
        vynz_core::lyrics::FetchOutcome::Found(l) => LyricsOutcome::Found { lyrics: core_to_ffi_lyrics(l) },
        vynz_core::lyrics::FetchOutcome::Instrumental => LyricsOutcome::Instrumental,
        vynz_core::lyrics::FetchOutcome::NotFound => LyricsOutcome::NotFound,
        vynz_core::lyrics::FetchOutcome::TransientError(detail) => LyricsOutcome::NetworkError { detail },
    }
}

/// Açılışta arka planda süresi dolmuş söz önbelleğini temizler.
#[uniffi::export]
pub fn prune_lyrics_cache(cache_dir: String) {
    if !cache_dir.is_empty() {
        vynz_core::lyrics::prune_cache(std::path::Path::new(&cache_dir));
    }
}

/// Kullanıcı "Yeniden dene" dediğinde ilgili parçanın disk önbelleğini siler.
#[uniffi::export]
pub fn clear_lyrics_cache_entry(track: Track, cache_dir: String) {
    if !cache_dir.is_empty() {
        vynz_core::lyrics::clear_cache_entry(std::path::Path::new(&cache_dir), &ytm_info(track));
    }
}

/// Şarkının sözleri (eski uyumluluk).
#[uniffi::export]
pub fn lyrics(track: Track, agent: String, cache_dir: String) -> Result<Lyrics, VynzError> {
    match resolve_lyrics(track, agent, cache_dir) {
        LyricsOutcome::Found { lyrics } => Ok(lyrics),
        LyricsOutcome::Instrumental => Err(fail("enstrümantal".into())),
        LyricsOutcome::NotFound => Err(fail("söz bulunamadı".into())),
        LyricsOutcome::NetworkError { detail } => Err(VynzError::Transient { detail }),
    }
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

#[derive(uniffi::Record)]
pub struct CloudSync {
    /// Birleşmiş beğeniler (yalnız YouTube Music); yerel kayıt bununla değiştirilir.
    pub likes: Vec<Track>,
    /// Beğenilerin bir sonraki ortak tabanı.
    pub likes_base: Vec<String>,
    /// Birleşmiş beğenilmeyen şarkılar (yalnız YouTube Music).
    pub dislikes_tracks: Vec<Track>,
    /// Birleşmiş beğenilmeyen sanatçılar.
    pub dislikes_artists: Vec<String>,
    /// Beğenilmeyen şarkıların bir sonraki ortak tabanı.
    pub dislikes_base_tracks: Vec<String>,
    /// Beğenilmeyen sanatçıların bir sonraki ortak tabanı.
    pub dislikes_base_artists: Vec<String>,
    /// Birleşmiş listeler, masaüstü library.json biçiminde (JSON dizi). Telefonda çalınamayan
    /// şarkılar da içinde durur; yerel kayıt bununla değiştirilir.
    pub library: String,
    /// Listelerin bir sonraki ortak tabanı (JSON nesne).
    pub library_base: String,
    /// Birleşmiş söz zamanlama kaymaları (`TrackInfo::key` → saniye).
    pub lyric_offsets: HashMap<String, f32>,
    /// Söz kaymalarının bir sonraki ortak tabanı.
    pub lyric_offsets_base: HashMap<String, f32>,
    /// Liste kapakları: dosya adı → base64 JPEG/PNG (masaüstü playlist-covers).
    pub covers: HashMap<String, String>,
    pub has_backup: bool,
    /// Yükleme sıklık sınırına takıldıysa saniye.
    pub retry_after: Option<u64>,
    /// Birleşmiş dinleme geçmişi: masaüstü history.jsonl satırları, eskiden yeniye.
    pub history: Vec<String>,
    /// Bütün cihazların aylık özetleri (JSON: cihaz → ay → özet).
    pub stats: String,
}

#[derive(uniffi::Record)]
pub struct CloudStatus {
    pub has_backup: bool,
    pub max_bytes: u64,
    pub days_left: u32,
}

/// Veri tasarrufu: açıkken düşük bit hızlı ses akışı seçilir.
#[uniffi::export]
pub fn set_data_saver(on: bool) {
    vynz_core::ytfast::set_data_saver(on);
}

/// Ana sayfa "Hızlı seçimler" şarkı listesi (en çok 16 şarkı): son dinlenenler + kişisel
/// öneriler + ana sayfa rafları (masaüstündeki "Hızlı erişim" ile aynı çekirdek mantığı).
// arm64'te JNA, yazmaçlara sığmayan çok sayıda yapı (RustBuffer) argümanını bozuk geçiriyor
// (yığın bozulması, rastgele çökme). Bu yüzden çok argümanlı çağrılar tek bir kayıt alır.
#[derive(uniffi::Record)]
pub struct QuickPicksInput {
    pub history_lines: Vec<String>,
    pub likes: Vec<Track>,
    pub dislikes_tracks: Vec<Track>,
    pub dislikes_artists: Vec<String>,
    pub personal: Vec<Shelf>,
    pub fallback: Vec<Shelf>,
    /// Önceki ızgara (JSON); yoksa ya da okunamazsa yeniden kurulur.
    pub snapshot: Option<String>,
    pub count: u32,
}

#[derive(uniffi::Record)]
pub struct QuickPickItem {
    pub track: Track,
    /// Hiç dinlenmemiş keşif şarkısı ("yeni" rozeti).
    pub fresh: bool,
}

#[derive(uniffi::Record)]
pub struct QuickPicks {
    pub picks: Vec<QuickPickItem>,
    /// Saklanacak ızgara (JSON).
    pub snapshot: String,
}

/// Hızlı erişim ızgarası (kurallar core/src/quick.rs); kutular QUICK_REFRESH_HOURS boyunca yerinde kalır.
#[uniffi::export]
pub fn quick_picks(input: QuickPicksInput) -> QuickPicks {
    let QuickPicksInput { history_lines, likes, dislikes_tracks, dislikes_artists, personal, fallback, snapshot, count } = input;
    use vynz_core::quick::{refresh_quick, QuickSnapshot};
    use vynz_core::recommend::{now_unix, Profile};
    use vynz_core::sync::Dislikes;

    let profile = Profile::from_lines(
        &history_lines,
        likes.into_iter().map(ytm_info).collect(),
        Dislikes {
            tracks: dislikes_tracks.into_iter().map(ytm_info).collect(),
            artists: dislikes_artists,
        },
        Vec::new(),
    );
    let to_sec = |s: Shelf| Section {
        title: s.title,
        items: s.tracks.into_iter().map(ytm_info).collect(),
        ..Default::default()
    };
    let personal_secs: Vec<Section> = personal.into_iter().map(to_sec).collect();
    let fallback_secs: Vec<Section> = fallback.into_iter().map(to_sec).collect();
    let old = snapshot.and_then(|j| serde_json::from_str::<QuickSnapshot>(&j).ok());
    let snap = refresh_quick(old, &profile, &personal_secs, &fallback_secs, count as usize, now_unix());
    QuickPicks {
        snapshot: serde_json::to_string(&snap).unwrap_or_default(),
        picks: snap.picks.into_iter().map(|q| QuickPickItem { track: Track::from(q.track), fresh: q.fresh }).collect(),
    }
}

/// Test amaçlı bulut API taban adresini değiştirir (yalnız debug derlemesinde çağrılır).
#[uniffi::export]
pub fn cloud_set_api_base(url: Option<String>) {
    vynz_core::sync::set_api_base(url);
}

#[uniffi::export]
pub fn cloud_login_url(provider: String, nonce: String) -> String {
    vynz_core::sync::login_url(&provider, &nonce)
}

#[uniffi::export]
pub fn cloud_status(token: String) -> Result<CloudStatus, VynzError> {
    let s = vynz_core::sync::check_me(&token).map_err(fail)?;
    Ok(CloudStatus { has_backup: s.has_backup, max_bytes: s.max_bytes as u64, days_left: s.days_left })
}

/// Beğenileri, beğenmemeleri ve listeleri bulutla iki yönlü eşitler. Bulutta telefonda
/// çalınamayan (YouTube Music dışı) beğeniler ve beğenmemeler korunur: telefonda hiç
/// silinmemiş sayılır.
// arm64'te JNA, yazmaçlara sığmayan çok sayıda yapı (RustBuffer) argümanını bozuk geçiriyor
// (yığın bozulması, rastgele çökme). Bu yüzden çok argümanlı çağrılar tek bir kayıt alır.
#[derive(uniffi::Record)]
pub struct CloudSyncInput {
    pub token: String,
    pub likes_base: Vec<String>,
    pub likes: Vec<Track>,
    pub dislikes_base_tracks: Vec<String>,
    pub dislikes_base_artists: Vec<String>,
    pub dislikes_tracks: Vec<Track>,
    pub dislikes_artists: Vec<String>,
    pub library: String,
    pub library_base: String,
    pub lyric_offsets_base: HashMap<String, f32>,
    pub lyric_offsets: HashMap<String, f32>,
    pub history: Vec<String>,
    pub device: String,
    pub utc_offset: i64,
    pub history_max: u32,
}

#[uniffi::export]
pub fn cloud_sync(input: CloudSyncInput) -> Result<CloudSync, VynzError> {
    let CloudSyncInput { token, likes_base, likes, dislikes_base_tracks, dislikes_base_artists, dislikes_tracks, dislikes_artists, library, library_base, lyric_offsets_base, lyric_offsets, history, device, utc_offset, history_max } = input;
    use vynz_core::model::Source;
    use vynz_core::sync as s;
    let local_lib: Vec<s::Playlist> = if library.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(&library).map_err(|e| fail(format!("yerel listeler okunamadı: {e}")))?
    };
    // Aynı adlı listeler bulutta birbirinin üzerine yazılmasın (masaüstüyle aynı kural); sonuç
    // listeleri telefondakilerin yerine yazıldığından yeni adlar telefona da geçer.
    let mut local_lib = local_lib;
    s::unique_names(&mut local_lib);
    let lib_base: s::LibraryBase = serde_json::from_str(&library_base).unwrap_or_default();
    let remote = s::download(&token).map_err(fail)?;
    let mut local: Vec<TrackInfo> = likes.into_iter().map(ytm_info).collect();
    let mut local_dis_tracks: Vec<TrackInfo> = dislikes_tracks.into_iter().map(ytm_info).collect();
    if let Some(b) = &remote {
        local.extend(s::bundle_likes(b).into_iter().filter(|t| t.source != Source::Ytm));
        local_dis_tracks.extend(s::bundle_dislikes(b).tracks.into_iter().filter(|t| t.source != Source::Ytm));
    }
    let local_dislikes = s::Dislikes { tracks: local_dis_tracks, artists: dislikes_artists };
    let dislikes_base = s::DislikesBase { tracks: dislikes_base_tracks, artists: dislikes_base_artists };
    // Bu cihazın aylık özeti yalnız kendi satırlarından (`device` alanı) çıkar.
    let mut own = vynz_core::listens::StatsMonthly::new();
    let months = vynz_core::listens::monthly_from_history(&history, &device, utc_offset);
    if !months.is_empty() {
        own.insert(device.clone(), months);
    }
    let r = s::sync_device(
        &token,
        &likes_base,
        &local,
        &dislikes_base,
        &local_dislikes,
        &lib_base,
        &local_lib,
        &lyric_offsets_base,
        &lyric_offsets,
        &history,
        &own,
        history_max as usize,
        remote,
    )
    .map_err(fail)?;
    let covers = r
        .bundle
        .as_ref()
        .map(|b| {
            let used: std::collections::HashSet<&str> = r.library.iter().map(|p| p.image.as_str()).collect();
            b.playlist_covers.iter().filter(|(k, _)| used.contains(k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
        })
        .unwrap_or_default();
    Ok(CloudSync {
        likes: r.likes.into_iter().filter(|t| t.source == Source::Ytm).map(Track::from).collect(),
        likes_base: r.likes_base,
        dislikes_tracks: r.dislikes.tracks.into_iter().filter(|t| t.source == Source::Ytm).map(Track::from).collect(),
        dislikes_artists: r.dislikes.artists,
        dislikes_base_tracks: r.dislikes_base.tracks,
        dislikes_base_artists: r.dislikes_base.artists,
        library: serde_json::to_string(&r.library).map_err(|e| fail(e.to_string()))?,
        library_base: serde_json::to_string(&r.library_base).map_err(|e| fail(e.to_string()))?,
        lyric_offsets: r.lyric_offsets,
        lyric_offsets_base: r.lyric_offsets_base,
        covers,
        has_backup: r.bundle.is_some(),
        retry_after: r.retry_after,
        history: r.history,
        stats: serde_json::to_string(&r.stats).map_err(|e| fail(e.to_string()))?,
    })
}

#[derive(uniffi::Record)]
pub struct CloudReconcileInput {
    pub snap_likes: Vec<Track>,
    pub snap_dislikes_tracks: Vec<Track>,
    pub snap_dislikes_artists: Vec<String>,
    pub snap_library: String,
    pub snap_lyric_offsets: HashMap<String, f32>,
    pub cur_likes: Vec<Track>,
    pub cur_dislikes_tracks: Vec<Track>,
    pub cur_dislikes_artists: Vec<String>,
    pub cur_library: String,
    pub cur_lyric_offsets: HashMap<String, f32>,
    pub cur_history: Vec<String>,
    pub synced_likes: Vec<Track>,
    pub synced_dislikes_tracks: Vec<Track>,
    pub synced_dislikes_artists: Vec<String>,
    pub synced_library: String,
    pub synced_lyric_offsets: HashMap<String, f32>,
    pub synced_history: Vec<String>,
    pub history_max: u32,
}

#[derive(uniffi::Record)]
pub struct CloudReconciled {
    pub likes: Vec<Track>,
    pub dislikes_tracks: Vec<Track>,
    pub dislikes_artists: Vec<String>,
    pub library: String,
    pub lyric_offsets: HashMap<String, f32>,
    pub history: Vec<String>,
    /// Eşitleme sürerken yerelde yeni değişiklik olduysa true (bir sonraki yüklemeyi tetiklemek için).
    pub local_changed: bool,
}

/// Eşitleme yanıtı geldikten sonra, istek sürerken yapılan yerel değişiklikleri koruyan
/// ikinci 3 yönlü birleştirme (taban = istek öncesi anlık kopya).
#[uniffi::export]
pub fn cloud_reconcile(input: CloudReconcileInput) -> Result<CloudReconciled, VynzError> {
    use vynz_core::model::Source;
    use vynz_core::sync as s;
    let parse_lib = |raw: &str| -> Result<Vec<s::Playlist>, VynzError> {
        let mut v: Vec<s::Playlist> = if raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(raw).map_err(|e| fail(format!("listeler okunamadı: {e}")))?
        };
        s::unique_names(&mut v);
        Ok(v)
    };
    let snap_likes: Vec<TrackInfo> = input.snap_likes.into_iter().map(ytm_info).collect();
    let snap_dislikes = s::Dislikes {
        tracks: input.snap_dislikes_tracks.into_iter().map(ytm_info).collect(),
        artists: input.snap_dislikes_artists,
    };
    let snap_lib = parse_lib(&input.snap_library)?;
    let snap = s::LocalSnapshot::from_data(&snap_likes, &snap_dislikes, &snap_lib, &input.snap_lyric_offsets);

    let current = s::LocalData {
        likes: input.cur_likes.into_iter().map(ytm_info).collect(),
        dislikes: s::Dislikes {
            tracks: input.cur_dislikes_tracks.into_iter().map(ytm_info).collect(),
            artists: input.cur_dislikes_artists,
        },
        library: parse_lib(&input.cur_library)?,
        lyric_offsets: input.cur_lyric_offsets,
        history: input.cur_history,
    };
    let synced = s::LocalData {
        likes: input.synced_likes.into_iter().map(ytm_info).collect(),
        dislikes: s::Dislikes {
            tracks: input.synced_dislikes_tracks.into_iter().map(ytm_info).collect(),
            artists: input.synced_dislikes_artists,
        },
        library: parse_lib(&input.synced_library)?,
        lyric_offsets: input.synced_lyric_offsets,
        history: input.synced_history,
    };

    let merged = s::reconcile_synced(&snap, &current, &synced, input.history_max as usize);
    let likes_changed = merged.likes.iter().map(TrackInfo::key).ne(synced.likes.iter().map(TrackInfo::key));
    let dislikes_changed = merged.dislikes.base() != synced.dislikes.base();
    let lib_changed = serde_json::to_value(&merged.library).ok() != serde_json::to_value(&synced.library).ok();
    let offsets_changed = !s::lyric_offsets_eq(&merged.lyric_offsets, &synced.lyric_offsets);
    let history_changed = merged.history != synced.history;
    let local_changed = likes_changed || dislikes_changed || lib_changed || offsets_changed || history_changed;

    Ok(CloudReconciled {
        likes: merged.likes.into_iter().filter(|t| t.source == Source::Ytm).map(Track::from).collect(),
        dislikes_tracks: merged.dislikes.tracks.into_iter().filter(|t| t.source == Source::Ytm).map(Track::from).collect(),
        dislikes_artists: merged.dislikes.artists,
        library: serde_json::to_string(&merged.library).map_err(|e| fail(e.to_string()))?,
        lyric_offsets: merged.lyric_offsets,
        history: merged.history,
        local_changed,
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
