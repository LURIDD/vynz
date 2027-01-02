#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// vynz: çok kaynaklı müzik çalar.
// Oynatma yolu (hızlıdan yavaşa):
//   1. Disk önbelleği (daha önce sonuna kadar dinlenmiş parça)   ~0.3 sn
//   2. Önceden çözülmüş akış adresi                               ~1.2 sn
//   3. Çözücü yardımcısı ("şimdi" önceliği)                       ~3-5 sn
//   4. Yedek: mpv'nin yt-dlp kancası                              ~8-10 sn

#[macro_use]
mod i18n;
mod ambience;
mod flow;
mod art;
mod cache;
mod discord;
mod downloads;
mod fetcher;
mod history;
mod import;
mod library;
mod lyrics;
mod measure;
mod model;
mod mpris;
mod paths;
mod player;
mod quote_card;
mod recommend;
mod resolve;
mod runtime;
mod secrets;
mod settings;
mod share;
mod single;
mod sources;
mod stats;
mod sync;
mod tray;
mod updater;
mod viz;
mod winaccent;
mod ytfast;
mod ytweb;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use slint::{Color, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel, Weak};

use model::{Card, Section, Source, TrackInfo};
use vynz_core::listfind::ListQuery;
use player::{Cmd, Ev, Player};
use resolve::{Prio, Resolver};
use settings::Settings;
use sources::{soundcloud::SoundCloud, ytm::Ytm, Provider};

slint::include_modules!();

const NEUTRAL: Color = Color::from_rgb_u8(0xE4, 0xE6, 0xEB);
const HOVER_DELAY: Duration = Duration::from_millis(450);
/// Kuyrukta önceden çözülecek parça sayısı.
const PREFETCH_AHEAD: usize = 2;

struct State {
    providers: Vec<Arc<dyn Provider>>,
    player: Player,
    resolver: Resolver,
    settings: Settings,
    art_tx: mpsc::Sender<(String, String)>,
    /// Açık sayfanın kapakları: arka plan kuyruğunun önüne geçer
    art_hot: mpsc::Sender<(String, String)>,
    shelves: Vec<Section>,
    results: Vec<TrackInfo>,
    queue: Vec<TrackInfo>,
    index: Option<usize>,
    /// mpv listesine sıradaki olarak eklenen kuyruk indeksi.
    appended: Option<usize>,
    fetcher: fetcher::Fetcher,
    /// İndirilenler (kalıcı, çevrimdışı) ve süren indirmeler (anahtar -> 0..1)
    dl_list: Vec<TrackInfo>,
    dl_pending: Vec<(TrackInfo, f32)>,
    /// Sıra boşalınca tek bildirimde özetlenir: inenlerin adı, başarısız olanlar.
    dl_ok: Vec<String>,
    dl_failed: Vec<TrackInfo>,
    downloader: downloads::Downloader,
    /// Çalan parça önbelleğe alma sırasına kondu mu (play_seq ile).
    cache_queued: u64,
    play_seq: u64,
    /// Çalan parça mpv'ye yüklendi mi? Sıradaki ancak bundan sonra eklenir;
    /// yoksa eski parçanın arkasına eklenip yeni yüklemede silinirdi.
    loaded: bool,
    fallback_tried: bool,
    /// Art arda açılamayan şarkı sayısı; çalma ilerleyince sıfırlanır.
    fail_streak: u32,
    /// Bu parça için önbellek adresi atılıp yeniden çözüldü (bir kez)
    refreshed: bool,
    search_seq: u64,
    /// Bu sorgu için süzgeçli araması yapılmış sekmeler (2 albüm, 3 sanatçı, 4 liste).
    search_kinds_done: std::collections::HashSet<i32>,
    /// Açık albümün sanatçısı (ad, kanal kimliği; kimlik yoksa adla aranır).
    coll_artist: Option<(String, String)>,
    /// Takip edilen sanatçılar (follows.json) ve Kitaplık'ta şu an görünenler (aramaya göre).
    follows: Vec<Card>,
    lib_artists: Vec<Card>,
    requested: HashSet<String>,
    toast_timer: Timer,
    /// Son yıkıcı işlemin tersi; bildirim görünür kaldıkça "Geri al" ile uygulanır.
    undo: Option<Undo>,
    hover_timer: Timer,
    metered: Arc<AtomicBool>,
    on_battery: Arc<AtomicBool>,
    imported: Option<import::Fetched>,
    import_origin: String,
    playlists: Vec<library::Playlist>,
    current_pl: Option<usize>,
    /// Liste içi filtre aktifken ekrandaki satır -> gerçek playlist.tracks indeksi
    pl_visible: Vec<usize>,
    pl_filter: String,
    /// Beğendiklerim ve İndirilenler'deki arama ve ekrandaki satır -> gerçek sıra eşlemeleri.
    list_filter: String,
    liked_visible: Vec<usize>,
    dl_visible: Vec<usize>,
    /// Söz önbelleği (oturum içi): bağlantı hatası buraya yazılmaz.
    lyrics: HashMap<String, LyricsEntry>,
    lyr_pending: HashSet<String>,
    /// Bağlantı hatası alan çalan şarkının anahtarı ve otomatik yeniden deneme sayacı.
    lyr_error: Option<String>,
    lyr_retry_attempt: u8,
    lyr_retry_timer: Timer,
    lyr_line: Option<usize>,
    lyr_spoken: usize,
    /// Son yazılan dolum bölümü: (kelime, hedef‰, duraklatılmış mı)
    lyr_seg: Option<(usize, i32, bool)>,
    /// Sözlerde kullanılan son konum: ses saatinin küçük geri sıçramaları dolumu geri sarmasın.
    lyr_hi: f32,
    /// Etkin satır yeniden kurulsun (yeni söz, genişlik değişti)
    lyr_force: bool,
    /// Şarkıya özel söz kaydırma (sn).
    lyr_offsets: HashMap<String, f32>,
    history: history::History,
    /// Çalan parçanın dinlenme sayacı: (parça, dinlenen sn, son konum)
    listen: Option<(TrackInfo, f32, f32)>,
    /// Sayılan dinlemenin nereden başladığı (geçmişe `src` olarak yazılır)
    listen_src: String,
    /// Kuyruğun kaynağı ("mix", "search", "playlist"…) ve ondan ayrılan şarkılar (radyo, elle eklenen)
    queue_src: String,
    track_src: HashMap<String, String>,
    /// Karıştırma açıkken kuyruğun özgün sırası
    shuffle_orig: Option<Vec<TrackInfo>>,
    /// 0 kapalı, 1 tüm liste, 2 tek şarkı
    repeat: i32,
    radio_busy: bool,
    /// Çalınamayan (yaş doğrulamalı) şarkıyı, kuyruk radyoyla uzayınca atla: o anki play_seq.
    skip_seq: Option<u64>,
    /// Sağ tık menüsünün hedefi
    menu: Option<TrackInfo>,
    /// Sanatçı seçim menüsü: (adlar, şarkının videoId'si)
    artist_pick: (Vec<String>, String),
    /// Kurulmakta olan güncelleme (yeniden dene / atla için)
    pending_update: Option<updater::Update>,
    sync_status: Option<sync::AccountStatus>,
    /// Kişisel karışım ve keşif listesi (ana sayfadaki vitrin kartları)
    mix: Vec<TrackInfo>,
    discover: Vec<TrackInfo>,
    /// Aktarılan YTM beğenileri: Beğendiklerim ile birleştirme sorusunun yanıtını bekler
    /// Açık koleksiyon (liste/albüm/sanatçı): başlık, kart, şarkılar
    coll: Option<(Card, Vec<TrackInfo>)>,
    /// Açık sanatçı sayfası: kart, popüler şarkılar, raflar
    artist: Option<(Card, Vec<TrackInfo>, Vec<Section>)>,
    /// Yüklenmesi beklenen afişin anahtarı
    banner_key: String,
    /// Açık koleksiyonun kapak anahtarı (geç gelen kapak başka sayfaya yazılmasın).
    coll_cover_key: String,
    /// Ruh hâli sayfasındaki listeler
    browse: Vec<Card>,
    /// Son ana sayfa verisi (kayıtlı listeler değişince yeniden dizmek için)
    home: HomeData,
    /// Canlı spektrum (yalnız profil ekranında, çalarken)
    viz: Option<viz::Viz>,
    /// Profildeki en çok dinlenen şarkılar
    prof_tracks: Vec<TrackInfo>,
    /// Seçilen dosyadaki listeler (birden çoksa kullanıcı seçer)
    file_lists: Vec<import::FileList>,
    mpris: mpris::Mpris,
    /// Atlama sonrası ilk konumda MPRIS'e "Seeked" bildirilecek
    seek_pending: bool,
    /// Son konum bilgisi ve geldiği an: sözlerde ara konum hesabı için
    last_pos: (f32, std::time::Instant),
    /// Sayfa geçmişi (geri düğmesi)
    nav: Vec<String>,
    /// Üst sayfa yığını (en çok 2: ruh hâli → liste)
    sheets: Vec<String>,
    /// Gelen koleksiyon yanıtı hâlâ açık sayfaya mı ait
    coll_gen: u64,
    nav_skip: bool,
    /// Arama: en iyi sonuç, bölümler, yazarken gecikme
    top: Option<Top>,
    search_shelves: Vec<Section>,
    search_timer: Timer,
    /// Söz çevirileri: (şarkı, hedef dil) -> (kaynak dil, satırlar); None = alınamadı
    translations: HashMap<(String, i32), Option<(String, Vec<String>)>>,
    tr_pending: HashSet<(String, i32)>,
    /// Bekçi: yüklenen parça ne zaman yüklendi, ilerledi mi
    load_at: Option<std::time::Instant>,
    progressed: bool,
    watchdog: Timer,
    /// Atlama hedefi: mpv'den gelen eski konumlar kısa süre yok sayılır (görsel sıçrama olmasın)
    seek_guard: Option<(f32, std::time::Instant)>,
    /// Kaldığın yerden: yüklenecek parçanın başlangıç saniyesi
    pending_start: f64,
    /// Açılışta geri yüklenen oturum: oynat'a basınca bu konumdan başlar
    resume_pos: Option<f64>,
    /// resume_pos hangi parçaya ait: başka parça açılınca o konum ona uygulanmasın
    resume_key: Option<String>,
    last_session_save: std::time::Instant,
    /// Zevkler ekranı taslak durumu ve tür -> örnek şarkılar önbelleği
    taste_cache: HashMap<String, Vec<TrackInfo>>,
    taste_samples: Vec<TrackInfo>,
    taste_draft_genres: Vec<String>,
    taste_draft_blocked: Vec<String>,
    taste_draft_tracks: Vec<TrackInfo>,
    /// Ortam zemini sürekli zamanlayıcısı (33 ms, yalnız gerekince çalışır)
    amb_timer: Timer,
    amb_running: bool,
}

/// Arama "En iyi sonuç"u: çalınabilir şarkı ya da açılabilir kart.
#[derive(Clone)]
enum Top {
    Song(TrackInfo),
    Card(Card),
}

/// Ana sayfanın ham parçaları; ~/.cache/vynz/home.json içinde saklanır.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct HomeData {
    personal: Vec<Section>,
    external: Vec<Section>,
    explore: Vec<Section>,
}

/// VYNZ_DEBUG=1 ile zaman damgalı olay günlüğü (stderr): hız ölçümü için.
/// Kayıt dosyası: veri klasörü/logs/<ad>. Açılışta 1 MB'ı aşmışsa .1 yedeğine döner.
/// Windows'ta konsol olmadığından sorun bildiren kullanıcıdan istenecek tek kaynak budur.
pub(crate) fn log_file(name: &str) -> Option<std::fs::File> {
    let dir = paths::data_dir().join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    let p = dir.join(name);
    if std::fs::metadata(&p).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&p, dir.join(format!("{name}.1")));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(p).ok()
}

pub(crate) fn dbg(msg: &str) {
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    static ON: OnceLock<bool> = OnceLock::new();
    static FILE: OnceLock<Option<Mutex<(std::fs::File, u64)>>> = OnceLock::new();
    let t = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
    if *ON.get_or_init(|| std::env::var_os("VYNZ_DEBUG").is_some()) {
        eprintln!("[{t:8.3}] {msg}");
    }
    let file = FILE.get_or_init(|| {
        let mut f = log_file("vynz.log")?;
        let _ = writeln!(f, "---- Vynz {} ({}) ----", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
        Some(Mutex::new((f, 0)))
    });
    if let Some(m) = file {
        if let Ok(mut g) = m.lock() {
            // oturum içinde en çok ~5 MB
            if g.1 < 5_000_000 {
                let line = format!("[{t:8.3}] {msg}\n");
                g.1 += line.len() as u64;
                let _ = g.0.write_all(line.as_bytes());
            }
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static ARTS: RefCell<HashMap<String, (Image, Color)>> = RefCell::new(HashMap::new());
    static ART_ORDER: RefCell<VecDeque<String>> = RefCell::new(VecDeque::new());
    static BANNER_ORDER: RefCell<VecDeque<String>> = RefCell::new(VecDeque::new());
    /// Söz ekranı ve arka plan zemini: önceden bulanıklaştırılmış kapaklar.
    static BLURS: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
    /// Sıvı katman ve hale için radyal eriyen ikinci bulanık kapaklar.
    static BLUR2S: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
    /// Kapak anahtarı → ortam zemini renkleri (küçük; kapak temizliğinde silinir)
    static PALETTES: RefCell<HashMap<String, [Color; 3]>> = RefCell::new(HashMap::new());
    /// Kapak anahtarı → vurgu rengi (küçük; ARTS'tan düşen kapaklar ve sıradaki şarkı için).
    static ACCENTS: RefCell<HashMap<String, Color>> = RefCell::new(HashMap::new());
    static BLUR_ORDER: RefCell<VecDeque<String>> = RefCell::new(VecDeque::new());
    static BLUR2_ORDER: RefCell<VecDeque<String>> = RefCell::new(VecDeque::new());
    /// Yalnız çalan ve sıradaki şarkı için büyük kapaklar (kahraman, söz çekmecesi).
    static BIGS: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
    /// Listelere özel kapaklar (dosya adı -> görüntü, vurgu); liste sayısı kadar, ~400 KB/adet.
    static PL_COVERS: RefCell<HashMap<String, (Image, Color)>> = RefCell::new(HashMap::new());
    static BIG_ORDER: RefCell<VecDeque<String>> = RefCell::new(VecDeque::new());
    /// Raf grubu (0=ana sayfa, 1=arama, 2=sanatçı) ve raf sırası → etkin yatay sayfa.
    static SHELF_PAGES: RefCell<HashMap<(i32, usize), usize>> = RefCell::new(HashMap::new());
    /// Şu an görünür/yakın pencerede bulunan kapak anahtarları (apply_art yalnız bunları modele yazar).
    static ACTIVE_ART_KEYS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Kaydırma sırasında görünür kapak penceresini kısa aralıkla yeniler.
    static ART_SYNC_TIMER: RefCell<Timer> = RefCell::new(Timer::default());
    /// Toplu kapak yüklemesi/bırakması bitince glibc yığınını sisteme geri verir.
    static ART_TRIM_TIMER: RefCell<Timer> = RefCell::new(Timer::default());
    /// Son yığın temizliğinden beri işlenen/bırakılan kapak sayısı.
    static ART_DIRTY_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Kapak havuzunda yürüyen istek sayısı (0'a düşünce toplu yükleme bitmiştir).
static ART_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Sıcak küçük kapak önbelleği (yalnız ekrandan yeni çıkanların hızlı dönüşü için).
const MAX_ARTS_RAM: usize = 128;
const MAX_BANNERS_RAM: usize = 1;
const MAX_BLURS_RAM: usize = 6;
const MAX_BIGS_RAM: usize = 6;

fn remember_accent(key: String, color: Color) {
    ACCENTS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 512 && !m.contains_key(&key) {
            m.clear();
        }
        m.insert(key, color);
    });
}

fn cache_art_lru(key: String, img: Image, color: Color) {
    let is_banner = key.starts_with("W|");
    let evicted = ARTS.with(|m| {
        let mut map = m.borrow_mut();
        let existed = map.insert(key.clone(), (img, color)).is_some();
        let order_cell = if is_banner { &BANNER_ORDER } else { &ART_ORDER };
        let cap = if is_banner { MAX_BANNERS_RAM } else { MAX_ARTS_RAM };
        order_cell.with(|o| {
            let mut q = o.borrow_mut();
            if existed {
                q.retain(|k| k != &key);
            }
            q.push_back(key);
            let mut out = Vec::new();
            while q.len() > cap {
                if let Some(old) = q.pop_front() {
                    map.remove(&old);
                    out.push(old);
                }
            }
            out
        })
    });
    if !evicted.is_empty() {
        with_state(|st| {
            for k in evicted {
                st.requested.remove(&k);
            }
        });
    }
}

fn cache_blur_lru(key: String, img: Image) {
    BLURS.with(|m| {
        let mut map = m.borrow_mut();
        let existed = map.insert(key.clone(), img).is_some();
        BLUR_ORDER.with(|o| {
            let mut q = o.borrow_mut();
            if existed {
                q.retain(|k| k != &key);
            }
            q.push_back(key);
            while q.len() > MAX_BLURS_RAM {
                if let Some(old) = q.pop_front() {
                    map.remove(&old);
                }
            }
        });
    });
}

fn cache_blur2_lru(key: String, img: Image) {
    BLUR2S.with(|m| {
        let mut map = m.borrow_mut();
        let existed = map.insert(key.clone(), img).is_some();
        BLUR2_ORDER.with(|o| {
            let mut q = o.borrow_mut();
            if existed {
                q.retain(|k| k != &key);
            }
            q.push_back(key);
            while q.len() > MAX_BLURS_RAM {
                if let Some(old) = q.pop_front() {
                    map.remove(&old);
                }
            }
        });
    });
}

fn cache_big_lru(key: String, img: Image) {
    let evicted = BIGS.with(|m| {
        let mut map = m.borrow_mut();
        let existed = map.insert(key.clone(), img).is_some();
        BIG_ORDER.with(|o| {
            let mut q = o.borrow_mut();
            if existed {
                q.retain(|k| k != &key);
            }
            q.push_back(key);
            let mut out = Vec::new();
            while q.len() > MAX_BIGS_RAM {
                if let Some(old) = q.pop_front() {
                    map.remove(&old);
                    out.push(old);
                }
            }
            out
        })
    });
    if !evicted.is_empty() {
        with_state(|st| {
            for k in evicted {
                st.requested.remove(&format!("B|{k}"));
            }
        });
    }
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(s.borrow_mut().as_mut().expect("durum hazır değil")))
}

fn source_name(src: Source) -> &'static str {
    match src {
        Source::Ytm => "YouTube Music",
        Source::SoundCloud => "SoundCloud",
        Source::Spotify => "Spotify",
    }
}

fn provider(st: &State, src: Source) -> Option<Arc<dyn Provider>> {
    st.providers.iter().find(|p| p.source() == src).cloned()
}

fn page_url(st: &State, t: &TrackInfo) -> Option<String> {
    provider(st, t.source)?.stream_url(t).ok()
}

/// MPRIS'te görünen ad.
fn media_title(t: &TrackInfo) -> String {
    if t.artist.is_empty() { t.title.clone() } else { format!("{} — {}", t.artist, t.title) }
}

/// Tekil şarkı görünümü (çalan şarkı): varsa önbellekten kapağı koyar, toplu istek başlatmaz.
fn ui_track(t: &TrackInfo) -> Track {
    let key = t.key();
    remember_thumb(&key, &t.thumb);
    let (art, has_art) = ARTS
        .with(|a| a.borrow().get(&key).map(|(i, _)| (i.clone(), true)))
        .unwrap_or_default();
    Track {
        key: key.into(),
        title: t.title.as_str().into(),
        artist: t.artist.as_str().into(),
        album: t.album.as_str().into(),
        duration: t.duration,
        source: t.source.index(),
        art,
        has_art,
    }
}

/// Liste satırı: kapaksız kurulur; yalnız görünür/yakın pencereye girince doldurulur.
fn ui_track_lazy(t: &TrackInfo) -> Track {
    let key = t.key();
    remember_thumb(&key, &t.thumb);
    Track {
        key: key.into(),
        title: t.title.as_str().into(),
        artist: t.artist.as_str().into(),
        album: t.album.as_str().into(),
        duration: t.duration,
        source: t.source.index(),
        art: Image::default(),
        has_art: false,
    }
}

fn card_kind(kind: &str) -> i32 {
    match kind {
        "playlist" => 0,
        "album" => 1,
        "artist" => 2,
        "mood" => 3,
        _ => 4,
    }
}

/// Kart satırı: kapaksız kurulur; yalnız görünür/yakın pencereye girince doldurulur.
fn ui_card_lazy(c: &Card) -> CardUi {
    let key = c.art_key();
    remember_thumb(&key, &c.thumb);
    CardUi { key: key.into(), kind: card_kind(&c.kind), title: c.title.as_str().into(), sub: c.sub.as_str().into(), art: Image::default(), has_art: false }
}

fn cards_of(cards: &[Card]) -> ModelRc<CardUi> {
    ModelRc::new(VecModel::from(cards.iter().map(ui_card_lazy).collect::<Vec<_>>()))
}

fn send_art_job(tx: &ArtTx, key: String, url: String) {
    ART_IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
    if tx.send((key, url)).is_err() {
        ART_IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
    }
}

thread_local! {
    /// Kapak anahtarı → adres: görünür pencereye giren satırların kapağını istemek için.
    static THUMBS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// Yüklenemeyen kapaklar: kısa süre yeniden denenmesin (ağ hatasında döngü olmasın).
    static ART_FAILED: RefCell<HashMap<String, std::time::Instant>> = RefCell::new(HashMap::new());
}

/// Kapak yüklenemedi: istek kaydını sil ki sonra yeniden denenebilsin.
fn art_failed(ui: Option<&AppWindow>, key: String) {
    ART_FAILED.with(|f| {
        let mut f = f.borrow_mut();
        if f.len() > 512 {
            f.clear();
        }
        f.insert(key.clone(), std::time::Instant::now());
    });
    with_state(|st| {
        st.requested.remove(&key);
    });
    art_job_finished(ui);
    if let Some(ui) = ui {
        schedule_art_retry(ui);
    }
}

thread_local! {
    static ART_RETRY: (Timer, std::cell::Cell<u32>) = (Timer::default(), std::cell::Cell::new(0));
}

/// Bağlantı kesikken yüklenemeyen çalan/sıradaki şarkı kapakları ile görünür kapakları yeniden iste.
/// Aralık 5 sn'den 60 sn'ye uzar; adresi kalıcı olarak bozuk kapak için en çok 8 deneme yapılır.
fn schedule_art_retry(ui: &AppWindow) {
    ART_RETRY.with(|(timer, tries)| {
        if timer.running() || tries.get() >= 8 {
            return;
        }
        let secs = (5u64 << tries.get().min(4)).min(60);
        tries.set(tries.get() + 1);
        let weak = ui.as_weak();
        timer.start(TimerMode::SingleShot, Duration::from_secs(secs), move || {
            let Some(ui) = weak.upgrade() else { return };
            if ui.get_window_hidden() {
                return;
            }
            ART_FAILED.with(|f| f.borrow_mut().clear());
            with_state(|st| {
                let Some(i) = st.index else { return };
                let near: Vec<TrackInfo> = st.queue.iter().skip(i).take(2).cloned().collect();
                for t in &near {
                    request_art(st, t);
                    request_big(st, t);
                }
            });
            ui.invoke_art_viewport_changed();
        });
    });
}

/// Bağlantı yokken gelen ham hata metni (Python ya da Rust) mi?
fn is_net_error(msg: &str) -> bool {
    const MARKS: [&str; 10] = [
        "Max retries exceeded",
        "NewConnectionError",
        "NameResolutionError",
        "Network is unreachable",
        "No route to host",
        "failed to lookup address",
        "getaddrinfo failed",
        "name resolution",
        "(os error 11001)",
        "(os error 10051)",
    ];
    MARKS.iter().any(|m| msg.contains(m))
}

/// Ham bağlantı hatasını okunur hale getirir: "Öneriler alınamadı: <uzun metin>" → kısa açıklama.
fn friendly_error<'a>(msg: &'a str, offline: &str) -> std::borrow::Cow<'a, str> {
    if !is_net_error(msg) {
        return msg.into();
    }
    match msg.split_once(": ") {
        Some((head, _)) if !is_net_error(head) => format!("{head}: {offline}").into(),
        _ => offline.to_string().into(),
    }
}

fn remember_thumb(key: &str, url: &str) {
    if !url.is_empty() {
        THUMBS.with(|m| {
            m.borrow_mut().entry(key.to_string()).or_insert_with(|| url.to_string());
        });
    }
}

fn model_of(tracks: &[TrackInfo]) -> ModelRc<Track> {
    ModelRc::new(VecModel::from(tracks.iter().map(ui_track_lazy).collect::<Vec<_>>()))
}

/// Şarkı listesi sayfası: ilk ekrandaki satırlar hazır kapaklarıyla kurulur (ararken kapaklar
/// kaybolup gelmesin), kalanı görünür pencereye girince dolar.
fn list_model(tracks: &[TrackInfo]) -> ModelRc<Track> {
    const FIRST: usize = 20;
    let rows = tracks.iter().enumerate().map(|(i, t)| if i < FIRST { ui_track(t) } else { ui_track_lazy(t) });
    ModelRc::new(VecModel::from(rows.collect::<Vec<_>>()))
}

fn request_art(st: &mut State, t: &TrackInfo) {
    let key = t.key();
    remember_thumb(&key, &t.thumb);
    if t.thumb.is_empty() || ARTS.with(|a| a.borrow().contains_key(&key)) || !st.requested.insert(key.clone()) {
        return;
    }
    send_art_job(&st.art_tx, key, t.thumb.clone());
}


fn toast(ui: &AppWindow, msg: &str) {
    dbg(&format!("bildirim: {msg}"));
    show_toast(ui, &friendly_error(msg, &tr!("internet bağlantısı kurulamadı")), None);
}

/// Bildirim + "Geri al": yıkıcı işlemden sonra 8 sn boyunca geri alınabilir.
fn toast_undo(ui: &AppWindow, msg: &str, u: Undo) {
    show_toast(ui, msg, Some(u));
}

/// Yeni eklenen liste kenar çubuğuna sabitlenmez; bildirim Kitaplık'a götürür.
fn toast_library(ui: &AppWindow, msg: &str) {
    dbg(&format!("bildirim: {msg}"));
    show_toast(ui, msg, Some(Undo::GoLibrary));
}

/// Bildirim + "Klasörü aç" düğmesi (B13A alıntı kartı kaydı).
fn toast_open_dir(ui: &AppWindow, msg: &str, dir: std::path::PathBuf) {
    dbg(&format!("bildirim: {msg}"));
    show_toast(ui, msg, Some(Undo::OpenDir(dir)));
}

fn show_toast(ui: &AppWindow, msg: &str, u: Option<Undo>) {
    let go = matches!(u, Some(Undo::GoLibrary));
    let open_dir = matches!(u, Some(Undo::OpenDir(_)));
    let retry = matches!(u, Some(Undo::RetryDownloads(_)));
    let has_undo = u.is_some() && !go && !open_dir && !retry;
    ui.set_toast(msg.into());
    ui.set_toast_undo(has_undo);
    ui.set_toast_action(if go {
        tr!("Kitaplığa git").into()
    } else if open_dir {
        tr!("Klasörü aç").into()
    } else if retry {
        tr!("Yeniden dene").into()
    } else {
        "".into()
    });
    let weak = ui.as_weak();
    with_state(|st| {
        st.undo = u; // yeni bildirim eskisinin geri alma hakkını kapatır
        let secs = if has_undo || go || open_dir || retry { 8 } else { 4 };
        st.toast_timer.start(TimerMode::SingleShot, Duration::from_secs(secs), move || {
            with_state(|st| st.undo = None);
            if let Some(ui) = weak.upgrade() {
                ui.set_toast("".into());
                ui.set_toast_undo(false);
                ui.set_toast_action("".into());
            }
        })
    });
}

/// Geri alınabilir işlemler (tek seviye).
enum Undo {
    /// Geri alma değil: bildirimdeki "Kitaplığa git" düğmesi
    GoLibrary,
    /// Geri alma değil: kaydedilen alıntı kartının klasörünü aç
    OpenDir(std::path::PathBuf),
    /// Geri alma değil: başarısız indirmeleri yeniden dene
    RetryDownloads(Vec<TrackInfo>),
    Playlist { idx: usize, pl: library::Playlist },
    PlaylistTrack { pl: usize, pos: usize, t: TrackInfo },
    QueueItem { pos: usize, t: TrackInfo },
    Queue { queue: Vec<TrackInfo>, index: Option<usize> },
    Import(import::Fetched),
    ImportRow { pos: usize, row: import::Row },
    Dislike { t: TrackInfo, liked: bool },
    /// Beğendiklerim açıkken kalple kaldırılan şarkı (satır kaybolur): eski yerine döner.
    Unlike { pos: usize, t: TrackInfo },
    DislikeArtist(String),
    Reset {
        boosts: Vec<TrackInfo>,
        disliked_tracks: Vec<TrackInfo>,
        disliked_artists: Vec<String>,
        listens: Option<Vec<history::Listen>>,
        taste_genres: Vec<String>,
        blocked_genres: Vec<String>,
        taste_tracks: Vec<TrackInfo>,
        tastes_done: bool,
    },
}

fn apply_undo(ui: &AppWindow) {
    let Some(u) = with_state(|st| st.undo.take()) else { return };
    with_state(|st| st.toast_timer.stop());
    ui.set_toast("".into());
    ui.set_toast_undo(false);
    ui.set_toast_action("".into());
    match u {
        Undo::GoLibrary => ui.invoke_go("library".into()),
        Undo::RetryDownloads(tracks) => download_tracks(ui, tracks),
        Undo::OpenDir(dir) => {
            let _ = open::that_detached(dir);
        }
        Undo::Playlist { idx, pl } => {
            with_state(|st| {
                let idx = idx.min(st.playlists.len());
                st.playlists.insert(idx, pl);
                let _ = library::save(&st.playlists);
            });
            refresh_playlists(ui);
        }
        Undo::PlaylistTrack { pl, pos, t } => {
            let ok = with_state(|st| {
                let p = st.playlists.get_mut(pl)?;
                let pos = pos.min(p.tracks.len());
                p.tracks.insert(pos, t);
                let _ = library::save(&st.playlists);
                Some(())
            });
            if ok.is_some() {
                if with_state(|st| st.current_pl) == Some(pl) {
                    sync_playlist_view(ui);
                }
                refresh_playlists_ui_only(ui);
            }
        }
        Undo::QueueItem { pos, t } => {
            with_state(|st| {
                let pos = pos.min(st.queue.len());
                st.queue.insert(pos, t);
                if let Some(cur) = st.index {
                    if pos <= cur {
                        st.index = Some(cur + 1);
                    }
                }
            });
            queue_changed(ui);
        }
        Undo::Queue { queue, index } => {
            with_state(|st| {
                // Çalan şarkı o arada değiştiyse eski kuyrukta onun yerini bul.
                let now = st.index.and_then(|i| st.queue.get(i)).map(TrackInfo::key);
                let at = match now {
                    Some(k) => queue.iter().position(|t| t.key() == k).or(index),
                    None => None,
                };
                st.queue = queue;
                st.index = at.filter(|i| *i < st.queue.len());
            });
            queue_changed(ui);
        }
        Undo::Import(f) => {
            with_state(|st| st.imported = Some(f));
            refresh_import(ui);
        }
        Undo::ImportRow { pos, row } => {
            with_state(|st| {
                if let Some(f) = st.imported.as_mut() {
                    let pos = pos.min(f.rows.len());
                    f.rows.insert(pos, row);
                }
            });
            refresh_import(ui);
        }
        Undo::Unlike { pos, t } => {
            with_state(|st| {
                if !st.history.is_liked(&t.key()) {
                    st.history.toggle_like(&t);
                    // toggle_like başa koyar; eski sırasına taşı.
                    let it = st.history.likes.remove(0);
                    let pos = pos.min(st.history.likes.len());
                    st.history.likes.insert(pos, it);
                    st.history.save_likes();
                    yt_rate_if_enabled(st, &t, "LIKE");
                }
            });
            if ui.get_has_now() && ui.get_now().key == t.key().as_str() {
                ui.set_liked(true);
            }
            refresh_liked(ui);
        }
        Undo::Dislike { t, liked } => {
            with_state(|st| {
                st.history.undislike_track(&t.key());
                // İlgilenmiyorum beğeniyi de siliyordu: geri koy.
                if liked && !st.history.is_liked(&t.key()) {
                    st.history.toggle_like(&t);
                }
            });
            if ui.get_has_now() && ui.get_now().key == t.key().as_str() {
                ui.set_liked(liked);
            }
            refresh_hidden(ui);
            refresh_liked(ui);
        }
        Undo::DislikeArtist(a) => {
            with_state(|st| st.history.undislike_artist(&a));
            refresh_hidden(ui);
        }
        Undo::Reset { boosts, disliked_tracks, disliked_artists, listens, taste_genres, blocked_genres, taste_tracks, tastes_done } => {
            with_state(|st| {
                st.history.restore_profile(boosts, disliked_tracks, disliked_artists);
                if let Some(l) = listens {
                    st.history.restore_listens(l);
                }
                st.settings.taste_genres = taste_genres;
                st.settings.blocked_genres = blocked_genres;
                st.settings.taste_tracks = taste_tracks;
                st.settings.tastes_done = tastes_done;
                let _ = st.settings.save();
            });
            ui.set_tastes_open(false);
            ui.set_tastes_step(0);
            refresh_hidden(ui);
            refresh_taste_summary(ui);
            refresh_profile(ui);
            load_home(ui);
        }
    }
    toast(ui, &tr!("Geri alındı"));
}

// ---------- Kapaklar ----------

type ArtTx = mpsc::Sender<(String, String)>;

/// Kapak işçileri: önce "sıcak" kuyruk (açık sayfa ve çalan), sonra arka plan kuyruğu.
fn start_art_pool(weak: Weak<AppWindow>) -> (ArtTx, ArtTx) {
    let (tx, rx) = mpsc::channel::<(String, String)>();
    let (hot_tx, hot_rx) = mpsc::channel::<(String, String)>();
    let rx = Arc::new(Mutex::new(rx));
    let hot_rx = Arc::new(Mutex::new(hot_rx));
    for _ in 0..6 {
        let rx = rx.clone();
        let hot_rx = hot_rx.clone();
        let weak = weak.clone();
        thread::spawn(move || loop {
            let hot = hot_rx.lock().unwrap().try_recv();
            let job = match hot {
                Ok(j) => Ok(j),
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => match rx.lock().unwrap().recv_timeout(Duration::from_millis(60)) {
                    Ok(j) => Ok(j),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => Err(()),
                },
            };
            let Ok((key, url)) = job else { break };
            // "W|" geniş sanatçı afişi; "B|" çalan/sıradaki şarkının büyük kapağı + bulanık zeminleri;
            // diğerleri yalnız 160 px küçük kapak + vurgu rengi (bulanık hesaplanmaz).
            let res = if let Some(k) = key.strip_prefix("W|") {
                art::load_wide(k, &url, 1440, 600)
            } else if let Some(k) = key.strip_prefix("B|") {
                art::load_with_blur(k, &url, art::BIG)
            } else {
                art::load(&key, &url, art::SMALL)
            };
            match res {
                Ok(a) => {
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        ART_RETRY.with(|(_, tries)| tries.set(0));
                        apply_art(&ui, key, a)
                    });
                }
                Err(e) => {
                    eprintln!("kapak {key}: {e}");
                    let _ = weak.upgrade_in_event_loop(move |ui| art_failed(Some(&ui), key));
                }
            }
        });
    }
    (tx, hot_tx)
}

/// Toplu kapak yüklemesi ya da modelden bırakma bittiyse Linux/glibc yığınını sisteme geri ver.
fn maybe_schedule_trim(ui: &AppWindow) {
    if ART_IN_FLIGHT.load(Ordering::Relaxed) != 0 {
        return;
    }
    if ART_DIRTY_COUNT.get() < 8 {
        return;
    }
    let weak = ui.as_weak();
    ART_TRIM_TIMER.with(|t| {
        t.borrow().start(TimerMode::SingleShot, Duration::from_millis(400), move || {
            if ART_IN_FLIGHT.load(Ordering::Relaxed) != 0 {
                return;
            }
            if ART_DIRTY_COUNT.replace(0) > 0 {
                if let Some(ui) = weak.upgrade() {
                    trim_heap(&ui);
                }
            }
        });
    });
}

fn art_job_finished(ui: Option<&AppWindow>) {
    let prev = ART_IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
    if prev == 0 {
        // Savunmacı: havuz dışından çağrılan işlerde (ör. sanatçı afişi) sıfırın altına inmesin.
        ART_IN_FLIGHT.store(0, Ordering::Relaxed);
    }
    ART_DIRTY_COUNT.set(ART_DIRTY_COUNT.get().saturating_add(1));
    if prev <= 1 {
        if let Some(ui) = ui {
            maybe_schedule_trim(ui);
        }
    }
}

/// Dikey listede [scroll_y, scroll_y + view_h] aralığındaki görünür + yakın satır indeksleri.
fn row_window(scroll_y: f32, view_h: f32, header_h: f32, row_h: f32, len: usize, pad_above: usize, pad_below: usize) -> std::ops::Range<usize> {
    if len == 0 {
        return 0..0;
    }
    let view_h = view_h.max(600.0);
    let top = (scroll_y - header_h).max(0.0);
    let bot = (scroll_y + view_h - header_h).max(0.0);
    let first = (top / row_h).floor() as usize;
    let last = ((bot / row_h).ceil() as usize).min(len);
    let lo = first.saturating_sub(pad_above).min(len);
    let hi = (last + pad_below).min(len);
    lo..hi
}

/// Bir şarkı modelinde yalnız `range` (ve `keep`) satırlarını kapaklı tut; dışındakileri bırak.
fn apply_row_window(
    model: &ModelRc<Track>,
    range: std::ops::Range<usize>,
    keep: &[usize],
    active_keys: &mut HashSet<String>,
    want_keys: &mut Vec<String>,
    dropped: &mut usize,
) {
    let blank = Image::default();
    let n = model.row_count();
    for i in 0..n {
        let Some(mut t) = model.row_data(i) else { continue };
        let in_win = (i >= range.start && i < range.end) || keep.contains(&i);
        if in_win {
            let key = t.key.to_string();
            if !key.is_empty() {
                active_keys.insert(key.clone());
            }
            if !t.has_art && !key.is_empty() {
                if let Some(img) = ARTS.with(|a| a.borrow().get(&key).map(|(im, _)| im.clone())) {
                    t.art = img;
                    t.has_art = true;
                    model.set_row_data(i, t);
                } else {
                    want_keys.push(key);
                }
            }
        } else if t.has_art {
            t.art = blank.clone();
            t.has_art = false;
            model.set_row_data(i, t);
            *dropped += 1;
        }
    }
}

/// Bir kart modelinde yalnız `range` (ve `keep`) kartlarını kapaklı tut; dışındakileri bırak.
fn apply_card_window(
    model: &ModelRc<CardUi>,
    range: std::ops::Range<usize>,
    keep: &[usize],
    active_keys: &mut HashSet<String>,
    want_keys: &mut Vec<String>,
    dropped: &mut usize,
) {
    let blank = Image::default();
    let n = model.row_count();
    for i in 0..n {
        let Some(mut c) = model.row_data(i) else { continue };
        let in_win = (i >= range.start && i < range.end) || keep.contains(&i);
        if in_win {
            let key = c.key.to_string();
            if !key.is_empty() {
                active_keys.insert(key.clone());
            }
            if !c.has_art && !key.is_empty() {
                if let Some(img) = ARTS.with(|a| a.borrow().get(&key).map(|(im, _)| im.clone())) {
                    c.art = img;
                    c.has_art = true;
                    model.set_row_data(i, c);
                } else {
                    want_keys.push(key);
                }
            }
        } else if c.has_art {
            c.art = blank.clone();
            c.has_art = false;
            model.set_row_data(i, c);
            *dropped += 1;
        }
    }
}

/// ShelfRow biçimine göre yaklaşık raf yüksekliği ve sayfa başına öğe sayısı.
fn shelf_metrics(style: i32, view_w: f32, n: usize) -> (f32, usize) {
    let w = (view_w - 72.0).max(520.0);
    let wide = view_w > 1150.0;
    match style {
        5 => (if w >= 760.0 { 196.0 } else { 290.0 }, 2),
        7 => (304.0, 4),
        1 => {
            let cols = if wide { 4 } else { 2 };
            let rows = n.div_ceil(cols).min(2);
            (46.0 + rows as f32 * 72.0, cols * 2)
        }
        6 => {
            let cols = if wide { 3 } else { 2 };
            let rows = n.min(4);
            (46.0 + rows as f32 * 66.0, cols * 4)
        }
        4 => {
            let cols = if wide { 5 } else { 3 };
            let rows = n.div_ceil(cols).min(2);
            (46.0 + rows as f32 * 96.0, cols * 2)
        }
        3 => {
            let cols = (((w + 20.0) / 170.0).floor() as usize).max(3);
            let cell_w = (w - 20.0 * (cols - 1) as f32) / cols as f32;
            (46.0 + cell_w + 46.0, cols)
        }
        _ => {
            let cols = (((w + 20.0) / 196.0).floor() as usize).max(3);
            let cell_w = (w - 20.0 * (cols - 1) as f32) / cols as f32;
            (46.0 + cell_w + 52.0, cols)
        }
    }
}

/// Raf dizisinde dikey + yatay görünür pencereyi uygula.
#[allow(clippy::too_many_arguments)]
fn apply_shelf_windows(
    shelves: &ModelRc<Shelf>,
    group: i32,
    active: bool,
    scroll_y: f32,
    view_h: f32,
    view_w: f32,
    start_y: f32,
    hero_item_shelf: Option<usize>,
    hero_card_shelf: Option<usize>,
    active_keys: &mut HashSet<String>,
    want_keys: &mut Vec<String>,
    dropped: &mut usize,
) {
    let view_h = view_h.max(600.0);
    let win_top = scroll_y - 420.0;
    let win_bot = scroll_y + view_h + 620.0;
    let mut y = start_y;
    for si in 0..shelves.row_count() {
        let Some(s) = shelves.row_data(si) else { continue };
        let item_n = s.items.row_count();
        let card_n = s.cards.row_count();
        let n = if matches!(s.style, 0 | 1 | 6 | 7) { item_n } else { card_n };
        let (sh_h, per_page) = shelf_metrics(s.style, view_w, n);
        let visible = active && (y + sh_h >= win_top && y <= win_bot);
        y += sh_h + 36.0;

        let keep_i: &[usize] = if active && hero_item_shelf == Some(si) { &[0] } else { &[] };
        let keep_c: &[usize] = if active && hero_card_shelf == Some(si) { &[0] } else { &[] };

        let (item_range, card_range) = if !visible {
            (0..0, 0..0)
        } else if s.style == 5 {
            (0..0, 0..card_n.min(2))
        } else if s.style == 7 {
            (0..item_n.min(4), 0..0)
        } else {
            let page = SHELF_PAGES.with(|m| m.borrow().get(&(group, si)).copied().unwrap_or(0));
            let lo = page.saturating_sub(1) * per_page;
            let hi = (page + 2) * per_page;
            if matches!(s.style, 0 | 1 | 6) {
                (lo.min(item_n)..hi.min(item_n), 0..0)
            } else {
                (0..0, lo.min(card_n)..hi.min(card_n))
            }
        };
        apply_row_window(&s.items, item_range, keep_i, active_keys, want_keys, dropped);
        apply_card_window(&s.cards, card_range, keep_c, active_keys, want_keys, dropped);
    }
}

/// Yalnız görünür ve yakın satır/kartların kapaklarını modelde tut; uzaklaşanları bırak, eksikleri iste.
fn sync_visible_art(ui: &AppWindow) {
    if ui.get_window_hidden() {
        return;
    }
    let view = ui.get_view();
    // Kapanış geçişi süren sayfa ve çekmece hâlâ görünür: kapakları sönme bitince bırakılır.
    let sheet = ui.get_sheet_shown();
    let drawer = ui.get_drawer_shown();
    let tastes = ui.get_tastes_open();
    let main_visible = ui.get_sheet().is_empty();

    let fy = ui.get_flick_y();
    let fh = ui.get_flick_h().max(600.0);
    let fw = ui.get_flick_w().max(800.0);

    let mut active_keys: HashSet<String> = HashSet::new();
    let mut want_keys: Vec<String> = Vec::new();
    let mut dropped: usize = 0;

    // 1. Ana sayfa rafları (hero ilk öğesi her zaman korunur)
    let home_active = main_visible && view == "home";
    let hero_item = (ui.get_mix_shelf() >= 0).then(|| ui.get_mix_shelf() as usize);
    let hero_card = (ui.get_mix_card_shelf() >= 0).then(|| ui.get_mix_card_shelf() as usize);
    apply_shelf_windows(
        &ui.get_shelves(),
        0,
        home_active,
        fy,
        fh,
        fw,
        260.0,
        hero_item,
        hero_card,
        &mut active_keys,
        &mut want_keys,
        &mut dropped,
    );

    // 2. Arama (sonuç satırları + arama rafları + en iyi sonuç)
    // Kitaplık: takip edilen sanatçılar rafı
    apply_shelf_windows(
        &ui.get_lib_shelves(),
        4,
        main_visible && view == "library",
        0.0,
        900.0,
        fw,
        120.0,
        None,
        None,
        &mut active_keys,
        &mut want_keys,
        &mut dropped,
    );
    let search_active = main_visible && view == "search";
    let res = ui.get_results();
    let res_range = if search_active { row_window(fy, fh, 220.0, 56.0, res.row_count(), 10, 18) } else { 0..0 };
    apply_row_window(&res, res_range, &[], &mut active_keys, &mut want_keys, &mut dropped);
    apply_shelf_windows(
        &ui.get_search_shelves(),
        1,
        search_active,
        fy,
        fh,
        fw,
        220.0,
        None,
        None,
        &mut active_keys,
        &mut want_keys,
        &mut dropped,
    );
    if ui.get_has_top() {
        let top_k = with_state(|st| st.top.as_ref().map(top_key));
        let mut top_ui_v = ui.get_search_top();
        if search_active {
            if let Some(k) = top_k {
                active_keys.insert(k.clone());
                if !top_ui_v.has_art {
                    if let Some(img) = ARTS.with(|a| a.borrow().get(&k).map(|(im, _)| im.clone())) {
                        top_ui_v.art = img;
                        top_ui_v.has_art = true;
                        ui.set_search_top(top_ui_v);
                    } else {
                        want_keys.push(k);
                    }
                }
            }
        } else if top_ui_v.has_art {
            top_ui_v.art = Image::default();
            top_ui_v.has_art = false;
            ui.set_search_top(top_ui_v);
            dropped += 1;
        }
    }

    // 3. Beğenilenler
    let liked = ui.get_liked_tracks();
    let liked_range = if main_visible && view == "liked" {
        row_window(fy, fh, 240.0, 56.0, liked.row_count(), 10, 18)
    } else {
        0..0
    };
    apply_row_window(&liked, liked_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    // 4. Çalma listesi
    let pl = ui.get_playlist_tracks();
    let pl_range = if main_visible && view == "playlist" {
        row_window(fy, fh, 260.0, 56.0, pl.row_count(), 10, 18)
    } else {
        0..0
    };
    apply_row_window(&pl, pl_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    // 5. İndirilenler
    let dl = ui.get_dl_tracks();
    let dl_range = if main_visible && view == "downloads" {
        row_window(fy, fh, 200.0, 56.0, dl.row_count(), 10, 18)
    } else {
        0..0
    };
    apply_row_window(&dl, dl_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    // 6. Geçmiş (gün grupları)
    let hist_active = main_visible && view == "history";
    let hd = ui.get_history_days();
    let mut hy = 120.0f32;
    for i in 0..hd.row_count() {
        let Some(d) = hd.row_data(i) else { continue };
        let n = d.tracks.row_count();
        let group_top = hy + 30.0;
        let range = if hist_active {
            row_window(fy, fh, group_top, 56.0, n, 10, 18)
        } else {
            0..0
        };
        apply_row_window(&d.tracks, range, &[], &mut active_keys, &mut want_keys, &mut dropped);
        hy = group_top + n as f32 * 56.0 + 20.0;
    }

    // 7. Profil en çok dinlenenler
    let prof = ui.get_prof_top_tracks();
    let prof_range = if main_visible && view == "profile" {
        row_window(fy, fh, 300.0, 56.0, prof.row_count(), 8, 12)
    } else {
        0..0
    };
    apply_row_window(&prof, prof_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    // 8. İçe aktarma satırları
    let imp = ui.get_import_rows();
    let imp_active = main_visible && view == "import";
    let imp_range = if imp_active { row_window(fy, fh, 240.0, 56.0, imp.row_count(), 10, 18) } else { 0..0 };
    let blank = Image::default();
    for i in 0..imp.row_count() {
        let Some(mut r) = imp.row_data(i) else { continue };
        let in_win = i >= imp_range.start && i < imp_range.end;
        if in_win {
            let key = r.key.to_string();
            if !key.is_empty() {
                active_keys.insert(key.clone());
                if !r.has_art {
                    if let Some(img) = ARTS.with(|a| a.borrow().get(&key).map(|(im, _)| im.clone())) {
                        r.art = img;
                        r.has_art = true;
                        imp.set_row_data(i, r);
                    } else {
                        want_keys.push(key);
                    }
                }
            }
        } else if r.has_art {
            r.art = blank.clone();
            r.has_art = false;
            imp.set_row_data(i, r);
            dropped += 1;
        }
    }

    // 9. Kuyruk (çekmece açıksa görünür pencere; kapalıyken bile çalan ve sıradaki korunur)
    let q = ui.get_queue();
    let qn = q.row_count();
    let qi = ui.get_queue_index();
    let mut keep_q = Vec::with_capacity(2);
    if qi >= 0 {
        let u = qi as usize;
        if u < qn {
            keep_q.push(u);
        }
        if u + 1 < qn {
            keep_q.push(u + 1);
        }
    }
    let q_range = if drawer {
        row_window(ui.get_queue_y(), ui.get_queue_h(), 0.0, 62.0, qn, 8, 14)
    } else {
        0..0
    };
    apply_row_window(&q, q_range, &keep_q, &mut active_keys, &mut want_keys, &mut dropped);

    // 10. Üst sayfalar (koleksiyon, ruh hâli/gözat, sanatçı)
    let coll = ui.get_coll_tracks();
    let coll_range = if sheet == "collection" {
        row_window(ui.get_coll_y(), ui.get_coll_h(), 180.0, 56.0, coll.row_count(), 10, 18)
    } else {
        0..0
    };
    apply_row_window(&coll, coll_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    let browse = ui.get_browse_cards();
    let browse_range = if sheet == "browse" {
        let bw = (ui.get_browse_w().max(600.0) - 72.0).max(520.0);
        let cols = (((bw + 20.0) / 196.0).floor() as usize).max(3);
        let cell_w = (bw - 20.0 * (cols - 1) as f32) / cols as f32;
        let row_h = cell_w + 72.0;
        let rows = browse.row_count().div_ceil(cols);
        let rr = row_window(ui.get_browse_y(), ui.get_browse_h(), 150.0, row_h, rows, 2, 3);
        (rr.start * cols).min(browse.row_count())..(rr.end * cols).min(browse.row_count())
    } else {
        0..0
    };
    apply_card_window(&browse, browse_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    let art_active = sheet == "artist";
    let at = ui.get_artist_tracks();
    let at_shown = if ui.get_artist_expanded() { at.row_count().min(50) } else { at.row_count().min(5) };
    let at_range = if art_active {
        row_window(ui.get_artist_y(), ui.get_artist_h(), 420.0, 56.0, at_shown, 8, 12)
    } else {
        0..0
    };
    apply_row_window(&at, at_range, &[], &mut active_keys, &mut want_keys, &mut dropped);
    apply_shelf_windows(
        &ui.get_artist_shelves(),
        2,
        art_active,
        ui.get_artist_y(),
        ui.get_artist_h(),
        fw,
        460.0 + at_shown as f32 * 56.0,
        None,
        None,
        &mut active_keys,
        &mut want_keys,
        &mut dropped,
    );

    // 11. Zevk seçimi örnekleri
    let ts = ui.get_taste_samples();
    let ts_range = if tastes { 0..ts.row_count() } else { 0..0 };
    apply_row_window(&ts, ts_range, &[], &mut active_keys, &mut want_keys, &mut dropped);

    ACTIVE_ART_KEYS.with(|k| *k.borrow_mut() = active_keys);

    // Eksik kapakları sıcak kuyruktan iste (tekrarlı ve yakın zamanda başarısız olanları atla)
    if !want_keys.is_empty() {
        let now = std::time::Instant::now();
        let mut seen: HashSet<String> = HashSet::new();
        with_state(|st| {
            for key in want_keys {
                if !seen.insert(key.clone()) {
                    continue;
                }
                if ARTS.with(|a| a.borrow().contains_key(&key)) {
                    continue;
                }
                let recent_fail = ART_FAILED.with(|f| f.borrow().get(&key).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60)));
                if recent_fail {
                    continue;
                }
                let Some(url) = THUMBS.with(|m| m.borrow().get(&key).cloned()) else { continue };
                if st.requested.insert(key.clone()) {
                    send_art_job(&st.art_hot, key, url);
                }
            }
        });
    }

    if dropped > 0 {
        ART_DIRTY_COUNT.set(ART_DIRTY_COUNT.get().saturating_add(dropped));
        maybe_schedule_trim(ui);
    }
}

/// Görünür kapak penceresini kısa bir gecikmeyle (kaydırmada sık çağrıyı birleştirerek) güncelle.
/// Bekleyen güncelleme varsa ertelenmez: kesintisiz kaydırırken de kapaklar gelmeye devam eder.
fn schedule_visible_art(ui: &AppWindow) {
    let weak = ui.as_weak();
    ART_SYNC_TIMER.with(|t| {
        if t.borrow().running() {
            return;
        }
        t.borrow().start(TimerMode::SingleShot, Duration::from_millis(35), move || {
            if let Some(ui) = weak.upgrade() {
                sync_visible_art(&ui);
            }
        });
    });
}

fn update_rows(model: &ModelRc<Track>, key: &str, img: &Image) {
    for i in 0..model.row_count() {
        if let Some(mut t) = model.row_data(i) {
            if t.key == key && !t.has_art {
                t.art = img.clone();
                t.has_art = true;
                model.set_row_data(i, t);
            }
        }
    }
}

fn update_cards(model: &ModelRc<CardUi>, key: &str, img: &Image) {
    for i in 0..model.row_count() {
        if let Some(mut c) = model.row_data(i) {
            if c.key == key && !c.has_art {
                c.art = img.clone();
                c.has_art = true;
                model.set_row_data(i, c);
            }
        }
    }
}

/// Kapak taşıyan tüm modeller (yalnız gizlenirken tümünü boşaltmak için).
fn for_art_models(ui: &AppWindow, mut rows: impl FnMut(&ModelRc<Track>), mut cards: impl FnMut(&ModelRc<CardUi>)) {
    let shelves = ui.get_shelves();
    for i in 0..shelves.row_count() {
        if let Some(s) = shelves.row_data(i) {
            rows(&s.items);
            cards(&s.cards);
        }
    }
    cards(&ui.get_browse_cards());
    let ls = ui.get_lib_shelves();
    for i in 0..ls.row_count() {
        if let Some(s) = ls.row_data(i) {
            cards(&s.cards);
        }
    }
    let ss = ui.get_search_shelves();
    for i in 0..ss.row_count() {
        if let Some(s) = ss.row_data(i) {
            cards(&s.cards);
        }
    }
    let ash = ui.get_artist_shelves();
    for i in 0..ash.row_count() {
        if let Some(s) = ash.row_data(i) {
            cards(&s.cards);
        }
    }
    for m in [
        ui.get_coll_tracks(),
        ui.get_artist_tracks(),
        ui.get_results(),
        ui.get_queue(),
        ui.get_playlist_tracks(),
        ui.get_liked_tracks(),
        ui.get_taste_samples(),
        ui.get_dl_tracks(),
        ui.get_prof_top_tracks(),
    ] {
        rows(&m);
    }
    let hd = ui.get_history_days();
    for i in 0..hd.row_count() {
        if let Some(d) = hd.row_data(i) {
            rows(&d.tracks);
        }
    }
}

/// Yalnız o an ekranda açık olan sayfanın/çekmecenin modellerinde gelen kapağı uygula.
fn update_active_art_models(ui: &AppWindow, key: &str, img: &Image) {
    let view = ui.get_view();
    let sheet = ui.get_sheet();
    if sheet.is_empty() {
        match view.as_str() {
            "home" => {
                let shelves = ui.get_shelves();
                for i in 0..shelves.row_count() {
                    if let Some(s) = shelves.row_data(i) {
                        update_rows(&s.items, key, img);
                        update_cards(&s.cards, key, img);
                    }
                }
            }
            "search" => {
                update_rows(&ui.get_results(), key, img);
                let ss = ui.get_search_shelves();
                for i in 0..ss.row_count() {
                    if let Some(s) = ss.row_data(i) {
                        update_cards(&s.cards, key, img);
                    }
                }
            }
            "liked" => update_rows(&ui.get_liked_tracks(), key, img),
            "library" => {
                let ls = ui.get_lib_shelves();
                for i in 0..ls.row_count() {
                    if let Some(s) = ls.row_data(i) {
                        update_cards(&s.cards, key, img);
                    }
                }
            }
            "playlist" => update_rows(&ui.get_playlist_tracks(), key, img),
            "downloads" => update_rows(&ui.get_dl_tracks(), key, img),
            "history" => {
                let hd = ui.get_history_days();
                for i in 0..hd.row_count() {
                    if let Some(d) = hd.row_data(i) {
                        update_rows(&d.tracks, key, img);
                    }
                }
            }
            "profile" => update_rows(&ui.get_prof_top_tracks(), key, img),
            "import" => {
                let rows = ui.get_import_rows();
                for i in 0..rows.row_count() {
                    if let Some(mut r) = rows.row_data(i) {
                        if r.key == key && !r.has_art {
                            r.art = img.clone();
                            r.has_art = true;
                            rows.set_row_data(i, r);
                        }
                    }
                }
            }
            _ => {}
        }
    } else {
        match sheet.as_str() {
            "collection" => update_rows(&ui.get_coll_tracks(), key, img),
            "browse" => update_cards(&ui.get_browse_cards(), key, img),
            "artist" => {
                update_rows(&ui.get_artist_tracks(), key, img);
                let ash = ui.get_artist_shelves();
                for i in 0..ash.row_count() {
                    if let Some(s) = ash.row_data(i) {
                        update_cards(&s.cards, key, img);
                    }
                }
            }
            _ => {}
        }
    }
    if ui.get_drawer_open() {
        update_rows(&ui.get_queue(), key, img);
    } else {
        // Kuyruk kapalıyken bile çalan ve sıradaki (söz ekranı "sıradaki" önizlemesi) güncellensin.
        let q = ui.get_queue();
        let qi = ui.get_queue_index();
        if qi >= 0 {
            for idx in [qi as usize, qi as usize + 1] {
                if let Some(mut t) = q.row_data(idx) {
                    if t.key == key && !t.has_art {
                        t.art = img.clone();
                        t.has_art = true;
                        q.set_row_data(idx, t);
                    }
                }
            }
        }
    }
    if ui.get_tastes_open() {
        update_rows(&ui.get_taste_samples(), key, img);
    }
}

/// Modellerdeki kapak kopyalarını bırak (önbellek LRU'su modellerin tuttuğu görüntüleri
/// serbest bırakamıyor). Çalan şarkınınki kalır.
fn strip_model_art(ui: &AppWindow, keep: Option<&str>) {
    let blank = Image::default();
    for_art_models(
        ui,
        |m| {
            for i in 0..m.row_count() {
                if let Some(mut t) = m.row_data(i) {
                    if t.has_art && keep != Some(t.key.as_str()) {
                        t.art = blank.clone();
                        t.has_art = false;
                        m.set_row_data(i, t);
                    }
                }
            }
        },
        |m| {
            for i in 0..m.row_count() {
                if let Some(mut c) = m.row_data(i) {
                    if c.has_art && keep != Some(c.key.as_str()) {
                        c.art = blank.clone();
                        c.has_art = false;
                        m.set_row_data(i, c);
                    }
                }
            }
        },
    );
    if ui.get_has_top() {
        let mut t = ui.get_search_top();
        t.art = blank.clone();
        t.has_art = false;
        ui.set_search_top(t);
    }
    let rows = ui.get_import_rows();
    for i in 0..rows.row_count() {
        if let Some(mut r) = rows.row_data(i) {
            if r.has_art {
                r.art = blank.clone();
                r.has_art = false;
                rows.set_row_data(i, r);
            }
        }
    }
    ui.set_artist_banner(blank);
    ui.set_has_banner(false);
    ACTIVE_ART_KEYS.with(|k| k.borrow_mut().clear());
}

fn apply_art(ui: &AppWindow, key: String, a: art::Art) {
    art_job_finished(Some(ui));
    if let Some(k) = key.strip_prefix("C|") {
        if with_state(|st| st.coll_cover_key == k) {
            let img = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height));
            ui.set_coll_art(img);
            ui.set_coll_has_art(true);
        }
        return;
    }
    if let Some(k) = key.strip_prefix("W|") {
        if with_state(|st| st.banner_key == k) {
            let img = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height));
            ui.set_artist_banner(img);
            ui.set_has_banner(true);
        }
        return;
    }
    if let Some(k) = key.strip_prefix("B|") {
        let img = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height));
        let color = Color::from_rgb_u8(a.accent.0, a.accent.1, a.accent.2);
        cache_big_lru(k.to_string(), img.clone());
        remember_accent(k.to_string(), color);
        let blur = (!a.blur.is_empty()).then(|| {
            let b = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.blur, art::BLUR, art::BLUR));
            cache_blur_lru(k.to_string(), b.clone());
            b
        });
        let blur2 = (!a.blur2.is_empty()).then(|| {
            let b = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.blur2, art::BLUR, art::BLUR));
            cache_blur2_lru(k.to_string(), b.clone());
            b
        });
        let pal = a.palette.map(|(r, g, b)| Color::from_rgb_u8(r, g, b));
        if blur.is_some() {
            PALETTES.with(|m| m.borrow_mut().insert(k.to_string(), pal));
        }
        let mut now = ui.get_now();
        if ui.get_has_now() && now.key == k {
            now.art = img;
            now.has_art = true;
            ui.set_now(now);
            set_cover_accent(ui, color);
            if let Some(b) = blur {
                set_now_blur(ui, b);
                ui.set_has_blur(true);
            }
            if let Some(b2) = blur2 {
                ui.set_now_blur2(b2);
                ui.set_has_blur2(true);
            }
            if a.blur.is_empty() {
                // Zemin üretilemedi: önceki şarkınınki kalmasın
                ui.set_has_blur(false);
                ui.set_has_blur2(false);
                set_ambience(ui, None);
            } else {
                set_ambience(ui, Some(pal));
            }
        }
        update_next_accent(ui);
        return;
    }
    let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height);
    let img = Image::from_rgba8(buf);
    let color = Color::from_rgb_u8(a.accent.0, a.accent.1, a.accent.2);
    cache_art_lru(key.clone(), img.clone(), color);
    remember_accent(key.clone(), color);

    if ACTIVE_ART_KEYS.with(|s| s.borrow().contains(&key)) {
        update_active_art_models(ui, &key, &img);
        if ui.get_has_top()
            && ui.get_sheet().is_empty()
            && ui.get_view() == "search"
            && with_state(|st| st.top.as_ref().map(top_key)) == Some(key.clone())
        {
            let mut t = ui.get_search_top();
            t.art = img.clone();
            t.has_art = true;
            ui.set_search_top(t);
        }
    }
    if with_state(|st| st.playlists.iter().any(|p| p.image.is_empty() && p.tracks.iter().take(12).any(|t| t.key() == key))) {
        refresh_playlists_ui_only(ui);
    }

    let mut now = ui.get_now();
    if ui.get_has_now() && now.key == key {
        // Büyük kapak hazırsa onu koru.
        if !BIGS.with(|b| b.borrow().contains_key(&key)) {
            now.art = img;
            now.has_art = true;
            ui.set_now(now);
        }
        set_cover_accent(ui, color);
    }
    update_next_accent(ui);
}

/// B14C: Sıradaki şarkının kapak vurgu rengi (son 5 sn alttan renk sızması).
fn update_next_accent(ui: &AppWindow) {
    let next_key = with_state(|st| st.index.and_then(|i| st.queue.get(i + 1)).map(|t| t.key()));
    let col = next_key
        .and_then(|k| {
            ACCENTS
                .with(|a| a.borrow().get(&k).copied())
                .or_else(|| ARTS.with(|a| a.borrow().get(&k).map(|(_, c)| *c)))
        })
        .unwrap_or_else(|| ui.global::<Theme>().get_accent_to());
    ui.set_next_accent(col);
    refresh_waves(ui, col);
}

/// Şarkı sonunda yükselen iki dalganın görselleri; yalnız renk değişince yeniden boyanır.
fn refresh_waves(ui: &AppWindow, col: Color) {
    thread_local! {
        static LAST: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
        static BASE: [Vec<u8>; 2] = [ambience::wave_alpha(0), ambience::wave_alpha(1)];
    }
    if LAST.with(|l| l.replace(Some(col.as_argb_encoded()))) == Some(col.as_argb_encoded()) {
        return;
    }
    let img = |i: usize, turn: f32| {
        let c = ambience::vivid((col.red(), col.green(), col.blue()), turn);
        let px = BASE.with(|b| ambience::tinted_wave(&b[i], c));
        Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&px, ambience::WAVE_W, ambience::WAVE_H))
    };
    ui.set_next_wave_a(img(0, 0.0));
    ui.set_next_wave_b(img(1, 22.0));
}

/// Bulanık kapağı zemine ver; söz ekranı karartması için parlak bölgelerin parlaklığını da ölç.
fn set_now_blur(ui: &AppWindow, b: Image) {
    ui.set_now_blur_peak(b.to_rgba8().map_or(0.0, |px| blur_peak(px.as_bytes())));
    ui.set_now_blur(b);
}

/// Görüntünün %95'lik dilimdeki ışıklılığı, eş parlaklıktaki gri tonu olarak (0..1).
fn blur_peak(rgba: &[u8]) -> f32 {
    let mut lum: Vec<f32> = rgba
        .chunks_exact(4)
        .map(|p| {
            let l = |v: u8| (v as f32 / 255.0).powf(2.2);
            0.2126 * l(p[0]) + 0.7152 * l(p[1]) + 0.0722 * l(p[2])
        })
        .collect();
    if lum.is_empty() {
        return 0.0;
    }
    let k = (lum.len() - 1) * 95 / 100;
    let (_, v, _) = lum.select_nth_unstable_by(k, f32::total_cmp);
    v.powf(1.0 / 2.2)
}

/// Ortam zemini renkleri: kapak paleti; yoksa vurgu renginden türetilir (Slint tarafı).
fn set_ambience(ui: &AppWindow, pal: Option<[Color; 3]>) {
    match pal {
        Some(p) => {
            ui.set_amb_c1(p[0]);
            ui.set_amb_c2(p[1]);
            ui.set_amb_c3(p[2]);
            ui.set_has_amb(true);
        }
        None => ui.set_has_amb(false),
    }
    refresh_amb_discs(ui);
}

thread_local! {
    static AMB_DISC: Vec<u8> = ambience::disc_rgba();
    static AMB_LAST: std::cell::Cell<[u32; 3]> = const { std::cell::Cell::new([u32::MAX; 3]) };
}

/// Zemin renkleri (amb1..3, palet ya da vurgudan) değişince boyalı diskleri yeniden üret.
fn refresh_amb_discs(ui: &AppWindow) {
    let cols = [ui.get_amb1(), ui.get_amb2(), ui.get_amb3()];
    let key = cols.map(|c| c.as_argb_encoded());
    if AMB_LAST.with(|l| l.get()) == key {
        return;
    }
    AMB_LAST.with(|l| l.set(key));
    let imgs: Vec<Image> = AMB_DISC.with(|base| {
        cols.iter()
            .map(|c| {
                let px = ambience::tinted_disc(base, (c.red(), c.green(), c.blue()));
                Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&px, ambience::DISC, ambience::DISC))
            })
            .collect()
    });
    ui.set_amb_d1(imgs[0].clone());
    ui.set_amb_d2(imgs[1].clone());
    ui.set_amb_d3(imgs[2].clone());
}

// ---------- Oynatma ----------

/// MPRIS'e ileri/geri durumunu bildir.
fn mpris_caps() {
    with_state(|st| {
        let next = st.index.is_some_and(|i| i + 1 < st.queue.len()) || (st.index.is_some() && st.settings.autoradio);
        st.mpris.send(mpris::Msg::Caps { next, prev: st.index.is_some() });
    });
}

fn yt_oauth_ready() -> bool {
    // Çözücü token'ı kendi klasörüne (önbellek) yazar; v0.5.0 burada veri klasörüne bakıyordu ve
    // YTM'yi hiç bağlı saymıyordu (harmanlama, dinleme ve beğeni gönderimi hiç çalışmadı).
    // Y14: token kasadaysa dosya yoktur. Ana iş parçacığında kasaya (D-Bus, kilit penceresi) gidilmez:
    // açılıştaki arka plan ısıtması belleğe aldıktan sonra burada görünür.
    paths::cache_dir().join("yt-oauth.json").exists() || secrets::cached(resolve::OAUTH_SECRET).is_some()
}

/// İsteğe bağlı çerez oturumu (YTM geçmişi için). Çözücü OAuth token'ının yanına yazar.
fn yt_cookie_ready() -> bool {
    paths::cache_dir().join("yt-cookies.json").exists()
}

fn apply_cookie_status(ui: &AppWindow, d: &serde_json::Value) {
    let on = d.get("connected").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let account = d.get("account").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
    let via_login = d.get("via").and_then(serde_json::Value::as_str) == Some("login");
    let src = match d.get("browser").and_then(serde_json::Value::as_str).unwrap_or("") {
        "" if via_login => tr!("Vynz girişi"),
        "" => tr!("yapıştırılan çerez"),
        "firefox" => "Firefox".into(),
        "zen" => "Zen".into(),
        "chrome" => "Chrome".into(),
        "edge" => "Edge".into(),
        "brave" => "Brave".into(),
        b => b.to_string(),
    };
    ui.set_yt_cookie_on(on);
    ui.set_yt_cookie_account(account.into());
    ui.set_yt_cookie_src(if on { src.into() } else { "".into() });
    ui.set_yt_cookie_pick(false);
}

/// Kasadaki YTM çerezinin adı (bkz. secrets.rs).
const YT_COOKIE_SECRET: &str = "yt-cookie";

/// Dinleme/beğeni isteğine eklenecek kasadaki çerez (çerez oturumu yoksa kasaya hiç sorulmaz).
fn vault_cookie() -> Option<String> {
    // Ana iş parçacığından çağrılır: yalnız bellek (açılışta arka planda kasadan ısıtılır).
    if yt_cookie_ready() { secrets::cached(YT_COOKIE_SECRET) } else { None }
}

/// v0.5.2-0.5.3'te yapıştırılan çerez yt-cookies.json'da düz duruyordu: kasaya taşı, dosyada işaret bırak.
/// Kasa yoksa dosyaya dokunma (çerez çalışmaya devam etsin).
fn migrate_cookie_to_vault() {
    let path = paths::cache_dir().join("yt-cookies.json");
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let Ok(mut cfg) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    if cfg.get("mode").and_then(serde_json::Value::as_str) != Some("text") {
        return;
    }
    let Some(cookie) = cfg.get("cookie").and_then(serde_json::Value::as_str).map(str::to_string) else { return };
    if cookie.is_empty() || secrets::set(YT_COOKIE_SECRET, &cookie).is_err() {
        return;
    }
    if let Some(o) = cfg.as_object_mut() {
        o.remove("cookie");
        o.insert("external".into(), serde_json::Value::Bool(true));
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, cfg.to_string()).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Y15: Vynz içinde giriş yardımcısı. `VYNZ_LOGIN_BIN` ya da Vynz ile aynı klasördeki `vynz-login`.
fn login_helper() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("VYNZ_LOGIN_BIN") {
        return Some(p.into()).filter(|p: &std::path::PathBuf| p.is_file());
    }
    let name = if cfg!(windows) { "vynz-login.exe" } else { "vynz-login" };
    std::env::current_exe().ok()?.parent().map(|d| d.join(name)).filter(|p| p.is_file())
}

/// Giriş penceresini aç; dönüş: Ok(Some(çerez)), Ok(None) kapatıldı, Err açılamadı.
fn run_login_helper(bin: &std::path::Path) -> Result<Option<String>, String> {
    use std::io::BufRead;
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("--title").arg(tr!("Vynz · YouTube Music girişi"));
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut line = String::new();
    if let Some(out) = child.stdout.take() {
        let _ = std::io::BufReader::new(out).read_line(&mut line);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(line.trim()).map_err(|_| {
        // Linux'ta en sık neden: WebKitGTK yok (yardımcı kütüphane yüklenemeden çıkar).
        if cfg!(target_os = "linux") && !status.success() {
            format!("yardımcı çalışmadı ({status}); webkit2gtk-4.1 kurulu mu?")
        } else {
            format!("yardımcı yanıt vermedi ({status})")
        }
    })?;
    if let Some(c) = v.get("cookie").and_then(serde_json::Value::as_str) {
        return Ok(Some(c.to_string()));
    }
    if v.get("cancel").is_some() {
        return Ok(None);
    }
    Err(v.get("error").and_then(serde_json::Value::as_str).unwrap_or("bilinmeyen hata").to_string())
}

/// Y7: yaş kısıtlı içerikte yt-dlp'ye verilecek çerez oturumu (tarayıcı adı ya da kasadaki çerez).
/// Arka plan iş parçacığından çağır (kasa okuması olabilir).
fn age_auth() -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(paths::cache_dir().join("yt-cookies.json")).ok()?;
    let cfg: serde_json::Value = serde_json::from_str(&text).ok()?;
    match cfg.get("mode").and_then(serde_json::Value::as_str) {
        Some("browser") => cfg.get("browser").and_then(serde_json::Value::as_str).map(|b| serde_json::json!({"browser": b})),
        Some("text") => {
            let c = if cfg.get("external").and_then(serde_json::Value::as_bool) == Some(true) {
                secrets::get(YT_COOKIE_SECRET)
            } else {
                cfg.get("cookie").and_then(serde_json::Value::as_str).map(str::to_string)
            };
            c.filter(|c| !c.is_empty()).map(|c| serde_json::json!({"cookie": c}))
        }
        _ => None,
    }
}

fn yt_cookie_set(ui: &AppWindow, req: serde_json::Value) {
    if ui.get_yt_cookie_busy() {
        return;
    }
    ui.set_yt_cookie_busy(true);
    let browser_mode = req.get("mode").and_then(serde_json::Value::as_str) == Some("browser");
    let res = with_state(|st| st.resolver.clone());
    let w = ui.as_weak();
    thread::spawn(move || {
        let out = res.request_sync(req, Prio::Now);
        // Yapıştırılan çerez kasaya (Y14); kasa yoksa yalnız bu oturum bellekte kalır.
        let vault_err = out
            .as_ref()
            .ok()
            .and_then(|d| d.get("cookie").and_then(serde_json::Value::as_str))
            .and_then(|c| secrets::set(YT_COOKIE_SECRET, c).err());
        let status = res.request_sync(serde_json::json!({"op": "yt_cookie_status"}), Prio::Now).ok();
        res.set_auth(age_auth());
        let _ = w.upgrade_in_event_loop(move |ui| {
            ui.set_yt_cookie_busy(false);
            if let Some(e) = &vault_err {
                eprintln!("kasa: {e}");
            }
            match out {
                Ok(d) if d.get("ok").and_then(serde_json::Value::as_bool) == Some(true) => {
                    if let Some(s) = status {
                        apply_cookie_status(&ui, &s);
                    }
                    let account = d.get("account").and_then(serde_json::Value::as_str).unwrap_or("");
                    if vault_err.is_some() {
                        toast(&ui, &tr!("YTM geçmişi bağlandı: {}. Sistem kasası kullanılamadı; çerez yalnız Vynz kapanana kadar tutulur", account));
                    } else {
                        toast(&ui, &tr!("YTM geçmişi bağlandı: {}", account));
                    }
                }
                Ok(d) => {
                    let err = d.get("error").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                    let code = d.get("code").and_then(serde_json::Value::as_str).unwrap_or("");
                    let msg = match code {
                        "no_session" => tr!("Bu çerezlerde YouTube oturumu yok: tarayıcıda music.youtube.com'a giriş yap"),
                        "invalid" => tr!("YouTube oturumu geçersiz ya da süresi dolmuş"),
                        "empty" => tr!("Çerez bulunamadı"),
                        "zen" => tr!("Zen profili bulunamadı"),
                        _ if browser_mode => tr!("Tarayıcıdan okunamadı: {}", err),
                        _ => tr!("Çerez kabul edilmedi: {}", err),
                    };
                    toast(&ui, &msg);
                }
                Err(e) => toast(&ui, &tr!("Çerez kabul edilmedi: {}", e)),
            }
        });
    });
}

fn yt_scrobble_if_enabled(st: &State, t: &TrackInfo, played: f32) {
    if t.source == Source::Ytm && !t.id.is_empty() && played >= 30.0 && st.settings.yt_sync_back && yt_cookie_ready() {
        st.resolver.request(
            serde_json::json!({"op": "yt_scrobble", "id": t.id, "cookie": vault_cookie()}),
            Prio::Maybe,
            Box::new(|_| {}),
        );
    }
}

fn yt_rate_if_enabled(st: &State, t: &TrackInfo, rating: &'static str) {
    if t.source == Source::Ytm && !t.id.is_empty() && st.settings.yt_sync_back && (yt_oauth_ready() || yt_cookie_ready()) {
        st.resolver.request(
            serde_json::json!({"op": "yt_rate", "id": t.id, "rating": rating, "cookie": vault_cookie()}),
            Prio::Maybe,
            Box::new(|_| {}),
        );
    }
}

/// İlk YouTube bağlamasında (veya kullanıcı istediğinde) YTM geçmişi/beğenilerinden
/// tohum çekip mevcut Vynz algoritmasıyla (ezmeden) harmanlar.
/// Sağ alttaki ilerleme kartını göster/güncelle (total 0 = belirsiz süre).
fn task_show(ui: &AppWindow, title: &str, detail: &str, done: i32, total: i32) {
    ui.set_task_title(title.into());
    ui.set_task_detail(detail.into());
    ui.set_task_done(done);
    ui.set_task_total(total);
    ui.set_task_active(true);
}

fn task_end(ui: &AppWindow) {
    ui.set_task_active(false);
}

/// Aktarılan listeleri ekle; aynı kaynaktan daha önce aktarılmış liste varsa şarkılarını yenile
/// (adı, kapağı ve kenar çubuğu tercihi korunur). (yeni, güncellenen) sayısını döner.
fn upsert_playlists(st: &mut State, lists: Vec<library::Playlist>) -> (usize, usize) {
    let (mut new_n, mut upd_n) = (0, 0);
    for p in lists {
        let k = library::origin_key(&p.origin);
        if let Some(old) = st.playlists.iter_mut().find(|o| !k.is_empty() && library::origin_key(&o.origin) == k) {
            old.tracks = p.tracks;
            if old.image.is_empty() {
                old.image = p.image;
            }
            upd_n += 1;
        } else {
            st.playlists.push(p);
            new_n += 1;
        }
    }
    if new_n + upd_n > 0 {
        let _ = library::save(&st.playlists);
    }
    (new_n, upd_n)
}

/// YTM beğenileri her zaman Beğendiklerim'e katılır (ayrı liste açılmaz). Eski sürümlerin
/// açtığı "Beğendiğim şarkılar" (LM) listesi de bu sırada kaldırılır.
/// Eklenen beğeni sayısını döndürür; bildirimi çağıran gösterir.
fn merge_yt_likes(ui: &AppWindow, pl: library::Playlist) -> usize {
    let (n, removed) = with_state(|st| {
        let n = st.history.add_likes(&pl.tracks);
        let before = st.playlists.len();
        st.playlists.retain(|p| library::origin_key(&p.origin) != "yt:LM");
        let removed = before - st.playlists.len();
        if removed > 0 {
            st.current_pl = None;
            let _ = library::save(&st.playlists);
        }
        (n, removed)
    });
    refresh_liked(ui);
    if removed > 0 {
        ui.set_current_playlist(-1);
        if ui.get_view() == "playlist" {
            ui.set_view("library".into());
        }
        refresh_playlists(ui);
    }
    n
}

fn blend_ytm_algorithm(ui: &AppWindow, force: bool) {
    let should = with_state(|st| (force || st.settings.yt_seed_count == 0 || st.settings.yt_seeds.is_empty()) && yt_oauth_ready());
    if !should {
        return;
    }
    let res = with_state(|st| st.resolver.clone());
    let weak = ui.as_weak();
    thread::spawn(move || {
        let d = match res.request_sync(serde_json::json!({"op": "yt_seed_profile"}), Prio::Soon) {
            Ok(d) => d,
            Err(e) => {
                if force {
                    let _ = weak.upgrade_in_event_loop(move |ui| toast(&ui, &tr!("YouTube Music zevki alınamadı: {}", e)));
                }
                return;
            }
        };
        let tracks: Vec<TrackInfo> = d
            .get("tracks")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| {
                        let id = t.get("id")?.as_str()?.to_string();
                        let title = t.get("title").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        let artist = t.get("artist").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        let album = t.get("album").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        let duration = t.get("duration").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
                        let thumb = t.get("thumb").and_then(serde_json::Value::as_str).map(sources::ytm::big_thumb).unwrap_or_default();
                        Some(TrackInfo { source: Source::Ytm, id, title, artist, album, duration, thumb, url: None })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let found = tracks.len() as u32;
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if found == 0 {
                // Boş sonuç harmanlandı sayılmaz; bir sonraki açılışta yeniden denenir.
                if force {
                    toast(&ui, &tr!("YouTube Music'te harmanlanacak beğeni ya da liste bulunamadı"));
                }
                return;
            }
            let first_time = with_state(|st| st.settings.yt_seeds.is_empty());
            let added = with_state(|st| {
                // Kullanıcının kendi seçtiği örneklere (taste_tracks) karıştırılmaz; tohum seçerken
                // `taste_pool` ikisini harmanlar.
                let old: HashSet<String> = st.settings.yt_seeds.iter().chain(&st.settings.taste_tracks).map(TrackInfo::key).collect();
                let n = tracks.iter().filter(|t| !old.contains(&t.key())).count();
                st.settings.yt_seeds = tracks;
                st.settings.yt_seeded = true;
                st.settings.yt_seed_count = found;
                st.settings.tastes_done = true;
                let _ = st.settings.save();
                n
            });
            let _ = std::fs::remove_file(home_cache());
            ui.set_yt_seed_count(found as i32);
            refresh_taste_summary(&ui);
            load_home(&ui);
            if added > 0 || first_time {
                toast(&ui, &tr!("YouTube Music zevkin harmanlandı: ana sayfada \"YouTube Music zevkinden\" bölümüne bak"));
            } else if force {
                toast(&ui, &tr!("YouTube Music zevkin zaten Vynz algoritmanda"));
            }
        });
    });
}

/// Önceki parçanın dinlemesini geçmişe yaz, yenisini başlat.
fn start_listen(t: Option<&TrackInfo>) {
    with_state(|st| {
        if let Some((prev, played, _)) = st.listen.take() {
            dbg(&format!("dinleme: {} {:.0} sn", prev.key(), played));
            yt_scrobble_if_enabled(st, &prev, played);
            let src = std::mem::take(&mut st.listen_src);
            st.history.record(prev, played, (!src.is_empty()).then_some(src));
        }
        st.listen_src = t.map(|t| st.track_src.get(&t.key()).unwrap_or(&st.queue_src).clone()).unwrap_or_default();
        st.listen = t.map(|t| (t.clone(), 0.0, 0.0));
    });
}

/// Çalan ve sıradaki şarkının büyük kapağı + bulanık zemin/hale sürümlerini iste.
fn request_big(st: &mut State, t: &TrackInfo) {
    let k = t.key();
    remember_thumb(&k, &t.thumb);
    if t.thumb.is_empty() {
        return;
    }
    let ready = BIGS.with(|b| b.borrow().contains_key(&k))
        && BLURS.with(|b| b.borrow().contains_key(&k))
        && BLUR2S.with(|b| b.borrow().contains_key(&k));
    if ready {
        return;
    }
    let key = format!("B|{k}");
    if st.requested.insert(key.clone()) {
        send_art_job(&st.art_hot, key, t.thumb.clone());
    }
}

thread_local! {
    /// Yeni şarkının zemini gelmezse öncekini kaldıran sayaç.
    static STALE_BG: Timer = Timer::default();
}

/// Çalan şarkının kapağı gelmedi (yok ya da ağ hatası): önceki şarkıdan kalan zemini ve rengi bırak.
fn clear_stale_bg(ui: &AppWindow, key: &str) {
    if !ui.get_has_now() || ui.get_now().key != key {
        return;
    }
    if !BLURS.with(|b| b.borrow().contains_key(key)) {
        ui.set_has_blur(false);
        ui.set_has_blur2(false);
        set_ambience(ui, None);
    }
    let known = ACCENTS.with(|a| a.borrow().contains_key(key)) || ARTS.with(|a| a.borrow().contains_key(key));
    if !known {
        set_cover_accent(ui, NEUTRAL);
    }
}

fn set_now_ui(ui: &AppWindow, t: &TrackInfo, i: usize) {
    // "Bu şarkıyı tekrarla" şarkıya bağlı: başka şarkıya geçilince kapanır.
    let prev = ui.get_now().key.to_string();
    if !prev.is_empty() && prev != t.key() && ui.get_repeat_mode() == 2 {
        let mode = with_state(|st| {
            st.repeat = 0;
            st.player.send(Cmd::LoopFile(false));
            st.settings.repeat_mode = 0;
            let _ = st.settings.save();
            st.mpris.send(mpris::Msg::Loop(0));
            st.repeat
        });
        ui.set_repeat_mode(mode);
    }
    start_listen(Some(t));
    with_state(|st| {
        st.load_at = Some(std::time::Instant::now());
        st.progressed = false;
    });
    with_state(|st| {
        st.mpris.send(mpris::Msg::Track {
            key: t.key(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            art: t.thumb.clone(),
            length: t.duration as f64,
        });
        st.mpris.send(mpris::Msg::Playing(true));
    });
    mpris_caps();
    with_state(|st| {
        request_big(st, t);
        // Sıradaki şarkı için bulanık zemin ve küçük kapak önceden hazır olsun.
        if let Some(next) = st.queue.get(i + 1).cloned() {
            request_big(st, &next);
            request_art(st, &next);
        }
    });
    ui.set_liked(with_state(|st| st.history.is_liked(&t.key())));
    ui.set_has_now(true);
    let mut nt = ui_track(t);
    if let Some(big) = BIGS.with(|b| b.borrow().get(&t.key()).cloned()) {
        nt.art = big;
        nt.has_art = true;
    }
    ui.set_now(nt);
    ui.set_queue_index(i as i32);
    ui.set_position(with_state(|st| st.pending_start) as f32);
    ui.set_duration(t.duration);
    ui.set_playing(true);
    update_viz(ui);
    let accent = ACCENTS
        .with(|a| a.borrow().get(&t.key()).copied())
        .or_else(|| ARTS.with(|a| a.borrow().get(&t.key()).map(|(_, c)| *c)));
    if let Some(c) = accent {
        set_cover_accent(ui, c);
    }
    update_next_accent(ui);
    // Doğrudan seçilen şarkının zemini henüz hazır olmayabilir ("Sonraki"de önceden hazırlanır): eskisi
    // yenisi gelene kadar kalır ki araya boşluk girmeden yumuşak geçilsin. Gelmezse `clear_stale_bg`.
    let blur = BLURS.with(|b| b.borrow().get(&t.key()).cloned());
    let palette = PALETTES.with(|m| m.borrow().get(&t.key()).copied());
    let ready = blur.is_some() && accent.is_some();
    if let Some(b) = blur {
        set_now_blur(ui, b);
        ui.set_has_blur(true);
    }
    if let Some(b) = BLUR2S.with(|b| b.borrow().get(&t.key()).cloned()) {
        ui.set_now_blur2(b);
        ui.set_has_blur2(true);
    }
    if palette.is_some() {
        set_ambience(ui, palette);
    }
    STALE_BG.with(|timer| {
        timer.stop();
        if ready {
            return;
        }
        if t.thumb.is_empty() {
            clear_stale_bg(ui, &t.key());
            return;
        }
        let (weak, key) = (ui.as_weak(), t.key());
        timer.start(TimerMode::SingleShot, Duration::from_secs(5), move || {
            if let Some(ui) = weak.upgrade() {
                clear_stale_bg(&ui, &key);
            }
        });
    });
    schedule_visible_art(ui);
    request_lyrics(ui, t);
    render_lyrics(ui);
    save_session(ui);
}

// ---------- Sözler ----------

enum LyricsEntry {
    Found(lyrics::Lyrics),
    Instrumental,
    NotFound,
}

impl LyricsEntry {
    fn as_lyrics(&self) -> Option<&lyrics::Lyrics> {
        match self {
            Self::Found(l) => Some(l),
            Self::Instrumental | Self::NotFound => None,
        }
    }
}

const LYRIC_RETRY_DELAYS_SECS: [u64; 3] = [5, 20, 60];

fn reset_lyr_retry(st: &mut State) {
    st.lyr_error = None;
    st.lyr_retry_attempt = 0;
    st.lyr_retry_timer.stop();
}

fn request_lyrics(ui: &AppWindow, t: &TrackInfo) {
    let key = t.key();
    let should_start = with_state(|st| {
        if st.lyr_error.as_deref() != Some(key.as_str()) {
            reset_lyr_retry(st);
        }
        !st.lyrics.contains_key(&key) && st.lyr_pending.insert(key.clone())
    });
    if !should_start {
        return;
    }
    let t_bg = t.clone();
    let weak = ui.as_weak();
    let weak_prog = weak.clone();
    let key_prog = key.clone();
    thread::spawn(move || {
        let on_prog = move |partial: lyrics::Lyrics| {
            let k = key_prog.clone();
            let _ = weak_prog.upgrade_in_event_loop(move |ui| {
                let upgraded = with_state(|st| {
                    let allow = match st.lyrics.get(&k) {
                        None => true,
                        Some(LyricsEntry::Found(prev)) => partial.is_upgrade_over(prev),
                        Some(_) => false,
                    };
                    if allow {
                        st.lyrics.insert(k.clone(), LyricsEntry::Found(partial));
                        st.translations.retain(|(tk, _), _| *tk != k);
                    }
                    allow
                });
                if upgraded && ui.get_now().key == k {
                    render_lyrics(&ui);
                }
            });
        };
        let outcome = lyrics::resolve(&t_bg, Some(&on_prog));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let mut schedule_retry: Option<u64> = None;
            with_state(|st| {
                st.lyr_pending.remove(&key);
                match outcome {
                    lyrics::FetchOutcome::Found(ly) => {
                        dbg(&format!("sözler {key}: bulundu ({}, synced={})", ly.source, ly.synced));
                        if st.lyr_error.as_deref() == Some(key.as_str()) {
                            reset_lyr_retry(st);
                        }
                        let replace = match st.lyrics.get(&key) {
                            None => true,
                            Some(LyricsEntry::Found(prev)) => ly.is_upgrade_over(prev),
                            Some(_) => true,
                        };
                        if replace {
                            st.lyrics.insert(key.clone(), LyricsEntry::Found(ly));
                            // Çeviri satır sırasına bağlı: söz değişince eskisi yanlış satıra düşer.
                            st.translations.retain(|(tk, _), _| *tk != key);
                        }
                    }
                    lyrics::FetchOutcome::Instrumental => {
                        dbg(&format!("sözler {key}: enstrümantal"));
                        if st.lyr_error.as_deref() == Some(key.as_str()) {
                            reset_lyr_retry(st);
                        }
                        st.lyrics.insert(key.clone(), LyricsEntry::Instrumental);
                    }
                    lyrics::FetchOutcome::NotFound => {
                        dbg(&format!("sözler {key}: yok"));
                        if st.lyr_error.as_deref() == Some(key.as_str()) {
                            reset_lyr_retry(st);
                        }
                        st.lyrics.insert(key.clone(), LyricsEntry::NotFound);
                    }
                    lyrics::FetchOutcome::TransientError(err) => {
                        dbg(&format!("sözler {key}: bağlantı hatası ({err})"));
                        // Bağlantı hatası oturum belleğine kalıcı yazılmaz; yalnız çalan şarkıda gösterilir.
                        if ui.get_now().key == key {
                            st.lyr_error = Some(key.clone());
                            let idx = st.lyr_retry_attempt as usize;
                            if idx < LYRIC_RETRY_DELAYS_SECS.len() {
                                st.lyr_retry_attempt += 1;
                                schedule_retry = Some(LYRIC_RETRY_DELAYS_SECS[idx]);
                            }
                        }
                    }
                }
            });
            if ui.get_now().key == key {
                render_lyrics(&ui);
                if let Some(secs) = schedule_retry {
                    let weak_r = ui.as_weak();
                    let retry_key = key.clone();
                    with_state(|st| {
                        st.lyr_retry_timer.start(
                            slint::TimerMode::SingleShot,
                            std::time::Duration::from_secs(secs),
                            move || {
                                let Some(ui) = weak_r.upgrade() else { return };
                                if ui.get_now().key != retry_key {
                                    return;
                                }
                                let track = with_state(|st| {
                                    if st.lyr_error.as_deref() != Some(retry_key.as_str()) {
                                        return None;
                                    }
                                    st.index.and_then(|i| st.queue.get(i)).filter(|tr| tr.key() == retry_key).cloned()
                                });
                                if let Some(tr) = track {
                                    request_lyrics(&ui, &tr);
                                    render_lyrics(&ui);
                                }
                            },
                        );
                    });
                }
            }
        });
    });
}

fn retry_current_lyrics(ui: &AppWindow) {
    let track = with_state(|st| {
        let tr = st.index.and_then(|i| st.queue.get(i)).cloned()?;
        let key = tr.key();
        st.lyrics.remove(&key);
        st.lyr_pending.remove(&key);
        reset_lyr_retry(st);
        Some(tr)
    });
    if let Some(tr) = track {
        lyrics::clear_cache_entry(&tr);
        request_lyrics(ui, &tr);
        render_lyrics(ui);
    }
}

fn offsets_path() -> std::path::PathBuf {
    paths::data_dir().join("lyric-offsets.json")
}

fn load_offsets() -> HashMap<String, f32> {
    std::fs::read(offsets_path()).ok().and_then(|r| serde_json::from_slice(&r).ok()).unwrap_or_default()
}

/// Söz kaymalarını UI iş parçacığını bloklamadan, sırayı bozmadan atomik olarak diske yazar.
fn save_offsets_async(offsets: &HashMap<String, f32>) {
    static TX: std::sync::OnceLock<std::sync::mpsc::Sender<Vec<u8>>> = std::sync::OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            while let Ok(mut bytes) = rx.recv() {
                // Art arda hızlı basışlarda yalnızca son hâli diske yaz.
                while let Ok(newer) = rx.try_recv() {
                    bytes = newer;
                }
                let _ = paths::write_atomic(&offsets_path(), &bytes);
            }
        });
        tx
    });
    if let Ok(bytes) = serde_json::to_vec(offsets) {
        let _ = tx.send(bytes);
    }
}

/// Sözler ekranı açıkken saniyede ~20 kez: son konumdan geçen süreyi ekleyerek akıcı dolum.
fn lyric_tick(ui: &AppWindow) {
    if !ui.get_playing() || ui.get_buffering() {
        return;
    }
    let (p, at) = with_state(|st| st.last_pos);
    let pos = p + at.elapsed().as_secs_f32().min(0.6);
    update_lyrics(ui, pos);
}

const TR_TARGET: [&str; 3] = ["", "tr", "en"];

/// Çeviri açıksa ve henüz yoksa arka planda iste.
fn request_translation(ui: &AppWindow) {
    let mode = ui.get_lyrics_translate();
    if mode <= 0 {
        return;
    }
    let key = ui.get_now().key.to_string();
    let lines = with_state(|st| {
        let k = (key.clone(), mode);
        if st.translations.contains_key(&k) || st.tr_pending.contains(&k) {
            return None;
        }
        let l = st.lyrics.get(&key)?.as_lyrics()?;
        st.tr_pending.insert(k);
        Some(l.lines.iter().map(|x| x.text.clone()).collect::<Vec<_>>())
    });
    let Some(lines) = lines else { return };
    ui.set_lyric_tr_note(tr!("Çevriliyor…").into());
    let weak = ui.as_weak();
    thread::spawn(move || {
        let res = lyrics::translate(&lines, TR_TARGET[mode as usize]).ok();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            with_state(|st| {
                st.tr_pending.remove(&(key.clone(), mode));
                // Çeviri sürerken söz zamanlı sürüme yükseldiyse sonuç eski satırlara ait: at, çizim yeniden ister.
                let current = st
                    .lyrics
                    .get(&key)
                    .and_then(LyricsEntry::as_lyrics)
                    .is_some_and(|l| l.lines.iter().map(|x| &x.text).eq(lines.iter()));
                if current {
                    st.translations.insert((key.clone(), mode), res);
                }
            });
            if ui.get_now().key == key.as_str() {
                render_lyrics(&ui);
            }
        });
    });
}

/// Söz kelimeleri arasındaki boşluk. Modern stilde (Jakarta, eksi harf aralığı) düz boşluk
/// ~0.14em kalıyor ve kelimeler birbirine yapışık görünüyor; ince boşluk (U+2009) eklenince ~0.3em.
/// Pasif satır metni ve etkin satırın kelime aralığı aynı dizgeden hesaplanır (satır zıplamasın).
fn lyric_joiner(style: i32) -> &'static str {
    if style == 0 { "\u{2009} " } else { " " }
}

/// A9B&9C: Parantezli arka vokal satırı tespiti ("(ooh)", "（yeah）").
fn is_backing_vocal(s: &str) -> bool {
    let t = s.trim();
    if t.chars().count() < 3 {
        return false;
    }
    (t.starts_with('(') && t.ends_with(')')) || (t.starts_with('（') && t.ends_with('）'))
}

/// Çalan şarkının söz durumunu baştan kur.
fn render_lyrics(ui: &AppWindow) {
    let key = ui.get_now().key.to_string();
    let style = ui.get_lyrics_style();
    let mode = ui.get_lyrics_translate();
    let credit = with_state(|st| st.lyrics.get(&key).and_then(LyricsEntry::as_lyrics).and_then(|l| l.credit.clone()));
    ui.set_lyric_credit_user(credit.as_ref().map(|c| c.user.as_str()).unwrap_or("").into());
    ui.set_has_lyric_credit(credit.is_some());
    let (state, source, lines, offset, note) = with_state(|st| {
        st.lyr_line = None;
        st.lyr_spoken = usize::MAX;
        st.lyr_seg = None;
        st.lyr_hi = 0.0;
        st.lyr_force = true;
        let offset = st.lyr_offsets.get(&key).copied().unwrap_or(0.0);
        // Çeviri satırları ve not
        let (trs, note): (Vec<String>, String) = if mode <= 0 {
            (Vec::new(), String::new())
        } else {
            match st.translations.get(&(key.clone(), mode)) {
                Some(Some((src, v))) if v.is_empty() => (Vec::new(), if src == "tr" { tr!("Şarkı zaten Türkçe") } else { tr!("Şarkı zaten bu dilde") }),
                Some(Some((_, v))) => (v.clone(), String::new()),
                Some(None) => (Vec::new(), tr!("Çeviri alınamadı")),
                None => (Vec::new(), tr!("Çevriliyor…")),
            }
        };
        let join = lyric_joiner(style);
        let mk = |l: &lyrics::Lyrics| -> Vec<LyricLine> {
            let song_rtl = lyrics::song_rtl(l);
            l.lines.iter().enumerate().map(|(i, x)| (i, x, lyrics::line_rtl(&x.text, song_rtl))).map(|(i, x, rtl)| LyricLine {
                text: lyrics::with_dir_mark(&x.text.split_whitespace().collect::<Vec<_>>().join(join), rtl).into(),
                tr: trs.get(i).filter(|t| !t.is_empty() && **t != x.text).map(|t| t.as_str().into()).unwrap_or_default(),
                rtl,
                t: x.t,
                state: 1,
                dist: 9,
                backing: is_backing_vocal(&x.text),
                duet: x.duet,
            }).collect()
        };
        match st.lyrics.get(&key) {
            None => {
                let s = if st.lyr_pending.contains(&key) {
                    1
                } else if st.lyr_error.as_deref() == Some(key.as_str()) {
                    5
                } else {
                    0
                };
                (s, String::new(), Vec::new(), offset, String::new())
            }
            Some(LyricsEntry::Instrumental | LyricsEntry::NotFound) => (4, String::new(), Vec::new(), offset, String::new()),
            Some(LyricsEntry::Found(l)) => (if l.synced { 2 } else { 3 }, l.source.clone(), mk(l), offset, note),
        }
    });
    ui.set_lyric_state(state);
    ui.set_lyric_source(source.into());
    ui.set_lyric_offset(offset);
    ui.set_lyric_tr_note(note.into());
    if state == 3 {
        ui.set_lyric_plain(ModelRc::new(VecModel::from(lines.clone())));
        ui.set_lyric_lines(ModelRc::new(VecModel::from(Vec::<LyricLine>::new())));
    } else {
        ui.set_lyric_plain(ModelRc::new(VecModel::from(Vec::<LyricLine>::new())));
        ui.set_lyric_lines(ModelRc::new(VecModel::from(lines)));
    }
    ui.set_lyric_active(-1);
    ui.set_lyric_gap(-1.0);
    ui.set_lyric_rows(ModelRc::new(VecModel::from(Vec::<LyricRow>::new())));
    update_lyrics(ui, ui.get_position());
    if state >= 2 && state <= 3 {
        request_translation(ui);
    }
}

/// Kelime dolumu ve satır geçişi biraz önden gelsin (Better Lyrics ile aynı: 150 / 115 ms).
const WORD_LEAD: f32 = 0.15;
const LINE_LEAD: f32 = 0.115;

/// Konuma göre etkin satırı, kelime dolumunu ve müzik arasını güncelle (yalnız değişenler).
/// Dolum Slint'te akar: burada yalnız hece/kelime sınırlarında "şu dolum noktasına şu sürede var" yazılır.
/// Duraklatılmışken (`hold`) dolum bulunduğu yerde durur.
fn update_lyrics(ui: &AppWindow, pos: f32) {
    if ui.get_lyric_state() != 2 {
        return;
    }
    let hold = !ui.get_playing() || ui.get_buffering();
    let key = ui.get_now().key.to_string();
    let style = ui.get_lyrics_style();
    let px = measure::font_size(style, ui.get_lyrics_size());
    // Satır genişliği: Slint'in pasif satırları kaydırdığı genişlikle aynı (1 px pay);
    // kelime arası yazı tipinin gerçek boşluk genişliği, böylece satır etkin olunca zıplamaz.
    let max = (ui.get_lyric_area() - 1.0).max(160.0);
    let word_gap = measure::width(style, lyric_joiner(style), px);
    ui.set_lyric_word_gap(word_gap);
    enum Change {
        None,
        Line { idx: Option<usize>, rows: Vec<Vec<LyricWord>> },
        Words(lyrics::Progress),
    }
    let (change, gap) = with_state(|st| {
        let offset = st.lyr_offsets.get(&key).copied().unwrap_or(0.0);
        let Some(LyricsEntry::Found(l)) = st.lyrics.get(&key) else { return (Change::None, None) };
        // Ses saati (mpv time-pos) ve olay sırası yüzünden konum birkaç on ms geri gelebilir;
        // bu, etkin kelimeyi "sırada"ya düşürüp dolumu baştan başlatıyordu. Küçük geri
        // sıçramalar yok sayılır, gerçek geri sarma (≥ 0.4 sn) kabul edilir.
        let pos = if pos < st.lyr_hi && st.lyr_hi - pos < 0.4 { st.lyr_hi } else { pos };
        st.lyr_hi = pos;
        let p = pos + offset;
        let gap = lyrics::gap(l, p);
        let pr = lyrics::progress(l, p + LINE_LEAD, p + WORD_LEAD);
        let idx = pr.map(|x| x.idx);
        let seg = pr.map(|x| (x.spoken, (x.target * 1000.0) as i32, hold));
        if idx != st.lyr_line || st.lyr_force {
            st.lyr_force = false;
            st.lyr_line = idx;
            // Yeni satırın kelimeleri yeni öğe olarak doğar; Slint ilk değeri canlandırmaz.
            // Etkin kelime hedef dolumla doğarsa bir anda dolu görünür (ilk kelime hatası).
            // Bu yüzden şimdiki dolumla, süresiz kur; hedefi bir sonraki tıkta (50 ms) yaz.
            st.lyr_seg = None;
            let _ = seg;
            let rows = match (idx, pr) {
                (Some(i), Some(pr)) => {
                    let line = &l.lines[i];
                    let ws: Vec<&str> = line.text.split_whitespace().collect();
                    let spans = lyrics::word_spans(line);
                    let row_of = measure::wrap(&ws, word_gap, max, |w| {
                        if measure::covers(style, w) {
                            measure::width(style, w, px)
                        } else {
                            // Yedek yazı tipindeki harfler: gerçek genişliği Slint ölçer.
                            ui.set_lyric_probe(w.into());
                            ui.get_lyric_probe_width()
                        }
                    });
                    let mut rows: Vec<Vec<LyricWord>> = vec![Vec::new(); row_of.last().map(|r| r + 1).unwrap_or(0)];
                    let has_word_times = !line.words.is_empty();
                    for (k, w) in ws.iter().enumerate() {
                        let long = spans.get(k).is_some_and(|(a, b)| b - a >= 1.0);
                        // A15B: gerçek kelime zamanı varsa hızlı bölümde (<0.35 sn) mikro nabız
                        let fast = has_word_times && spans.get(k).is_some_and(|(a, b)| b - a > 0.01 && b - a < 0.35);
                        rows[row_of[k]].push(word_at(k, w, long, fast, &pr, true));
                    }
                    // Yerleşim soldan sağa: kelimeler çizim sırasına dizilir (sağdan sola satır ters).
                    let rtl = lyrics::line_rtl(&line.text, lyrics::song_rtl(l));
                    for r in rows.iter_mut() {
                        r.iter_mut().for_each(|w| w.rtl = lyrics::dir(&w.text).unwrap_or(rtl));
                        let order = lyrics::visual_order(&r.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), rtl);
                        *r = order.into_iter().map(|k| r[k].clone()).collect();
                    }
                    rows
                }
                _ => Vec::new(),
            };
            if std::env::var_os("VYNZ_LYRDBG").is_some() {
                eprintln!("LYR LINE pos={pos:.3} idx={idx:?}");
            }
            return (Change::Line { idx, rows }, gap);
        }
        if seg != st.lyr_seg {
            st.lyr_seg = seg;
            if let Some(pr) = pr {
                return (Change::Words(pr), gap);
            }
        }
        (Change::None, gap)
    });
    ui.set_lyric_gap(gap.unwrap_or(-1.0));
    match change {
        Change::None => {}
        Change::Line { idx, rows } => {
            let rows: Vec<LyricRow> = rows.into_iter().map(|r| LyricRow { words: ModelRc::new(VecModel::from(r)) }).collect();
            ui.set_lyric_rows(ModelRc::new(VecModel::from(rows)));
            // Satır durumları: geçmiş -1, etkin 0, gelecek 1; uzaklık solma için
            let lines = ui.get_lyric_lines();
            let a = idx.map(|i| i as i64).unwrap_or(-1);
            for j in 0..lines.row_count() {
                if let Some(mut ln) = lines.row_data(j) {
                    let jj = j as i64;
                    let state = if jj < a { -1 } else if jj == a { 0 } else { 1 };
                    let dist = (jj - a).unsigned_abs().min(9) as i32;
                    if ln.state != state || ln.dist != dist {
                        ln.state = state;
                        ln.dist = dist;
                        lines.set_row_data(j, ln);
                    }
                }
            }
            ui.set_lyric_active(a as i32);
        }
        Change::Words(pr) => {
            // Kelimenin satırdaki sırası `idx`te (sağdan sola satırda model sırası terstir);
            // yalnız değişen kelimeler yazılır.
            let rows = ui.get_lyric_rows();
            for r in 0..rows.row_count() {
                let Some(row) = rows.row_data(r) else { continue };
                let m = row.words;
                for j in 0..m.row_count() {
                    if let Some(w) = m.row_data(j) {
                        let k = w.idx as usize;
                        let nw = LyricWord { rtl: w.rtl, ..word_at(k, &w.text, w.long, w.fast, &pr, hold) };
                        if w.state != nw.state || (w.fill - nw.fill).abs() > 0.001 || w.dur != nw.dur {
                            if std::env::var_os("VYNZ_LYRDBG").is_some() {
                                eprintln!("LYR {:.3} pos={pos:.3} k={k} '{}' st={} fill={:.3} dur={}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() % 1000.0, w.text, nw.state, nw.fill, nw.dur);
                            }
                            m.set_row_data(j, nw);
                        }
                    }
                }
            }
        }
    }
}

/// k. kelimenin karaoke durumu: söylendi / şu an (hedef dolum + süre) / sırada.
fn word_at(k: usize, text: &str, long: bool, fast: bool, pr: &lyrics::Progress, hold: bool) -> LyricWord {
    let (state, fill, dur) = if k < pr.spoken {
        (0, 1.0, 0)
    } else if k == pr.spoken {
        if hold || pr.remain <= 0.0 { (1, pr.fill, 0) } else { (1, pr.target, (pr.remain * 1000.0) as i32) }
    } else {
        (2, 0.0, 0)
    };
    LyricWord { text: text.into(), idx: k as i32, state, fill, dur, long, fast, rtl: false }
}

fn play_index(ui: &AppWindow, i: usize) {
    let weak = ui.as_weak();
    let res = with_state(|st| {
        let t = st.queue.get(i)?.clone();
        st.index = Some(i);
        st.appended = None;
        st.loaded = false;
        st.fallback_tried = false;
        st.refreshed = false;
        st.play_seq += 1;
        // Geri yüklenen konum yalnız kendi parçasına: açılışta başka şarkıya tıklanınca
        // o şarkı eski parçanın kaldığı saniyeden başlıyordu.
        let resume = st.resume_pos.take();
        let rkey = st.resume_key.take();
        st.pending_start = match (resume, rkey) {
            (Some(p), Some(k)) if k == t.key() => p,
            _ => 0.0,
        };
        request_art(st, &t);
        let key = t.key();
        if let Some(path) = cache::lookup(&key) {
            dbg(&format!("çal {key}: disk önbelleği"));
            st.player.send(Cmd::Load { url: path.to_string_lossy().into_owned(), title: media_title(&t), start: st.pending_start });
            st.loaded = true;
        } else if let Some(r) = st.resolver.cached(&key) {
            dbg(&format!("çal {key}: önceden çözülmüş"));
            st.player.send(Cmd::Load { url: r.stream, title: media_title(&t), start: st.pending_start });
            st.loaded = true;
        } else {
            dbg(&format!("çal {key}: çözülüyor"));
            let page = page_url(st, &t)?;
            let seq = st.play_seq;
            let w = weak.clone();
            let k = key.clone();
            st.resolver.resolve(
                &key,
                &page,
                Prio::Now,
                Some(Box::new(move |res| {
                    let _ = w.upgrade_in_event_loop(move |ui| on_resolved_now(&ui, seq, k, res));
                })),
            );
        }
        Some(t)
    });
    let Some(t) = res else { return };
    set_now_ui(ui, &t, i);
    ui.set_buffering(true);
    schedule_prefetch(ui);
}

fn on_resolved_now(ui: &AppWindow, seq: u64, key: String, res: Result<resolve::Resolved, String>) {
    let stale = with_state(|st| st.play_seq != seq);
    if stale {
        return;
    }
    dbg(&format!("çözüldü {key}: {}", if res.is_ok() { "tamam" } else { "hata" }));
    // Yaş doğrulaması isteyen içerik oturumsuz hiçbir yolla açılmaz (yedek yol da aynı hatayı
    // alır): beklemeden bildir ve sonrakine geç.
    if let Err(e) = &res {
        if is_age_gate(e) {
            eprintln!("yaş doğrulaması gerekiyor ({key}): {e}");
            let title = with_state(|st| st.index.and_then(|i| st.queue.get(i)).map(|t| t.title.clone())).unwrap_or_default();
            // Oturum varken de geldiyse hesap yaş doğrulamalı değil (Google'da doğrulanmalı).
            let has_session = yt_cookie_ready();
            if has_session {
                toast(ui, &tr!("Yaş doğrulaması gerekiyor, atlandı: {}. Bağlı hesabın Google'da yaş doğrulaması yapılmamış olabilir", title));
            } else {
                toast(ui, &tr!("Yaş doğrulaması gerekiyor, atlandı: {}. Ayarlar → Bağlantılar'dan YTM çerezini bağlarsan açılabilir", title));
            }
            // Aramadan tek şarkı çalınınca kuyruk radyoyla arkadan doluyor: dolunca atla.
            let wait = with_state(|st| {
                let last = st.index.is_none_or(|i| i + 1 >= st.queue.len());
                if last && st.radio_busy {
                    st.skip_seq = Some(st.play_seq);
                    true
                } else {
                    false
                }
            });
            if !wait {
                step(ui, 1);
            }
            return;
        }
    }
    with_state(|st| {
        let Some(t) = st.index.and_then(|i| st.queue.get(i).cloned()) else { return };
        match res {
            Ok(r) => {
                st.player.send(Cmd::Load { url: r.stream, title: media_title(&t), start: st.pending_start });
                st.loaded = true;
            }
            Err(e) => {
                eprintln!("çözülemedi ({key}): {e}; yedek yol");
                st.fallback_tried = true;
                if let Some(page) = page_url(st, &t) {
                    st.player.send(Cmd::Load { url: page, title: media_title(&t), start: st.pending_start });
                    st.loaded = true;
                }
            }
        }
    });
    maybe_append_next(ui);
}

/// YouTube'un yaş doğrulaması hatası (yerli çözücü: LOGIN_REQUIRED, yt-dlp: "Sign in to confirm your age").
fn is_age_gate(e: &str) -> bool {
    let e = e.to_lowercase();
    e.contains("confirm your age") || e.contains("age-restricted") || e.contains("age restricted")
}

/// Kuyruktaki sonraki parçaları önceden çöz; ilki hazır olunca mpv'ye sıradaki olarak ekle.
fn schedule_prefetch(ui: &AppWindow) {
    // Liste bitmek üzereyse radyoyla önceden uzat (geçiş yine anında olsun).
    let near_end = with_state(|st| {
        st.settings.autoradio && st.repeat == 0 && !st.radio_busy && st.index.is_some_and(|i| i + 2 >= st.queue.len())
    });
    if near_end {
        extend_with_radio(ui, false);
    }
    let weak = ui.as_weak();
    with_state(|st| {
        if !st.settings.prefetch {
            return;
        }
        let Some(i) = st.index else { return };
        for j in i + 1..=(i + PREFETCH_AHEAD).min(st.queue.len().saturating_sub(1)) {
            let t = st.queue[j].clone();
            let key = t.key();
            request_art(st, &t);
            if cache::exists(&key).is_some() || st.resolver.cached(&key).is_some() {
                continue;
            }
            let Some(page) = page_url(st, &t) else { continue };
            let w = weak.clone();
            st.resolver.resolve(
                &key,
                &page,
                Prio::Soon,
                Some(Box::new(move |_| {
                    let _ = w.upgrade_in_event_loop(|ui| maybe_append_next(&ui));
                })),
            );
        }
    });
    maybe_append_next(ui);
}

fn maybe_append_next(_ui: &AppWindow) {
    with_state(|st| {
        if !st.settings.prefetch || st.metered.load(Ordering::Relaxed) {
            return;
        }
        let Some(i) = st.index else { return };
        let next = i + 1;
        if !st.loaded || st.appended == Some(next) || next >= st.queue.len() {
            return;
        }
        let key = st.queue[next].key();
        let url = if let Some(p) = cache::lookup(&key) {
            p.to_string_lossy().into_owned()
        } else if let Some(r) = st.resolver.cached(&key) {
            r.stream
        } else {
            return; // çözülünce tekrar çağrılır
        };
        dbg(&format!("sıradaki eklendi: {key}"));
        let title = media_title(&st.queue[next]);
        st.player.send(Cmd::Append { url, title });
        st.appended = Some(next);
    });
}

fn step(ui: &AppWindow, delta: i64) {
    let (idx, len, repeat, autoradio) = with_state(|st| (st.index, st.queue.len(), st.repeat, st.settings.autoradio));
    let Some(idx) = idx else { return };
    let next = idx as i64 + delta;
    if next >= 0 && (next as usize) < len {
        play_index(ui, next as usize);
    } else if delta > 0 && repeat == 1 && len > 0 {
        play_index(ui, 0);
    } else if delta > 0 && autoradio {
        // Liste bitti: çalan şarkının benzerleriyle devam et.
        extend_with_radio(ui, true);
    } else if delta > 0 {
        ui.set_playing(false);
    }
}

/// mpv eklediğimiz sıradakine geçti (doğal bitiş ya da MPRIS "sonraki"): durumu güncelle.
fn on_started(ui: &AppWindow, pos: i64) {
    if pos < 1 {
        return; // kendi yüklediğimiz parça
    }
    let advanced = with_state(|st| {
        let i = st.index?;
        if st.appended != Some(i + 1) {
            return None;
        }
        dbg("ön-tampondan sıradakine geçildi");
        st.pending_start = 0.0;
        st.index = Some(i + 1);
        st.appended = None;
        st.play_seq += 1;
        st.loaded = true; // mpv zaten yükledi
        st.fallback_tried = false;
        st.refreshed = false;
        Some((st.queue[i + 1].clone(), i + 1))
    });
    if let Some((t, i)) = advanced {
        set_now_ui(ui, &t, i);
        schedule_prefetch(ui);
        // Uyku: "şarkı bitince" — boşluksuz geçişte yeni parça başını bekletir
        if ui.get_sleep_eot() {
            ui.set_sleep_eot(false);
            with_state(|st| {
                st.player.send(Cmd::SetPause(true));
                st.player.send(Cmd::Seek(0.0));
            });
        }
    }
}

/// Parça bitti. Sıradaki eklenmişse mpv ona kendisi geçer (on_started); değilse biz geçeriz.
fn on_ended(ui: &AppWindow) {
    let has_next = with_state(|st| st.index.is_some_and(|i| st.appended == Some(i + 1)));
    if !has_next {
        step(ui, 1);
        if ui.get_sleep_eot() {
            ui.set_sleep_eot(false);
            with_state(|st| st.player.send(Cmd::SetPause(true)));
        }
    }
}

thread_local! {
    /// Mini oynatıcı penceresi, durum zamanlayıcısı ve ana pencere bağlantısı
    static MINI: RefCell<Option<(MiniWindow, std::rc::Rc<Timer>, Weak<AppWindow>)>> = const { RefCell::new(None) };
}

/// Mini söz penceresi boyutunu (96px ↔ 168px) hem Slint hem winit tarafında uygula.
fn apply_mini_size(mini: &MiniWindow, lyrics_open: bool) {
    let h = if lyrics_open { 168.0 } else { 96.0 };
    mini.set_lyrics_open(lyrics_open);
    mini.window().set_size(slint::LogicalSize::new(392.0, h));
    use slint::winit_030::{winit::dpi::LogicalSize, WinitWindowAccessor};
    mini.window().with_winit_window(|w| {
        let _ = w.request_inner_size(LogicalSize::new(392.0, h));
    });
}

#[derive(Default, PartialEq)]
struct MiniLyrSnap {
    key: String,
    active_idx: Option<usize>,
    active: String,
    tr: String,
    next: String,
    next2: String,
    rtl: bool,
    next_rtl: bool,
    next2_rtl: bool,
    status: String,
    unison: bool,
}

/// Mini pencere söz kipini ana pencereden bağımsız ve ucuz biçimde güncelle.
fn sync_mini_lyrics(u: &AppWindow, m: &MiniWindow, prev: &RefCell<MiniLyrSnap>) {
    if !m.get_lyrics_open() {
        return;
    }
    let mut need_req: Option<TrackInfo> = None;
    let mut need_tr = false;
    let snap = if !u.get_has_now() {
        MiniLyrSnap { status: tr!("Çalan bir şey yok"), ..Default::default() }
    } else {
        let key = u.get_now().key.to_string();
        let playing = u.get_playing() && !u.get_buffering();
        let mode = u.get_lyrics_translate();
        let ui_pos = u.get_position();
        with_state(|st| {
            let (lp, at) = st.last_pos;
            let pos = if playing && lp > 0.0 {
                lp + at.elapsed().as_secs_f32().min(0.6)
            } else if lp > 0.0 {
                lp
            } else {
                ui_pos
            };
            match st.lyrics.get(&key) {
                None => {
                    let status = if st.lyr_pending.contains(&key) {
                        tr!("Sözler aranıyor…")
                    } else if st.lyr_error.as_deref() == Some(key.as_str()) {
                        tr!("Bağlantı kurulamadı")
                    } else {
                        need_req = st.index.and_then(|i| st.queue.get(i)).filter(|t| t.key() == key).cloned();
                        tr!("Sözler aranıyor…")
                    };
                    MiniLyrSnap { key, status, ..Default::default() }
                }
                Some(LyricsEntry::Instrumental) => MiniLyrSnap { key, status: tr!("Enstrümantal"), ..Default::default() },
                Some(LyricsEntry::NotFound) => MiniLyrSnap { key, status: tr!("Bu parça için söz bulunamadı"), ..Default::default() },
                Some(LyricsEntry::Found(l)) => {
                    let unison = l.credit.is_some() || l.source == "Unison";
                    if !l.synced {
                        MiniLyrSnap {
                            key,
                            status: tr!("Bu şarkının sözleri zamanlı değil."),
                            unison,
                            ..Default::default()
                        }
                    } else {
                        let offset = st.lyr_offsets.get(&key).copied().unwrap_or(0.0);
                        let sel = lyrics::mini_select(l, pos + offset + LINE_LEAD);
                        let song_rtl = lyrics::song_rtl(l);
                        let (active, rtl) = match sel.active {
                            Some(i) => (l.lines[i].text.clone(), lyrics::line_rtl(&l.lines[i].text, song_rtl)),
                            None => ("♪".to_string(), song_rtl),
                        };
                        let (next, next_rtl) = match sel.next {
                            Some(i) => (l.lines[i].text.clone(), lyrics::line_rtl(&l.lines[i].text, song_rtl)),
                            None => (String::new(), song_rtl),
                        };
                        let (next2, next2_rtl) = match sel.next2 {
                            Some(i) => (l.lines[i].text.clone(), lyrics::line_rtl(&l.lines[i].text, song_rtl)),
                            None => (String::new(), song_rtl),
                        };
                        let tr = if mode > 0 {
                            match st.translations.get(&(key.clone(), mode)) {
                                Some(Some((_, v))) => sel
                                    .active
                                    .and_then(|i| v.get(i))
                                    .filter(|t| !t.is_empty() && **t != active)
                                    .cloned()
                                    .unwrap_or_default(),
                                Some(None) => String::new(),
                                None => {
                                    need_tr = true;
                                    String::new()
                                }
                            }
                        } else {
                            String::new()
                        };
                        MiniLyrSnap {
                            key,
                            active_idx: sel.active,
                            active,
                            tr,
                            next,
                            next2,
                            rtl,
                            next_rtl,
                            next2_rtl,
                            status: String::new(),
                            unison,
                        }
                    }
                }
            }
        })
    };
    if let Some(t) = need_req {
        request_lyrics(u, &t);
    }
    if need_tr {
        request_translation(u);
    }
    let mut old = prev.borrow_mut();
    if *old == snap {
        return;
    }
    let line_changed = snap.status.is_empty() && (old.key != snap.key || old.active_idx != snap.active_idx || old.active != snap.active);
    m.set_lyric_active(lyrics::with_dir_mark(&snap.active, snap.rtl).into());
    m.set_lyric_tr(snap.tr.as_str().into());
    m.set_lyric_next(lyrics::with_dir_mark(&snap.next, snap.next_rtl).into());
    m.set_lyric_next2(lyrics::with_dir_mark(&snap.next2, snap.next2_rtl).into());
    m.set_lyric_rtl(snap.rtl);
    m.set_lyric_next_rtl(snap.next_rtl);
    m.set_lyric_next2_rtl(snap.next2_rtl);
    m.set_lyric_status(snap.status.as_str().into());
    m.set_lyric_unison(snap.unison);
    // Tek satıra sığıyor mu (Çince, Japonca, Korece karakterler iki kat geniş)
    let width: usize = snap.active.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum();
    m.set_lyric_short(width <= 50);
    if line_changed {
        m.set_lyric_seq(m.get_lyric_seq().wrapping_add(1));
    }
    *old = snap;
}

/// Mini oynatıcıyı aç (zaten açıksa öne getir). Durum ana pencereden 250 ms'de bir kopyalanır
/// (söz kipinde ve çalarken 100 ms); düğmeler ana pencerenin geri çağrılarını kullanır.
fn mini_open(ui: &AppWindow) {
    let existing = MINI.with(|m| m.borrow().as_ref().map(|(w, _, _)| w.clone_strong()));
    if let Some(w) = existing {
        let _ = w.show();
        return;
    }
    let Ok(mini) = MiniWindow::new() else { return };
    mini.global::<Motion>().on_rtl(|t| vynz_core::lyrics::is_rtl(&t));
    let saved_lyrics = with_state(|st| st.settings.mini_lyrics);
    mini.set_lyrics_open(saved_lyrics);
    let main = ui.as_weak();
    macro_rules! on_main {
        ($setter:ident, |$u:ident| $body:expr) => {{
            let main = main.clone();
            mini.$setter(move || {
                if let Some($u) = main.upgrade() {
                    $body;
                }
            });
        }};
    }
    on_main!(on_toggle, |u| u.invoke_toggle_play());
    on_main!(on_next, |u| u.invoke_next());
    on_main!(on_prev, |u| u.invoke_prev());
    on_main!(on_like, |u| u.invoke_toggle_like());
    on_main!(on_open_unison, |u| u.invoke_open_lyric_link(0));
    // Büyüt: önce ana pencere gelir, sonra mini kapanır (ters sırada bir an hiç pencere
    // kalmıyor, Windows'ta ana pencere geri gelmiyordu).
    on_main!(on_expand, |u| {
        show_from_tray(&u);
        mini_close();
    });
    // Alt+F4 vb. ile kapatılırsa da ana pencere görünmez kalmasın
    let main_cr = main.clone();
    mini.window().on_close_requested(move || {
        if let Some(u) = main_cr.upgrade() {
            show_from_tray(&u);
        }
        mini_close();
        slint::CloseRequestResponse::HideWindow
    });
    {
        let main = main.clone();
        mini.on_seek(move |t| {
            if let Some(u) = main.upgrade() {
                u.invoke_seek(t);
            }
        });
    }
    {
        let w = mini.as_weak();
        mini.on_drag(move || {
            if let Some(m) = w.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                m.window().with_winit_window(|w| {
                    let _ = w.drag_window();
                });
            }
        });
    }
    let t = std::rc::Rc::new(Timer::default());
    let fast = std::rc::Rc::new(std::cell::Cell::new(false));
    let lyr_snap = std::rc::Rc::new(RefCell::new(MiniLyrSnap::default()));
    {
        let main = main.clone();
        let mw = mini.as_weak();
        let t_cb = std::rc::Rc::downgrade(&t);
        let fast_cb = fast.clone();
        let snap_cb = lyr_snap.clone();
        mini.on_toggle_lyrics(move || {
            let (Some(u), Some(m)) = (main.upgrade(), mw.upgrade()) else { return };
            let on = !m.get_lyrics_open();
            apply_mini_size(&m, on);
            with_state(|st| {
                st.settings.mini_lyrics = on;
                let _ = st.settings.save();
            });
            *snap_cb.borrow_mut() = MiniLyrSnap::default();
            if on {
                sync_mini_lyrics(&u, &m, &snap_cb);
            }
            let want_fast = on && u.get_playing();
            if want_fast != fast_cb.get() {
                fast_cb.set(want_fast);
                if let Some(t) = t_cb.upgrade() {
                    t.set_interval(Duration::from_millis(if want_fast { 100 } else { 250 }));
                }
            }
        });
    }
    let sync = {
        let main = main.clone();
        let mw = mini.as_weak();
        // Zayıf: zamanlayıcı kendi geri çağrısını tuttuğu için güçlü kopya, pencere kapanınca onu durdurmazdı.
        let t_sync = std::rc::Rc::downgrade(&t);
        let fast_sync = fast.clone();
        let snap_sync = lyr_snap.clone();
        move || {
            let (Some(u), Some(m)) = (main.upgrade(), mw.upgrade()) else { return };
            let now = u.get_now();
            let playing = u.get_playing();
            m.set_has_now(u.get_has_now());
            m.set_track_title(now.title.clone());
            m.set_track_artist(now.artist.clone());
            m.set_art(now.art.clone());
            m.set_has_art(now.has_art);
            m.set_playing(playing);
            // Oyun modunda (Motion.paused) ve "hareket" kapalıyken animasyon yok
            m.set_motion(u.get_lyr_moves() && !m.global::<Motion>().get_paused());
            m.set_liked(u.get_liked());
            m.set_position(u.get_position());
            m.set_duration(u.get_duration());
            let (ut, mt) = (u.global::<Theme>(), m.global::<Theme>());
            mt.set_accent_to(ut.get_accent_to());
            let (ua, ma) = (u.global::<Anim>(), m.global::<Anim>());
            ma.set_on(ua.get_on());
            ma.set_color(ua.get_color());
            ma.set_page(ua.get_page());
            mt.set_canvas(ut.get_canvas());
            mt.set_floating(ut.get_floating());
            sync_mini_lyrics(&u, &m, &snap_sync);
            let want_fast = m.get_lyrics_open() && playing;
            if want_fast != fast_sync.get() {
                fast_sync.set(want_fast);
                if let Some(t) = t_sync.upgrade() {
                    t.set_interval(Duration::from_millis(if want_fast { 100 } else { 250 }));
                }
            }
        }
    };
    sync();
    let initial_ms = if fast.get() { 100 } else { 250 };
    t.start(TimerMode::Repeated, Duration::from_millis(initial_ms), sync);
    let _ = mini.show();
    if saved_lyrics {
        apply_mini_size(&mini, true);
    }
    #[cfg(windows)]
    {
        // Windows 11'de köşe yuvarlaması DWM'e bırakılır
        let mw = mini.as_weak();
        Timer::single_shot(Duration::from_millis(60), move || {
            if let Some(m) = mw.upgrade() {
                use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                use slint::winit_030::WinitWindowAccessor;
                use windows::Win32::Foundation::HWND;
                use windows::Win32::Graphics::Dwm::{
                    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                };
                m.window().with_winit_window(|w| {
                    if let Ok(handle) = w.window_handle() {
                        if let RawWindowHandle::Win32(h) = handle.as_raw() {
                            let hwnd = HWND(h.hwnd.get() as *mut std::ffi::c_void);
                            let dark: u32 = 1;
                            let round: i32 = DWMWCP_ROUND.0;
                            unsafe {
                                let _ = DwmSetWindowAttribute(
                                    hwnd,
                                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                                    (&dark as *const u32).cast(),
                                    std::mem::size_of::<u32>() as u32,
                                );
                                let _ = DwmSetWindowAttribute(
                                    hwnd,
                                    DWMWA_WINDOW_CORNER_PREFERENCE,
                                    (&round as *const i32).cast(),
                                    std::mem::size_of::<i32>() as u32,
                                );
                            }
                        }
                    }
                });
            }
        });
    }
    MINI.with(|m| *m.borrow_mut() = Some((mini, t, main)));
    // Mini açılınca ana pencere tepsiye iner; geri dönüş mininin büyüt düğmesi (ya da tepsi)
    hide_main(ui);
}

/// Ana pencereyi gizle ve kaynakları bırak (mini oynatıcıya geçerken).
fn hide_main(ui: &AppWindow) {
    release_ram(ui);
    // winit set_visible Wayland'de etkisiz; Slint hide() yüzeyi gerçekten kaldırır.
    // Mini açık olduğu için olay döngüsü sürer.
    let _ = ui.hide();
    trim_heap(ui);
}

/// Linux (glibc): ayırıcıdaki boş sayfaları sisteme geri ver; dokular geç bırakılabildiği
/// için yarım saniye sonra bir kez daha.
fn trim_heap(ui: &AppWindow) {
    let _ = ui;
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe {
            libc::malloc_trim(0);
        }
        Timer::single_shot(Duration::from_millis(500), || unsafe {
            libc::malloc_trim(0);
        });
        // Windows'taki SetProcessWorkingSetSize karşılığı: gizliyken kullanılmayan sayfaları
        // takas alanına (çoğunlukla zram) bırak. Kullanılanlar hemen geri gelir.
        let w = ui.as_weak();
        Timer::single_shot(Duration::from_millis(1500), move || {
            if w.upgrade().is_some_and(|u| u.get_window_hidden()) {
                page_out();
            }
        });
    }
}

/// Gizli pencerede (tepsi/mini) sürecin özel sayfalarını çekirdeğe "artık
/// gerekmiyor" diye bildir (MADV_PAGEOUT, Linux 5.4+). Paylaşılan eşlemeler (PipeWire ses
/// arabellekleri, GPU) ve aygıt dosyaları atlanır; takas yoksa çekirdek anonim sayfaları tutar.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn page_out() {
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else { return };
    const MADV_PAGEOUT: libc::c_int = 21;
    for line in maps.lines() {
        let mut f = line.split_whitespace();
        let (Some(range), Some(perms)) = (f.next(), f.next()) else { continue };
        let path = f.nth(3).unwrap_or("");
        // yalnız özel (p) ve okunabilir eşlemeler; aygıt, vdso/vvar ve paylaşılanlar hariç
        if !perms.starts_with('r') || !perms.ends_with('p') {
            continue;
        }
        if path.starts_with("/dev/") || path.starts_with("[v") || path.contains("memfd:") {
            continue;
        }
        let Some((a, b)) = range.split_once('-') else { continue };
        let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) else { continue };
        unsafe {
            libc::madvise(a as *mut libc::c_void, b - a, MADV_PAGEOUT);
        }
    }
}


fn mini_close() {
    // Bırakmayı olay döngüsüne ertele: düğmenin kendi geri çağrısı içindeyiz
    let _ = slint::invoke_from_event_loop(|| {
        if let Some((w, _t, _main)) = MINI.with(|m| m.borrow_mut().take()) {
            let _ = w.hide();
        }
    });
}

thread_local! {
    /// Uyku zamanlayıcısının sesi kısma zamanlayıcısı (çalışırken canlı tutulur)
    static SLEEP_FADE: RefCell<Option<Timer>> = const { RefCell::new(None) };
}

/// Uyku süresi doldu: sesi 8 sn'de kıs, duraklat, ses düzeyini geri ver.
fn sleep_fire(ui: &AppWindow) {
    let v0 = ui.get_volume() as f64;
    let steps = 32u32;
    let n = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let t = Timer::default();
    let weak = ui.as_weak();
    t.start(TimerMode::Repeated, Duration::from_millis(250), move || {
        let Some(ui) = weak.upgrade() else { return };
        let k = n.get() + 1;
        n.set(k);
        // Kullanıcı bu arada duraklattıysa ya da yeni süre kurduysa bırak
        let cancelled = !ui.get_playing() || ui.get_sleep_left() > 0;
        if k >= steps || cancelled {
            with_state(|st| {
                if !cancelled {
                    st.player.send(Cmd::SetPause(true));
                }
                st.player.send(Cmd::Volume(v0));
            });
            SLEEP_FADE.with(|f| f.borrow_mut().take());
            return;
        }
        let f = 1.0 - k as f64 / steps as f64;
        with_state(|st| st.player.send(Cmd::Volume(v0 * f * f)));
    });
    SLEEP_FADE.with(|f| *f.borrow_mut() = Some(t));
}

/// Bekçi: parça 8 sn'de ilerlemezse adres bozuktur (ör. yavaşlatılmış akış); yedek yoldan aç.
fn watchdog_check(ui: &AppWindow) {
    let stuck = with_state(|st| {
        let Some(at) = st.load_at else { return None };
        if st.progressed || at.elapsed() < Duration::from_secs(8) || !ui.get_playing() {
            return None;
        }
        st.load_at = None;
        st.index.and_then(|i| st.queue.get(i)).map(|t| t.key())
    });
    if let Some(key) = stuck {
        dbg(&format!("takıldı {key}: adres unutuldu, yedek yol"));
        with_state(|st| st.resolver.invalidate(&key));
        on_error(ui, tr!("akış ilerlemedi"));
    }
}

/// Art arda bu kadar şarkı açılamazsa çalma durur (Android ile aynı).
const MAX_FAIL_STREAK: u32 = 3;

fn on_error(ui: &AppWindow, e: String) {
    // 1) Önbellekteki adres ölmüş olabilir (IP değişti): unut, kendi çözücümüzle yeniden çöz.
    let refresh = with_state(|st| {
        if st.refreshed {
            return None;
        }
        let i = st.index?;
        let key = st.queue.get(i)?.key();
        let n = st.resolver.invalidate_stale(&key);
        if n == 0 {
            return None;
        }
        // YouTube ziyaretçi kimliği engellenmiş olabilir (adres çözülür ama 403 verir): yenisini al.
        crate::ytfast::forget_visitor();
        dbg(&format!("açılamadı {key} ({e}): {n} önbellek adresi ve ziyaretçi kimliği unutuldu, yeniden çözülüyor"));
        st.resume_pos = Some(st.pending_start);
        st.resume_key = Some(key);
        Some(i)
    });
    if let Some(i) = refresh {
        play_index(ui, i);
        with_state(|st| st.refreshed = true);
        return;
    }
    let retried = with_state(|st| {
        if st.fallback_tried {
            return false;
        }
        st.fallback_tried = true;
        st.appended = None;
        let Some(t) = st.index.and_then(|i| st.queue.get(i).cloned()) else { return false };
        match page_url(st, &t) {
            Some(page) => {
                st.player.send(Cmd::Load { url: page, title: media_title(&t), start: st.pending_start });
                st.loaded = true;
                true
            }
            None => false,
        }
    });
    if retried {
        eprintln!("akış açılamadı ({e}), yedek yol deneniyor");
    } else {
        // İnternet kopunca bütün kuyruğu tüketmesin.
        let stop = with_state(|st| {
            st.fail_streak += 1;
            let stop = st.fail_streak >= MAX_FAIL_STREAK;
            if stop {
                st.fail_streak = 0;
                // Oynat düğmesi şarkıyı yeniden yüklesin.
                st.loaded = false;
                st.resume_pos = Some(st.pending_start);
                st.resume_key = st.index.and_then(|i| st.queue.get(i)).map(|t| t.key());
                st.load_at = None;
            }
            stop
        });
        if stop {
            ui.set_playing(false);
            ui.set_buffering(false);
            toast(ui, &tr!("Üst üste çalma hatası, oynatma durduruldu"));
        } else {
            toast(ui, &tr!("Çalınamadı: {}", e));
            step(ui, 1);
        }
    }
}

fn on_player_event(ui: &AppWindow, ev: Ev) {
    match ev {
        Ev::Time(t) => {
            // Atlamadan hemen sonra gelen eski konumları gösterme
            let stale = with_state(|st| match st.seek_guard {
                Some((target, at)) if ((t as f32) - target).abs() > 1.5 && at.elapsed() < Duration::from_secs(2) => true,
                Some(_) => {
                    st.seek_guard = None;
                    false
                }
                None => false,
            });
            if stale {
                return;
            }
            if ui.get_playing() && with_state(|st| st.last_session_save.elapsed() > Duration::from_secs(10)) {
                save_session(ui);
            }
            with_state(|st| {
                if t > 0.4 {
                    st.progressed = true;
                    st.fail_streak = 0;
                }
                st.mpris.send(mpris::Msg::Position(t));
                if st.seek_pending {
                    st.seek_pending = false;
                    st.mpris.send(mpris::Msg::Seeked(t));
                }
                if let Some((_, played, last)) = st.listen.as_mut() {
                    let d = t as f32 - *last;
                    if d > 0.0 && d <= 1.5 {
                        *played += d; // ileri sarma sayılmaz
                    }
                    *last = t as f32;
                }
            });
            ui.set_position(t as f32);
            if std::env::var_os("VYNZ_LYRDBG").is_some() {
                eprintln!("LYR TIME t={t:.3}");
            }
            with_state(|st| st.last_pos = (t as f32, std::time::Instant::now()));
            update_lyrics(ui, t as f32);
            if t >= 20.0 {
                queue_for_cache();
            }
        }
        Ev::Duration(d) => {
            with_state(|st| st.mpris.send(mpris::Msg::Length(d)));
            ui.set_duration(d as f32)
        }
        Ev::Paused(p) => {
            // Geri yüklenmiş ama henüz yüklenmemiş parça: mpv'nin açılıştaki "pause=no" bildirimi oynatıyor sanılmasın.
            if with_state(|st| !st.loaded && st.resume_pos.is_some()) {
                return;
            }
            if p && ui.get_has_now() {
                save_session(ui);
            }
            if ui.get_has_now() {
                with_state(|st| st.mpris.send(mpris::Msg::Playing(!p)));
            }
            ui.set_playing(!p && ui.get_has_now());
            // Dolum duraklatınca bulunduğu yerde dursun, devam edince akmaya devam etsin.
            update_lyrics(ui, with_state(|st| st.last_pos.0));
            update_viz(ui);
        }
        Ev::Buffering(b) => {
            if !b {
                dbg("ses başladı");
            }
            ui.set_buffering(b)
        }
        Ev::Started(pos) => on_started(ui, pos),
        Ev::Seeked => with_state(|st| st.seek_pending = true),
        Ev::Ended => {
            dbg("parça bitti");
            on_ended(ui)
        }
        Ev::Error(e) => on_error(ui, e),
    }
}

/// 20 saniyeden uzun dinlenen parçayı arka planda önbelleğe al.
fn queue_for_cache() {
    with_state(|st| {
        if st.cache_queued == st.play_seq || st.settings.cache_gb <= 0.0 {
            return;
        }
        st.cache_queued = st.play_seq;
        let Some(t) = st.index.and_then(|i| st.queue.get(i)) else { return };
        let key = t.key();
        if let Some(r) = st.resolver.cached(&key) {
            // HLS (SoundCloud) parça listesidir, doğrudan indirilemez; şimdilik atlanır.
            if !r.stream.contains(".m3u8") && !r.stream.contains("/playlist") {
                dbg(&format!("önbelleğe alınacak: {key}"));
                st.fetcher.enqueue(&key, &r.stream);
            }
        }
    });
}

// ---------- Tahmine dayalı ön-çözme ----------

/// Kullanıcının tıklayabileceği parçayı arka planda çöz (pilde ve kotalı bağlantıda yapılmaz).
fn speculate(st: &mut State, t: &TrackInfo) {
    dbg(&format!("tahmin isteği {}", t.key()));
    if !st.settings.prefetch || st.on_battery.load(Ordering::Relaxed) || st.metered.load(Ordering::Relaxed) {
        return;
    }
    let key = t.key();
    if cache::exists(&key).is_some() || st.resolver.cached(&key).is_some() || st.resolver.is_pending(&key) {
        return;
    }
    if let Some(page) = page_url(st, t) {
        st.resolver.resolve(&key, &page, Prio::Maybe, None);
    }
}

fn on_hover(t: Option<TrackInfo>) {
    with_state(|st| match t {
        Some(t) => st.hover_timer.start(TimerMode::SingleShot, HOVER_DELAY, move || {
            with_state(|st| speculate(st, &t));
        }),
        None => st.hover_timer.stop(),
    });
}

fn is_metered_connection() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("nmcli")
            .args(["-t", "-f", "GENERAL.METERED", "dev", "show"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.contains(":yes")))
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
        NetworkInformation::GetInternetConnectionProfile()
            .and_then(|p| p.GetConnectionCost())
            .map(|c| {
                let t = c.NetworkCostType().unwrap_or(NetworkCostType::Unknown);
                matches!(t, NetworkCostType::Fixed | NetworkCostType::Variable)
                    || c.Roaming().unwrap_or(false)
                    || c.OverDataLimit().unwrap_or(false)
            })
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

fn is_on_battery() -> bool {
    let Ok(mgr) = starship_battery::Manager::new() else { return false };
    let Ok(bats) = mgr.batteries() else { return false };
    bats.flatten().any(|b| b.state() == starship_battery::State::Discharging)
}

fn start_env_monitor(metered: Arc<AtomicBool>, on_battery: Arc<AtomicBool>) {
    thread::spawn(move || loop {
        metered.store(is_metered_connection(), Ordering::Relaxed);
        on_battery.store(is_on_battery(), Ordering::Relaxed);
        thread::sleep(Duration::from_secs(60));
    });
}

// ---------- Radyo ----------

fn radio_track(r: resolve::RadioTrack) -> TrackInfo {
    TrackInfo {
        source: Source::Ytm,
        thumb: sources::ytm::big_thumb(&r.thumb),
        id: r.id,
        title: r.title,
        artist: r.artist,
        album: r.album,
        duration: r.duration,
        url: None,
    }
}

/// Bir şarkının radyosu (benzerleri). SoundCloud şarkısıysa önce YouTube Music karşılığı bulunur.
fn fetch_radio(seed: TrackInfo, done: impl FnOnce(Result<Vec<TrackInfo>, String>) + Send + 'static) {
    let (resolver, ytm) = with_state(|st| (st.resolver.clone(), provider(st, Source::Ytm)));
    thread::spawn(move || {
        let id = if seed.source == Source::Ytm {
            Some(seed.id.clone())
        } else {
            ytm.and_then(|p| p.search(&format!("{} {}", seed.title, seed.artist), 1).ok()).and_then(|r| r.into_iter().next()).map(|t| t.id)
        };
        let Some(id) = id else {
            done(Err(tr!("YouTube Music'te karşılığı bulunamadı")));
            return;
        };
        let (tx, rx) = mpsc::channel();
        resolver.radio(&id, Prio::Now, Box::new(move |r| {
            let _ = tx.send(r);
        }));
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(list)) => done(Ok(list.into_iter().map(radio_track).collect())),
            Ok(Err(e)) => done(Err(e)),
            Err(_) => done(Err(tr!("radyo zaman aşımı"))),
        }
    });
}

/// Seçilen şarkıdan radyo başlat: şarkı + benzerleri yeni kuyruk olur.
fn start_radio(ui: &AppWindow, seed: TrackInfo) {
    let playing_same = ui.get_has_now() && ui.get_now().key == seed.key().as_str();
    with_state(|st| st.radio_busy = true);
    ui.set_radio_busy(true);
    toast(ui, &tr!("“{}” radyosu hazırlanıyor…", seed.title));
    let weak = ui.as_weak();
    let seed2 = seed.clone();
    fetch_radio(seed, move |res| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            with_state(|st| st.radio_busy = false);
            ui.set_radio_busy(false);
            match res {
                Ok(list) => {
                    let mut q = vec![seed2.clone()];
                    let filtered: Vec<TrackInfo> = with_state(|st| {
                        list.into_iter().filter(|t| t.key() != seed2.key() && !st.history.is_disliked(t)).collect()
                    });
                    q.extend(filtered);
                    if playing_same {
                        // Çalan şarkı kesilmeden kuyruğun geri kalanı radyo olur.
                        with_state(|st| {
                            st.queue = q;
                            st.index = Some(0);
                            st.shuffle_orig = None;
                            st.queue_src = "radio".into();
                            st.track_src.clear();
                        });
                        queue_changed(&ui);
                    } else {
                        play_list(&ui, q, 0, "radio");
                    }
                    toast(&ui, &format!("Radyo: {}", seed2.title));
                }
                Err(e) => toast(&ui, &tr!("Radyo alınamadı: {}", e)),
            }
        });
    });
}

/// Kuyruk bitmek üzere/bitti: çalan şarkının radyosundan, kuyrukta olmayanları ekle.
fn extend_with_radio(ui: &AppWindow, then_play: bool) {
    let seed = with_state(|st| {
        if st.radio_busy {
            return None;
        }
        let t = st.index.and_then(|i| st.queue.get(i).cloned())?;
        st.radio_busy = true;
        Some(t)
    });
    let Some(seed) = seed else { return };
    dbg(&format!("liste uzatılıyor: {}", seed.key()));
    let weak = ui.as_weak();
    fetch_radio(seed, move |res| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let added = with_state(|st| {
                st.radio_busy = false;
                let Ok(list) = res else { return 0 };
                let have: HashSet<String> = st.queue.iter().map(TrackInfo::key).collect();
                let skipped = st.history.recently_skipped(14);
                let new: Vec<TrackInfo> = list
                    .into_iter()
                    .filter(|t| !have.contains(&t.key()) && !skipped.contains(&t.key()) && !st.history.is_disliked(t))
                    .take(25)
                    .collect();
                let n = new.len();
                for t in &new {
                    st.track_src.insert(t.key(), "radio".into());
                }
                st.queue.extend(new);
                n
            });
            if added > 0 {
                queue_changed(&ui);
                if then_play {
                    step(&ui, 1);
                }
            } else if then_play {
                ui.set_playing(false);
            }
        });
    });
}

// ---------- Kuyruk ----------

/// Kuyruk değişti: arayüzü tazele, mpv'deki sıradaki artık doğru değilse yeniden hazırla.
fn queue_changed(ui: &AppWindow) {
    mpris_caps();
    let (list, idx) = with_state(|st| {
        if st.appended.is_some() {
            st.player.send(Cmd::ClearNext);
            st.appended = None;
        }
        // Sıradaki şarkı değiştiyse bulanık zemin ve küçük kapağını önceden hazırla.
        if let Some(next) = st.index.and_then(|i| st.queue.get(i + 1)).cloned() {
            request_big(st, &next);
            request_art(st, &next);
        }
        (st.queue.clone(), st.index)
    });
    ui.set_queue(model_of(&list));
    ui.set_queue_index(idx.map(|i| i as i32).unwrap_or(-1));
    update_next_accent(ui);
    schedule_visible_art(ui);
    let skip = with_state(|st| {
        let due = st.skip_seq == Some(st.play_seq) && st.index.is_some_and(|i| i + 1 < st.queue.len());
        if due || st.skip_seq.is_some_and(|q| q != st.play_seq) {
            st.skip_seq = None;
        }
        due
    });
    if skip {
        step(ui, 1);
        return;
    }
    schedule_prefetch(ui);
}

fn queue_remove(ui: &AppWindow, i: usize) {
    let current = with_state(|st| st.index == Some(i));
    if current {
        // Çalanı çıkarmak = sonrakine geç ve onu listeden sil.
        let t = with_state(|st| {
            st.index = None;
            st.queue.remove(i)
        });
        if with_state(|st| i < st.queue.len()) {
            play_index(ui, i);
        }
        queue_changed(ui);
        toast_undo(ui, &tr!("Kuyruktan çıkarıldı"), Undo::QueueItem { pos: i, t });
        return;
    }
    let removed = with_state(|st| {
        if i >= st.queue.len() {
            return None;
        }
        let t = st.queue.remove(i);
        if let Some(cur) = st.index {
            if i < cur {
                st.index = Some(cur - 1);
            }
        }
        Some(t)
    });
    queue_changed(ui);
    if let Some(t) = removed {
        toast_undo(ui, &tr!("Kuyruktan çıkarıldı"), Undo::QueueItem { pos: i, t });
    }
}

/// `from`daki şarkıyı `to` konumuna taşıdıktan sonra çalan şarkının yeni indeksi.
fn moved_index(cur: usize, from: usize, to: usize) -> usize {
    if cur == from {
        to
    } else if from < cur && cur <= to {
        cur - 1
    } else if to <= cur && cur < from {
        cur + 1
    } else {
        cur
    }
}

/// Kuyrukta `i`deki şarkıyı `delta` kadar öteye taşı (sürükle-bırak: araya girer, takas değil).
fn queue_move(ui: &AppWindow, i: usize, delta: i32) {
    let ok = with_state(|st| {
        let j = i as i64 + delta as i64;
        if delta == 0 || j < 0 || j as usize >= st.queue.len() || i >= st.queue.len() {
            return false;
        }
        let j = j as usize;
        let t = st.queue.remove(i);
        st.queue.insert(j, t);
        st.index = st.index.map(|c| moved_index(c, i, j));
        true
    });
    if ok {
        queue_changed(ui);
    }
}

fn queue_clear(ui: &AppWindow) {
    let (old, old_index) = with_state(|st| (st.queue.clone(), st.index));
    with_state(|st| {
        if let Some(t) = st.index.and_then(|i| st.queue.get(i).cloned()) {
            st.queue = vec![t];
            st.index = Some(0);
        } else {
            st.queue.clear();
        }
        st.shuffle_orig = None;
    });
    queue_changed(ui);
    if old.len() > 1 {
        toast_undo(ui, &tr!("Kuyruk temizlendi ({} şarkı)", old.len() - 1), Undo::Queue { queue: old, index: old_index });
    }
}

fn play_next(ui: &AppWindow, t: TrackInfo) {
    let empty = with_state(|st| st.index.is_none());
    if empty {
        play_list(ui, vec![t], 0, "queue");
        return;
    }
    with_state(|st| {
        let key = t.key();
        let cur = st.index.unwrap_or(0);
        // Kuyrukta (çalandan sonra) zaten varsa kopyalama, öne al.
        if let Some(j) = st.queue.iter().enumerate().skip(cur + 1).find(|(_, x)| x.key() == key).map(|(j, _)| j) {
            st.queue.remove(j);
        }
        let at = (cur + 1).min(st.queue.len());
        st.track_src.insert(key, "queue".into());
        st.queue.insert(at, t);
    });
    queue_changed(ui);
}

fn add_to_queue(ui: &AppWindow, t: TrackInfo) {
    let empty = with_state(|st| st.index.is_none());
    if empty {
        play_list(ui, vec![t], 0, "queue");
        return;
    }
    with_state(|st| {
        st.track_src.insert(t.key(), "queue".into());
        st.queue.push(t);
    });
    queue_changed(ui);
}

fn toggle_shuffle(ui: &AppWindow) {
    let on = with_state(|st| {
        let Some(i) = st.index else { return false };
        if let Some(orig) = st.shuffle_orig.take() {
            // Kapat: özgün sıraya dön, çalan şarkının yerini bul.
            let key = st.queue[i].key();
            st.index = orig.iter().position(|t| t.key() == key).or(Some(0));
            st.queue = orig;
            false
        } else {
            st.shuffle_orig = Some(st.queue.clone());
            // Çalandan sonrasını karıştır (basit Fisher-Yates, zamana dayalı tohum).
            let mut seed = history::now() ^ 0x9E37_79B9_7F4A_7C15;
            let rest = &mut st.queue[i + 1..];
            for k in (1..rest.len()).rev() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let j = (seed % (k as u64 + 1)) as usize;
                rest.swap(k, j);
            }
            true
        }
    });
    ui.set_shuffle_on(on);
    with_state(|st| st.mpris.send(mpris::Msg::Shuffle(on)));
    queue_changed(ui);
    // Karıştırmanın olduğu belli olsun; ikinci tık özgün sıraya döner, bunu da söyle.
    let left = with_state(|st| st.index.map(|i| st.queue.len().saturating_sub(i + 1)).unwrap_or(0));
    if on {
        toast(ui, &trn!("Sıradaki {n} şarkı karıştırıldı", left));
    } else {
        toast(ui, &tr!("Karıştırma kapalı, özgün sıraya dönüldü"));
    }
}

fn cycle_repeat(ui: &AppWindow) {
    let mode = with_state(|st| {
        st.repeat = (st.repeat + 1) % 3;
        st.player.send(Cmd::LoopFile(st.repeat == 2));
        st.settings.repeat_mode = st.repeat;
        let _ = st.settings.save();
        st.repeat
    });
    ui.set_repeat_mode(mode);
    with_state(|st| st.mpris.send(mpris::Msg::Loop(mode)));
}

fn refresh_liked(ui: &AppWindow) {
    let likes = with_state(|st| st.history.likes.clone());
    ui.set_liked_count(likes.len() as i32);
    ui.set_liked_duration(format_total_duration(&likes).into());
    sync_liked_view(ui);
    schedule_visible_art(ui);
}

/// Beğendiklerim satırları (arama varsa yalnız eşleşenler).
fn sync_liked_view(ui: &AppWindow) {
    let shown = with_state(|st| {
        st.liked_visible = ListQuery::new(&st.list_filter).rows(&st.history.likes);
        pick_rows(&st.history.likes, &st.liked_visible)
    });
    ui.set_liked_tracks(list_model(&shown));
}

// ---------- Geçmiş (Y12) ----------

/// Geçmiş sayfasında en çok bu kadar dinleme.
const HISTORY_SHOWN: usize = 300;

thread_local! {
    /// Geçmiş sayfasında gösterilen düz liste (play-history dizini buna göre).
    static HISTORY_LIST: RefCell<Vec<TrackInfo>> = RefCell::new(Vec::new());
}

/// Son dinlemeler (yeniden eskiye; atlananlar ve arka arkaya aynı şarkı hariç), zamanlarıyla.
fn history_rows(st: &State) -> Vec<(u64, TrackInfo)> {
    let mut out: Vec<(u64, TrackInfo)> = Vec::new();
    for l in st.history.listens.iter().rev() {
        if l.skipped() || st.history.is_disliked(&l.track) {
            continue;
        }
        if out.last().is_some_and(|(_, t)| t.key() == l.track.key()) {
            continue;
        }
        out.push((l.ts, l.track.clone()));
        if out.len() >= HISTORY_SHOWN {
            break;
        }
    }
    out
}

/// Gün grubu başlığı: Bugün, Dün, Bu hafta, Bu ay, Daha eski (yerel saate göre).
fn history_bucket(ts: u64, now: u64, off: i64) -> usize {
    let day = |t: u64| (t as i64 + off).div_euclid(86400);
    let d = day(now) - day(ts);
    match d {
        i64::MIN..=0 => 0,
        1 => 1,
        2..=6 => 2,
        7..=29 => 3,
        _ => 4,
    }
}

fn refresh_history(ui: &AppWindow) {
    let rows = with_state(|st| history_rows(st));
    let titles = [tr!("Bugün"), tr!("Dün"), tr!("Bu hafta"), tr!("Bu ay"), tr!("Daha eski")];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let off = stats::utc_offset();
    let mut days: Vec<HistDay> = Vec::new();
    let mut cur: Option<(usize, usize, Vec<TrackInfo>)> = None; // (grup, başlangıç, şarkılar)
    for (i, (ts, t)) in rows.iter().enumerate() {
        let b = history_bucket(*ts, now, off);
        match &mut cur {
            Some((g, _, list)) if *g == b => list.push(t.clone()),
            _ => {
                if let Some((g, start, list)) = cur.take() {
                    days.push(HistDay { title: titles[g].clone().into(), start: start as i32, tracks: model_of(&list) });
                }
                cur = Some((b, i, vec![t.clone()]));
            }
        }
    }
    if let Some((g, start, list)) = cur.take() {
        days.push(HistDay { title: titles[g].clone().into(), start: start as i32, tracks: model_of(&list) });
    }
    HISTORY_LIST.with(|h| *h.borrow_mut() = rows.iter().map(|(_, t)| t.clone()).collect());
    ui.set_history_count(rows.len() as i32);
    ui.set_history_days(ModelRc::new(VecModel::from(days)));
    schedule_visible_art(ui);
}

// ---------- İndirilenler ----------

thread_local! {
    /// Arayüzün okuduğu indirme durumu (Dl.state): anahtar → 1..2 sürüyor, 3 indirildi.
    static DL_STATE: RefCell<HashMap<String, f32>> = RefCell::new(HashMap::new());
}

fn dl_state(key: &str) -> f32 {
    DL_STATE.with(|m| m.borrow().get(key).copied().unwrap_or(0.0))
}

/// Listenin toplam indirme durumu: süren varsa 1 + ortalama ilerleme, hepsi indiyse 3, yoksa 0.
/// İndirilemeyen kaynaktaki (SoundCloud) şarkılar sayılmaz.
fn list_dl_state(states: impl Iterator<Item = f32>) -> f32 {
    let (mut n, mut sum, mut busy, mut done) = (0, 0.0, false, 0);
    for s in states {
        n += 1;
        if s >= 3.0 {
            done += 1;
            sum += 1.0;
        } else if s >= 1.0 {
            busy = true;
            sum += s - 1.0;
        }
    }
    if busy {
        1.0 + (sum / n as f32).min(0.999)
    } else if n > 0 && done == n {
        3.0
    } else {
        0.0
    }
}

fn view_dl_state(view: &str) -> f32 {
    STATE.with(|s| {
        let Ok(s) = s.try_borrow() else { return 0.0 };
        let Some(st) = s.as_ref() else { return 0.0 };
        let tracks: &[TrackInfo] = match view {
            "liked" => &st.history.likes,
            _ => st.current_pl.and_then(|p| st.playlists.get(p)).map(|p| p.tracks.as_slice()).unwrap_or(&[]),
        };
        list_dl_state(tracks.iter().filter(|t| t.source != Source::SoundCloud).map(|t| dl_state(&t.key())))
    })
}

fn bump_dl(ui: &AppWindow) {
    let g = ui.global::<Dl>();
    g.set_rev(g.get_rev().wrapping_add(1));
}

/// İndirilenler satırları (arama varsa yalnız eşleşenler).
fn sync_downloads_view(ui: &AppWindow) {
    let shown = with_state(|st| {
        st.dl_visible = ListQuery::new(&st.list_filter).rows(&st.dl_list);
        pick_rows(&st.dl_list, &st.dl_visible)
    });
    ui.set_dl_tracks(list_model(&shown));
}

fn refresh_downloads(ui: &AppWindow) {
    let (list, pending) = with_state(|st| (st.dl_list.clone(), st.dl_pending.clone()));
    DL_STATE.with(|m| {
        let mut m = m.borrow_mut();
        m.clear();
        m.extend(list.iter().map(|t| (t.key(), 3.0)));
        m.extend(pending.iter().map(|(t, p)| (t.key(), 1.0 + p.min(0.999))));
    });
    bump_dl(ui);
    ui.set_dl_count(list.len() as i32);
    sync_downloads_view(ui);
    schedule_visible_art(ui);
    let active: Vec<DlItem> = pending
        .iter()
        .map(|(t, p)| DlItem { key: t.key().into(), title: format!("{} — {}", t.artist, t.title).into(), progress: *p })
        .collect();
    ui.set_dl_active(ModelRc::new(VecModel::from(active)));
    let weak = ui.as_weak();
    thread::spawn(move || {
        let used = downloads::usage();
        let _ = weak.upgrade_in_event_loop(move |ui| ui.set_dl_size(human_bytes(used).into()));
    });
}

/// Şarkıları indir: önce akış adresi çözülür, sonra indirici sırasına girer.
fn download_tracks(ui: &AppWindow, tracks: Vec<TrackInfo>) {
    let (mut added, mut sc, mut waiting) = (0, 0, 0);
    for t in tracks {
        let key = t.key();
        if with_state(|st| st.dl_pending.iter().any(|(x, _)| x.key() == key)) {
            waiting += 1;
            continue;
        }
        if downloads::path(&key).is_some() {
            continue;
        }
        if t.source == Source::SoundCloud {
            sc += 1; // HLS parça listesi; şimdilik indirilemiyor
            continue;
        }
        let Some(page) = with_state(|st| page_url(st, &t)) else { continue };
        added += 1;
        let weak = ui.as_weak();
        with_state(|st| {
            st.dl_pending.push((t.clone(), 0.0));
            let tt = t.clone();
            st.resolver.resolve(
                &key,
                &page,
                Prio::Soon,
                Some(Box::new(move |res| {
                    let _ = weak.upgrade_in_event_loop(move |ui| match res {
                        Ok(r) if !r.stream.contains(".m3u8") => with_state(|st| {
                            // Adres çözülürken iptal edilmiş olabilir.
                            if st.dl_pending.iter().any(|(x, _)| x.key() == tt.key()) {
                                st.downloader.enqueue(tt, r.stream);
                            }
                        }),
                        Ok(_) => on_download_event(&ui, downloads::Event::Failed(tt, tr!("akış indirilemez"))),
                        Err(e) => on_download_event(&ui, downloads::Event::Failed(tt, e)),
                    });
                })),
            );
        });
    }
    if added > 0 {
        toast(ui, &if added == 1 { tr!("İndiriliyor…") } else { tr!("{} şarkı indiriliyor…", added) });
    } else if waiting > 0 {
        toast(ui, &tr!("Zaten indiriliyor"));
    } else if sc > 0 {
        toast(ui, &tr!("SoundCloud şarkıları şimdilik indirilemiyor"));
    } else {
        toast(ui, &tr!("Zaten indirilmiş"));
    }
    refresh_downloads(ui);
}

/// Süren indirmeyi iptal eder; boş anahtar hepsini.
fn cancel_download(ui: &AppWindow, key: &str) {
    let n = with_state(|st| {
        let (out, keep): (Vec<_>, Vec<_>) = st.dl_pending.drain(..).partition(|(t, _)| key.is_empty() || t.key() == key);
        st.dl_pending = keep;
        for (t, _) in &out {
            st.downloader.cancel(&t.key());
        }
        out.len()
    });
    if n == 0 {
        return;
    }
    refresh_downloads(ui);
    if !finish_downloads(ui) {
        toast(ui, &tr!("İndirme iptal edildi"));
    }
}

/// Sıra boşaldıysa sonucu tek bildirimde söyler; başarısız olanlar oradan yeniden denenir.
fn finish_downloads(ui: &AppWindow) -> bool {
    let Some((ok, failed)) = with_state(|st| {
        (st.dl_pending.is_empty() && !(st.dl_ok.is_empty() && st.dl_failed.is_empty()))
            .then(|| (std::mem::take(&mut st.dl_ok), std::mem::take(&mut st.dl_failed)))
    }) else {
        return false;
    };
    if failed.is_empty() {
        toast(ui, &if let [one] = ok.as_slice() { tr!("İndirildi: {}", one) } else { tr!("{} şarkı indirildi", ok.len()) });
    } else {
        let msg = match (ok.len(), failed.as_slice()) {
            (0, [one]) => tr!("İndirilemedi: {}", one.title),
            (0, _) => tr!("{} şarkı indirilemedi", failed.len()),
            (n, _) => tr!("{} şarkı indirildi, {} şarkı indirilemedi", n, failed.len()),
        };
        dbg(&format!("bildirim: {msg}"));
        show_toast(ui, &msg, Some(Undo::RetryDownloads(failed)));
    }
    true
}

fn on_download_event(ui: &AppWindow, ev: downloads::Event) {
    let pending_at = |st: &State, key: &str| st.dl_pending.iter().position(|(t, _)| t.key() == key);
    match ev {
        downloads::Event::Progress(key, p) => {
            let Some(i) = with_state(|st| {
                let i = pending_at(st, &key)?;
                st.dl_pending[i].1 = p;
                Some(i)
            }) else {
                return;
            };
            DL_STATE.with(|m| m.borrow_mut().insert(key, 1.0 + p.min(0.999)));
            bump_dl(ui);
            // Yalnız değişen satır: model yeniden kurulursa çubuğun geçişi kaybolur.
            let active = ui.get_dl_active();
            if let Some(mut d) = active.row_data(i) {
                d.progress = p;
                active.set_row_data(i, d);
            }
            return;
        }
        downloads::Event::Done(t) => {
            let key = t.key();
            let kept = with_state(|st| {
                let Some(i) = pending_at(st, &key) else { return st.dl_list.iter().any(|x| x.key() == key) };
                st.dl_pending.remove(i);
                st.dl_ok.push(t.title.clone());
                if !st.dl_list.iter().any(|x| x.key() == key) {
                    st.dl_list.insert(0, t);
                }
                downloads::save(&st.dl_list);
                true
            });
            if !kept {
                // Tam biterken iptal edildi.
                downloads::remove_files(&key);
            }
        }
        downloads::Event::Failed(t, e) => {
            eprintln!("indirilemedi {}: {e}", t.key());
            with_state(|st| {
                if let Some(i) = pending_at(st, &t.key()) {
                    st.dl_pending.remove(i);
                    st.dl_failed.push(t);
                }
            });
        }
    }
    refresh_downloads(ui);
    finish_downloads(ui);
}

fn remove_download(ui: &AppWindow, key: &str) {
    with_state(|st| {
        st.dl_list.retain(|x| x.key() != key);
        downloads::save(&st.dl_list);
    });
    downloads::remove_files(key);
    toast(ui, &tr!("İndirilenlerden kaldırıldı"));
    refresh_downloads(ui);
}

fn toggle_like_current(ui: &AppWindow) {
    let liked = with_state(|st| {
        let t = st.index.and_then(|i| st.queue.get(i).cloned())?;
        let pos = st.history.likes.iter().position(|x| x.key() == t.key());
        let l = st.history.toggle_like(&t);
        yt_rate_if_enabled(st, &t, if l { "LIKE" } else { "INDIFFERENT" });
        Some((l, pos, t))
    });
    if let Some((l, pos, t)) = liked {
        ui.set_liked(l);
        refresh_liked(ui);
        if l {
            toast(ui, &tr!("Beğendiklerine eklendi"));
        } else if let (Some(pos), true) = (pos, ui.get_view() == "liked") {
            // Beğendiklerim açıkken satır kaybolur ve geri basacak kalp kalmaz: geri alınabilir.
            toast_undo(ui, &tr!("Beğendiklerinden çıkarıldı"), Undo::Unlike { pos, t });
        } else {
            toast(ui, &tr!("Beğendiklerinden çıkarıldı"));
        }
    }
}

// ---------- Sağ tık menüsü ----------

/// Menünün hedef şarkısı: kind 0 raf (a, b), 1 arama sonucu, 2 kayıtlı liste, 3 kuyruk, 4 açık koleksiyon, 5 sanatçı, 6 beğendiklerim.
fn menu_target(st: &State, kind: i32, a: i32, b: i32) -> Option<TrackInfo> {
    let (a, b) = (a as usize, b as usize);
    match kind {
        0 => st.shelves.get(a).and_then(|s| s.items.get(b)).cloned(),
        1 => st.results.get(a).cloned(),
        2 => st.current_pl.and_then(|p| st.playlists.get(p)).and_then(|p| {
            let real = st.pl_visible.get(a).copied().unwrap_or(a);
            p.tracks.get(real)
        }).cloned(),
        3 => st.queue.get(a).cloned(),
        4 => st.coll.as_ref().and_then(|c| c.1.get(a)).cloned(),
        5 => st.artist.as_ref().and_then(|c| c.1.get(a)).cloned(),
        6 => st.liked_visible.get(a).and_then(|&i| st.history.likes.get(i)).cloned(),
        7 => st.index.and_then(|i| st.queue.get(i)).cloned(),
        8 => st.dl_visible.get(a).and_then(|&i| st.dl_list.get(i)).cloned(),
        // Geçmiş sayfası (Y12): ekranda görünen düz liste
        9 => HISTORY_LIST.with(|h| h.borrow().get(a).cloned()),
        _ => None,
    }
}

// ---------- Paylaşım ----------

fn copy_link(ui: &AppWindow, link: &str, msg: &str) {
    match share::copy(link) {
        Ok(()) => toast(ui, msg),
        Err(e) => toast(ui, &tr!("Panoya kopyalanamadı: {}", e)),
    }
}

/// Şarkının paylaşım bağlantısını panoya koy. SoundCloud şarkısında kendi sayfa adresi.
fn share_track(ui: &AppWindow, t: &TrackInfo) {
    if t.source == Source::Ytm && share::valid_video(&t.id) {
        let color = if ui.get_now().key.as_str() == t.key() {
            COVER_ACCENT.with(|x| x.get()).map(|c| (c.red(), c.green(), c.blue()))
        } else {
            None
        };
        let link = share::Target::Track(t.id.clone()).link_with_color(color);
        copy_link(ui, &link, &tr!("Bağlantı kopyalandı: {}", t.title));
    } else if let Some(u) = t.url.as_deref().filter(|u| u.starts_with("https://")) {
        copy_link(ui, u, &tr!("SoundCloud bağlantısı kopyalandı: {}", t.title));
    } else {
        toast(ui, &tr!("Bu şarkı için paylaşım bağlantısı yok"));
    }
}

/// Açık liste/albüm sayfasının paylaşım bağlantısı.
fn share_collection(ui: &AppWindow) {
    let Some(c) = with_state(|st| st.coll.as_ref().map(|c| c.0.clone())) else { return };
    let target = match c.kind.as_str() {
        "playlist" if share::valid_playlist(&c.key) => Some(share::Target::Playlist(c.key.clone())),
        "album" if share::valid_album(&c.key) => Some(share::Target::Album(c.key.clone())),
        _ => None,
    };
    match target {
        Some(t) => copy_link(ui, &t.link(), &tr!("Bağlantı kopyalandı: {}", ui.get_coll_title())),
        None => toast(ui, &tr!("Bu sayfa için paylaşım bağlantısı yok")),
    }
}

/// Dışarıdan gelen paylaşım bağlantısını aç: şarkı hemen çalar (benzerleri arkasından gelir,
/// eski kuyruk geri alınabilir), liste ve albüm yalnız sayfası açılır.
fn mark_login_prompt_done() {
    with_state(|st| {
        if !st.settings.login_prompt_done {
            st.settings.login_prompt_done = true;
            let _ = st.settings.save();
        }
    });
}

/// İsteğe bağlı bulut girişi penceresini, başka bir açılış penceresiyle çakışmıyorsa
/// ve kullanıcı henüz giriş yapmamış / geçmemişse tek seferlik açar.
fn maybe_show_welcome_login(ui: &AppWindow) {
    if ui.get_welcome_open() || ui.get_tastes_open() || ui.get_news_open() || ui.get_tour_open() || ui.get_settings_open() || ui.get_welcome_login_open() {
        return;
    }
    if sync::load_account().is_some() {
        mark_login_prompt_done();
        return;
    }
    if with_state(|st| !st.settings.login_prompt_done) {
        ui.set_welcome_login_open(true);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SyncMode {
    /// "Şimdi eşitle" düğmesi: sonucu bildir.
    Manual,
    /// "Buluttan geri yükle": eşitle, ayrıca ayarları ve kapakları buluttan al.
    Restore,
    /// Açılışta, girişte ve arada bir: sessiz.
    Auto,
}

static SYNC_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bulutla iki yönlü eşitleme (beğeniler, listeler, geçmiş, aylık özetler). Yerel ve buluttaki
/// değişiklikler birleşir; hiçbir taraf ötekinin üzerine yazılmaz.
fn cloud_sync(ui: &AppWindow, mode: SyncMode) {
    use std::sync::atomic::Ordering;
    let Some(acc) = sync::load_account() else { return };
    if SYNC_RUNNING.swap(true, Ordering::SeqCst) {
        if mode != SyncMode::Auto {
            toast(ui, &tr!("Eşitleme zaten sürüyor"));
        }
        return;
    }
    let (snap_likes, snap_dislikes, snap_lists, snap_offsets, snap_boosts, cached_status) = with_state(|st| {
        if vynz_core::sync::unique_names(&mut st.playlists) {
            let _ = library::save(&st.playlists);
        }
        let dislikes = vynz_core::sync::Dislikes {
            tracks: st.history.disliked_tracks.clone(),
            artists: st.history.disliked_artists.clone(),
        };
        (
            st.history.likes.clone(),
            dislikes,
            st.playlists.clone(),
            st.lyr_offsets.clone(),
            st.history.boosted_tracks.clone(),
            st.sync_status.clone(),
        )
    });
    if mode != SyncMode::Auto {
        ui.set_sync_busy(true);
    }
    let w = ui.as_weak();
    thread::spawn(move || {
        let status = cached_status.or_else(|| sync::check_me(&acc.token).ok());
        let (allow_covers, max_bytes, days_left) =
            status.as_ref().map(|s| (s.allow_covers, s.max_bytes, s.days_left)).unwrap_or((true, sync::MAX_BACKUP_BYTES, 0));
        let res = sync::sync(&acc.token, allow_covers, max_bytes, snap_likes, snap_dislikes, snap_lists, snap_offsets, snap_boosts);
        let _ = w.upgrade_in_event_loop(move |ui| {
            SYNC_RUNNING.store(false, Ordering::SeqCst);
            ui.set_sync_busy(false);
            if let Some(st_val) = status {
                with_state(|st| st.sync_status = Some(st_val.clone()));
                apply_sync_quota_ui(&ui, &st_val);
            }
            let s = match res {
                Ok(s) => s,
                Err(e) => {
                    dbg(&format!("bulut eşitlemesi: {e}"));
                    if mode != SyncMode::Auto {
                        toast(&ui, &tr!("Eşitlenemedi: {}", e));
                    }
                    return;
                }
            };
            let (n_likes, n_lists, offsets_changed) = with_state(|st| {
                let cur_likes = st.history.likes.clone();
                let cur_lists = st.playlists.clone();
                let cur_offsets = st.lyr_offsets.clone();
                let (likes, lists, offsets) = sync::apply_synced(&s, &cur_likes, &cur_lists, &cur_offsets, &mut st.history);
                let lists_changed = serde_json::to_value(&lists).ok() != serde_json::to_value(&cur_lists).ok();
                let offsets_changed = !vynz_core::sync::lyric_offsets_eq(&offsets, &cur_offsets);
                if likes.iter().map(|t| t.key()).ne(cur_likes.iter().map(|t| t.key())) {
                    st.history.set_likes(likes);
                }
                if lists_changed {
                    st.playlists = lists;
                    st.current_pl = None;
                    let _ = library::save(&st.playlists);
                }
                if offsets_changed {
                    st.lyr_offsets = offsets;
                    st.lyr_line = None;
                    st.lyr_spoken = usize::MAX;
                    save_offsets_async(&st.lyr_offsets);
                }
                (st.history.likes.len(), st.playlists.len(), offsets_changed)
            });
            if offsets_changed && ui.get_has_now() {
                let key = ui.get_now().key.to_string();
                let off = with_state(|st| st.lyr_offsets.get(&key).copied().unwrap_or(0.0));
                ui.set_lyric_offset(off);
                update_lyrics(&ui, ui.get_position());
            }
            if mode == SyncMode::Restore {
                if let Some(b) = &s.remote {
                    if let Err(e) = sync::apply_owned(b) {
                        toast(&ui, &tr!("Geri yüklenemedi: {}", e));
                        return;
                    }
                    let new_settings = Settings::load();
                    with_state(|st| st.settings = new_settings.clone());
                    load_settings_ui(&ui, &new_settings);
                }
            }
            refresh_playlists(&ui);
            refresh_liked(&ui);
            refresh_history(&ui);
            refresh_hidden(&ui);
            if ui.get_has_now() {
                let key = ui.get_now().key.to_string();
                ui.set_liked(with_state(|st| st.history.is_liked(&key)));
            }
            if let sync::PushOutcome::RateLimited { retry_after } = s.outcome {
                // Yerel değişiklikler yüklenemedi: süre dolunca bir kez daha dene.
                let w = ui.as_weak();
                Timer::single_shot(Duration::from_secs(retry_after + 5), move || {
                    if let Some(ui) = w.upgrade() {
                        cloud_sync(&ui, SyncMode::Auto);
                    }
                });
            }
            match (mode, s.outcome) {
                (SyncMode::Auto, _) => {}
                (SyncMode::Restore, _) => {
                    let _ = std::fs::remove_file(home_cache());
                    load_home(&ui);
                    toast(&ui, &tr!("Buluttan alındı ve birleştirildi ({} liste, {} beğeni)", n_lists, n_likes));
                }
                (_, sync::PushOutcome::Ok { skipped_covers, covers_omitted_quota }) => {
                    if covers_omitted_quota && days_left > 0 {
                        toast(
                            &ui,
                            &tr!(
                                "Eşitlendi · Discord hesabın 60 günden yeni; kapaklar yalnız yerel yedekte, {} gün sonra tam yedek açılır",
                                days_left
                            ),
                        );
                    } else if skipped_covers > 0 {
                        toast(&ui, &tr!("Eşitlendi · {} kapak yedeğe sığmadı", skipped_covers));
                    } else {
                        toast(&ui, &tr!("Eşitlendi ({} liste, {} beğeni)", n_lists, n_likes));
                    }
                }
                (_, sync::PushOutcome::RateLimited { retry_after }) => {
                    let mins = retry_after.div_ceil(60).max(1);
                    toast(&ui, &tr!("Buluttan alındı; yükleme {} dk sonra yeniden denenecek", mins));
                }
            }
        });
    });
}

fn reload_after_restore_ui(ui: &AppWindow, sum: sync::RestoreSummary) {
    let new_settings = Settings::load();
    with_state(|st| {
        st.playlists = library::load();
        st.history = history::History::load();
        st.settings = new_settings.clone();
    });
    load_settings_ui(ui, &new_settings);
    refresh_playlists(ui);
    let _ = std::fs::remove_file(home_cache());
    load_home(ui);
    toast(ui, &tr!("Yedek geri yüklendi ({} liste, {} beğeni)", sum.playlists, sum.likes));
}

fn apply_sync_quota_ui(ui: &AppWindow, status: &sync::AccountStatus) {
    if !status.allow_covers && status.days_left > 0 {
        ui.set_sync_quota_note(
            tr!(
                "Discord hesabın 60 günden yeni; kapaklar yalnız yerel yedekte, {} gün sonra tam yedek açılır (kota: {} KB).",
                status.days_left,
                status.max_bytes / 1024
            )
            .into(),
        );
    } else {
        let mb = (status.max_bytes as f64) / (1024.0 * 1024.0);
        ui.set_sync_quota_note(tr!("Bulut yedek kotası: {} MB (liste kapakları dahil).", format!("{mb:.1}")).into());
    }
}

fn open_shared(ui: &AppWindow, t: share::Target) {
    match t {
        share::Target::Track(id) => play_shared_track(ui, id),
        share::Target::Playlist(id) => open_card(ui, Card { kind: "playlist".into(), key: id, title: tr!("Paylaşılan liste"), ..Default::default() }),
        share::Target::Album(id) => open_card(ui, Card { kind: "album".into(), key: id, title: tr!("Paylaşılan albüm"), ..Default::default() }),
        share::Target::Auth { token, provider, name, state } => {
            if !sync::take_login(&state) {
                toast(ui, &tr!("Bu giriş Vynz'den başlatılmadı ya da süresi doldu. Girişi yeniden başlat"));
                return;
            }
            let acc = sync::Account { token: token.clone(), provider, name, last_sync: 0 };
            if let Err(e) = sync::save_account(&acc) {
                toast(ui, &e);
                return;
            }
            // Yeni giriş: ortak tabanı sıfırla ki ilk eşitleme güvenli birleşim olsun.
            sync::clear_state();
            ui.set_sync_logged_in(true);
            ui.set_sync_label(acc.display_label().into());
            ui.set_welcome_login_open(false);
            mark_login_prompt_done();
            toast(ui, &tr!("Giriş yapıldı: {}", acc.display_label()));
            // Yerel veri boşsa (yeni kurulum) ayarlar ve kapaklar da buluttan gelir.
            let local_empty = with_state(|st| st.playlists.is_empty() && st.history.likes.is_empty());
            cloud_sync(ui, if local_empty { SyncMode::Restore } else { SyncMode::Auto });
        }
    }
}

fn play_shared_track(ui: &AppWindow, id: String) {
    toast(ui, &tr!("Paylaşılan şarkı açılıyor…"));
    let resolver = with_state(|st| st.resolver.clone());
    let weak = ui.as_weak();
    let want = id.clone();
    resolver.radio(&id, Prio::Now, Box::new(move |res| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let mut list: Vec<TrackInfo> = match res {
                Ok(l) => l.into_iter().map(radio_track).collect(),
                Err(e) => {
                    toast(&ui, &tr!("Paylaşılan şarkı açılamadı: {}", e));
                    return;
                }
            };
            let Some(pos) = list.iter().position(|t| t.id == want) else {
                toast(&ui, &tr!("Paylaşılan şarkı YouTube Music'te bulunamadı"));
                return;
            };
            let seed = list.remove(pos);
            let (old, old_index) = with_state(|st| (st.queue.clone(), st.index));
            let mut q = vec![seed.clone()];
            q.extend(with_state(|st| list.into_iter().filter(|t| !st.history.is_disliked(t)).collect::<Vec<_>>()));
            with_state(|st| st.shuffle_orig = None);
            play_list(&ui, q, 0, "shared");
            let msg = tr!("Paylaşılan şarkı: {}", seed.title);
            if old.is_empty() {
                toast(&ui, &msg);
            } else {
                toast_undo(&ui, &msg, Undo::Queue { queue: old, index: old_index });
            }
        });
    }));
}

fn menu_action(ui: &AppWindow, action: i32) {
    let Some(t) = with_state(|st| st.menu.take()) else { return };
    match action {
        0 => play_list(ui, vec![t], 0, "menu"),
        1 => {
            toast(ui, &tr!("Sıradaki: {}", t.title));
            play_next(ui, t);
        }
        2 => {
            toast(ui, &tr!("Kuyruğa eklendi: {}", t.title));
            add_to_queue(ui, t);
        }
        3 => start_radio(ui, t),
        11 => share_track(ui, &t),
        10 => {
            if downloads::path(&t.key()).is_some() {
                remove_download(ui, &t.key());
            } else if dl_state(&t.key()) >= 1.0 {
                cancel_download(ui, &t.key());
            } else {
                download_tracks(ui, vec![t]);
            }
        }
        9 => {
            let on = with_state(|st| st.history.toggle_boost(&t));
            toast(ui, &if on { tr!("Benzerleri daha sık önerilecek; ana sayfa yenilenince görünür") } else { tr!("Artık öne çıkarılmıyor") });
        }
        4 => {
            let l = with_state(|st| st.history.toggle_like(&t));
            if ui.get_now().key == t.key().as_str() {
                ui.set_liked(l);
            }
            refresh_liked(ui);
            toast(ui, &if l { tr!("Beğendiklerine eklendi") } else { tr!("Beğendiklerinden çıkarıldı") });
        }
        12 => {
            // Sanatçıya git: şarkının kendi kanal kimliği (çözücü videoId ile bulur).
            let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
            if !artist.is_empty() {
                open_artist_by_name(ui, &artist, &t.id);
            }
        }
        13 => {
            // Albüme git: şarkının "next" panelindeki albüm bağlantısı; bulunamazsa albüm adıyla ara.
            let weak = ui.as_weak();
            let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
            thread::spawn(move || {
                let id = core_client().track_links(&t.id, &artist).ok().and_then(|(_, album)| album);
                let _ = weak.upgrade_in_event_loop(move |ui| match id {
                    Some(id) => open_card(&ui, Card { kind: "album".into(), key: id, title: t.album.clone(), sub: artist, thumb: t.thumb.clone() }),
                    None if !t.album.is_empty() => {
                        let q = format!("{} {}", t.album, artist);
                        ui.invoke_run_query(q.into());
                    }
                    None => toast(&ui, &tr!("Bu şarkının albümü bulunamadı")),
                });
            });
        }
        5 => {
            let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
            if !artist.is_empty() {
                ui.invoke_go("search".into());
                search(ui, artist);
            }
        }
        6 => {
            let removed = with_state(|st| {
                let pi = st.current_pl?;
                let pl = st.playlists.get_mut(pi)?;
                let pos = pl.tracks.iter().position(|x| x.key() == t.key())?;
                let t = pl.tracks.remove(pos);
                let _ = library::save(&st.playlists);
                Some((pi, pos, t))
            });
            if let Some((pi, pos, t)) = removed {
                // Satırdaki × ile aynı: arama ve kaydırma yeri korunur
                sync_playlist_view(ui);
                refresh_playlists_ui_only(ui);
                toast_undo(ui, &tr!("Listeden çıkarıldı"), Undo::PlaylistTrack { pl: pi, pos, t });
            }
        }
        7 => {
            let (home_data, was_liked) = with_state(|st| {
                let was_liked = st.history.is_liked(&t.key());
                st.history.dislike_track(&t);
                ((!st.home.personal.is_empty() || !st.home.external.is_empty()).then(|| st.home.clone()), was_liked)
            });
            refresh_hidden(ui);
            refresh_liked(ui);
            if let Some(d) = home_data {
                show_home(ui, d);
            }
            if ui.get_has_now() && ui.get_now().key == t.key().as_str() {
                ui.set_liked(false);
            }
            purge_disliked(ui);
            let msg = tr!("Artık önerilmeyecek: {}", t.title);
            toast_undo(ui, &msg, Undo::Dislike { t, liked: was_liked });
        }
        8 => {
            let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
            if artist.is_empty() {
                return;
            }
            let home_data = with_state(|st| {
                st.history.dislike_artist(&artist);
                (!st.home.personal.is_empty() || !st.home.external.is_empty()).then(|| st.home.clone())
            });
            refresh_hidden(ui);
            if let Some(d) = home_data {
                show_home(ui, d);
            }
            let n = purge_disliked(ui);
            let msg = if n > 0 {
                tr!("Artık önerilmeyecek sanatçı: {} · kuyruktan {} şarkı çıkarıldı", artist, n)
            } else {
                tr!("Artık önerilmeyecek sanatçı: {}", artist)
            };
            toast_undo(ui, &msg, Undo::DislikeArtist(artist.clone()));
        }
        _ => {}
    }
}

/// "İlgilenmiyorum" / "Sanatçıyı önerme" sonrası: istenmeyen şarkıları kuyruktan çıkar; çalan
/// şarkı da istenmiyorsa kuyrukta ondan sonraki ilk uygun şarkıya geç. Çıkarılan sayıyı döner
/// (çalan dahil).
fn purge_disliked(ui: &AppWindow) -> usize {
    let (removed, play) = with_state(|st| {
        let cur = st.index;
        let cur_bad = cur.and_then(|i| st.queue.get(i)).is_some_and(|t| st.history.is_disliked(t));
        let mut kept = Vec::with_capacity(st.queue.len());
        let mut new_cur = None;
        let mut next_after_cur = None;
        let mut removed = 0;
        for (i, t) in std::mem::take(&mut st.queue).into_iter().enumerate() {
            let is_cur = Some(i) == cur;
            if st.history.is_disliked(&t) && !is_cur {
                removed += 1;
                continue;
            }
            if is_cur {
                new_cur = Some(kept.len());
            } else if cur_bad && next_after_cur.is_none() && cur.is_some_and(|c| i > c) {
                next_after_cur = Some(kept.len());
            }
            kept.push(t);
        }
        st.queue = kept;
        st.index = new_cur;
        if removed > 0 && st.appended.is_some() {
            st.player.send(Cmd::ClearNext);
            st.appended = None;
        }
        if !cur_bad {
            return (removed, None);
        }
        let Some(next) = next_after_cur else {
            // Sonrasında uygun şarkı yok: çalanı kuyrukta bırak, duraklat.
            st.player.send(Cmd::SetPause(true));
            return (removed, Some(None));
        };
        // Çalan şarkıyı da çıkar; sonraki uygun şarkı bir sola kayar.
        st.queue.remove(new_cur.unwrap_or(0));
        st.index = None;
        (removed + 1, Some(Some(next - 1)))
    });
    match play {
        Some(Some(i)) => play_index(ui, i),
        Some(None) => {
            ui.set_playing(false);
            toast(ui, &tr!("Kuyrukta başka uygun şarkı kalmadı"));
        }
        None => {}
    }
    if removed > 0 {
        queue_changed(ui);
    }
    removed
}

fn refresh_hidden(ui: &AppWindow) {
    let (artists, tracks) = with_state(|st| {
        let a: Vec<slint::SharedString> = st.history.disliked_artists.iter().map(|s| s.as_str().into()).collect();
        let t: Vec<slint::SharedString> = st
            .history
            .disliked_tracks
            .iter()
            .map(|x| {
                if x.artist.is_empty() {
                    x.title.as_str().into()
                } else {
                    format!("{} — {}", x.title, x.artist).into()
                }
            })
            .collect();
        (a, t)
    });
    ui.set_hidden_artists(ModelRc::new(VecModel::from(artists)));
    ui.set_hidden_tracks(ModelRc::new(VecModel::from(tracks)));
}

/// Seçicideki "Yeni liste": menü şarkısıyla birlikte oluştur, sayfayı değiştirme.
fn create_playlist_with_track(ui: &AppWindow, name: String) {
    let name = name.trim().to_string();
    if !playlist_name_error(&name, None).is_empty() {
        return;
    }
    let ok = with_state(|st| {
        let t = st.menu.take()?;
        st.playlists.insert(0, library::Playlist { name: name.clone(), origin: String::new(), tracks: vec![t], image: String::new(), hidden: false });
        // Açık liste indeksi bir kaydı.
        st.current_pl = st.current_pl.map(|i| i + 1);
        let _ = library::save(&st.playlists);
        Some(())
    });
    if ok.is_some() {
        if ui.get_current_playlist() >= 0 {
            ui.set_current_playlist(ui.get_current_playlist() + 1);
        }
        refresh_playlists(ui);
        toast(ui, &tr!("'{}' oluşturuldu ve şarkı eklendi", name));
    }
}

fn add_menu_track_to_playlist(ui: &AppWindow, pl_idx: usize) {
    let res = with_state(|st| {
        let t = st.menu.take()?;
        let pl = st.playlists.get_mut(pl_idx)?;
        let name = pl.name.clone();
        if pl.tracks.iter().any(|x| x.key() == t.key()) {
            return Some((name, false));
        }
        pl.tracks.push(t);
        let _ = library::save(&st.playlists);
        Some((name, true))
    });
    if let Some((name, added)) = res {
        refresh_playlists(ui);
        if with_state(|st| st.current_pl) == Some(pl_idx) {
            open_playlist(ui, pl_idx);
        }
        toast(ui, &if added { tr!("'{}' listesine eklendi", name) } else { tr!("Zaten '{}' listesinde", name) });
    }
}

// ---------- Veri yükleme ----------

/// Tür adının arayüz dilindeki karşılığı (GENRES sabit olduğu için çalışma anında).
fn tr_genre(label: &str) -> String {
    i18n::t(label)
}

/// Raf başlığı: içeride Türkçe anahtar olarak kalır (find_title, ends_with), ekranda çevrilir.
fn shelf_title(t: &str) -> String {
    if let Some(name) = t.strip_suffix(" ve benzerleri") {
        return tr!("{} ve benzerleri", name);
    }
    if let Some(name) = t.strip_prefix("Çünkü ").and_then(|x| x.strip_suffix(" dinliyorsun")) {
        return tr!("Çünkü {} dinliyorsun", name);
    }
    i18n::t(t)
}

fn home_cache() -> std::path::PathBuf {
    cache::dir().parent().map(|p| p.join("home.json")).unwrap_or_default()
}

fn greeting() -> String {
    let h = std::process::Command::new("date").arg("+%H").output().ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok()).unwrap_or(12);
    match h {
        5..=11 => tr!("Günaydın"),
        12..=17 => tr!("İyi günler"),
        18..=22 => tr!("İyi akşamlar"),
        _ => tr!("İyi geceler"),
    }
}

fn track_from_json(v: &serde_json::Value) -> Option<TrackInfo> {
    Some(TrackInfo {
        source: Source::Ytm,
        id: v.get("id")?.as_str()?.to_string(),
        title: v.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        artist: v.get("artist").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        album: v.get("album").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        duration: v.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        thumb: sources::ytm::big_thumb(v.get("thumb").and_then(|x| x.as_str()).unwrap_or("")),
        url: None,
    })
}

fn cards_from_json(v: Option<&serde_json::Value>) -> Vec<Card> {
    v.and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|c| serde_json::from_value::<Card>(c.clone()).ok()).map(|mut c| {
            c.thumb = sources::ytm::big_thumb(&c.thumb);
            c
        }).collect())
        .unwrap_or_default()
}

/// Keşfet verisinden raflar: trend şarkılar, ruh hâli, yeni çıkanlar, popüler sanatçılar.
fn explore_sections(d: &serde_json::Value) -> Vec<Section> {
    let mut out = Vec::new();
    let trending: Vec<TrackInfo> = d.get("trending").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(track_from_json).collect()).unwrap_or_default();
    if !trending.is_empty() {
        out.push(Section { title: "Trend şarkılar".into(), items: trending, cards: Vec::new(), style: 0, ..Default::default() });
    }
    for (key, title, style) in [("moods", "Ruh hâli ve türler", 4), ("releases", "Yeni albümler", 2), ("artists", "Türkiye'de popüler sanatçılar", 3)] {
        let cards = cards_from_json(d.get(key));
        if !cards.is_empty() {
            out.push(Section { title: title.into(), items: Vec::new(), cards, style, ..Default::default() });
        }
    }
    out
}

fn artists_summary(tracks: &[TrackInfo]) -> String {
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for t in tracks {
        let a = t.artist.split(',').next().unwrap_or("").trim();
        if !a.is_empty() && seen.insert(a.to_lowercase()) {
            names.push(a.to_string());
            if names.len() >= 3 {
                break;
            }
        }
    }
    if names.is_empty() {
        trn!("{n} şarkı", tracks.len())
    } else {
        tr!("{} ve daha fazlası", names.join(", "))
    }
}

/// Ana sayfayı diz: tekrar önlemeli, aşağı indikçe değişen görsel şablonlarla ritmik akış.
fn compose(st: &State, h: &HomeData) -> Vec<Section> {
    let mut out = compose_raw(st, h);
    interleave_shelves(&mut out);
    out
}

/// Rafın ekrandaki biçimi: kart şeritleri (0, 2, 3, 4…) aynı görünür, ötekiler kendine özgü.
fn shelf_look(style: i32) -> i32 {
    match style {
        1 | 5 | 6 | 7 => style,
        _ => 0,
    }
}

/// Akış düzeni: aynı biçimde iki raf (ör. iki liste bloğu) art arda gelmesin.
/// Çakışan rafın yerine ileriden farklı biçimli ilk raf çekilir; sıra başka türlü korunur.
fn interleave_shelves(v: &mut Vec<Section>) {
    for i in 1..v.len() {
        let prev = shelf_look(v[i - 1].style);
        if shelf_look(v[i].style) != prev {
            continue;
        }
        // Kart şeritlerinin art arda gelmesi olağan; yalnız özel biçimler ayrılır.
        if prev == 0 {
            continue;
        }
        if let Some(j) = (i + 1..v.len()).find(|&j| shelf_look(v[j].style) != prev) {
            let s = v.remove(j);
            v.insert(i, s);
        }
    }
}

fn compose_raw(st: &State, h: &HomeData) -> Vec<Section> {
    let p = &h.personal;
    let find_title = |list: &[Section], title: &str| list.iter().find(|s| s.title == title).cloned();
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let dedup = |items: Vec<TrackInfo>, seen: &mut HashSet<String>, keep_min: usize| -> Vec<TrackInfo> {
        let allowed: Vec<TrackInfo> = items.into_iter().filter(|t| !st.history.is_disliked(t)).collect();
        let mut fresh = Vec::new();
        for t in &allowed {
            if !seen.contains(&t.key()) {
                fresh.push(t.clone());
            }
        }
        let chosen = if fresh.len() >= keep_min { fresh } else { allowed };
        for t in &chosen {
            seen.insert(t.key());
        }
        chosen
    };

    // 1. Hızlı erişim (style 1: kompakt 2×4 kutucuklar)
    let quick = recommend::quick_picks(&st.history, p, &h.external, 8);
    if !quick.is_empty() {
        let fresh: Vec<bool> = quick.iter().map(|q| q.fresh).collect();
        let q: Vec<TrackInfo> = quick.into_iter().map(|q| q.track).collect();
        for t in &q {
            seen.insert(t.key());
        }
        out.push(Section { title: "Hızlı erişim".into(), items: q, cards: Vec::new(), style: 1, fresh, ..Default::default() });
    }

    // 2. Öne çıkan karışımlar (style 5: 2'li büyük vitrin kartları)
    let mix_sec = p.iter().find(|s| s.title.ends_with("için karışım")).cloned();
    let disc_sec = find_title(p, "Yeni keşifler");
    let mut feature_cards = Vec::new();
    if let Some(m) = &mix_sec {
        if !m.items.is_empty() {
            feature_cards.push(Card {
                kind: "mix".into(),
                key: "mix".into(),
                title: shelf_title(&m.title),
                sub: artists_summary(&m.items),
                thumb: m.items[0].thumb.clone(),
            });
        }
    }
    if let Some(d) = &disc_sec {
        if !d.items.is_empty() {
            feature_cards.push(Card {
                kind: "discover".into(),
                key: "discover".into(),
                title: tr!("Yeni keşifler"),
                sub: artists_summary(&d.items),
                thumb: d.items[0].thumb.clone(),
            });
        }
    }
    if !feature_cards.is_empty() {
        out.push(Section { title: "Sana özel".into(), items: Vec::new(), cards: feature_cards, style: 5, ..Default::default() });
    }
    // YouTube Music zevki: harmanlamanın görünür sonucu, kişisel karışımın hemen altında.
    if let Some(y) = find_title(p, YTM_TASTE) {
        let items = dedup(y.items, &mut seen, 4);
        if items.len() >= 4 {
            out.push(Section { title: YTM_TASTE.into(), items, cards: Vec::new(), style: 7, ..Default::default() });
        }
    }

    let ext_tracks: Vec<Section> = h.external.iter().filter(|s| s.style == 0).cloned().collect();
    let similar: Vec<Section> = p.iter().filter(|s| s.title.ends_with(" ve benzerleri")).cloned().collect();
    // Geçmiş, öne çıkarılanlar ya da Zevkler varsa sayfa kişisel raflarla başlar; genel
    // Türkiye vitrini en alta "Keşfet" olarak iner. Hiçbiri yoksa vitrin yedek olarak üstte kalır.
    let personalized = !st.history.is_empty() || !st.settings.taste_tracks.is_empty() || !st.settings.taste_genres.is_empty() || !st.settings.yt_seeds.is_empty();

    let spotlight = |out: &mut Vec<Section>, seen: &mut HashSet<String>, src: Option<Section>| {
        if let Some(sp) = src {
            let items = dedup(sp.items, seen, 4);
            if items.len() >= 4 {
                let title = if sp.title.ends_with(" ve benzerleri") {
                    format!("Çünkü {} dinliyorsun", sp.title.trim_end_matches(" ve benzerleri"))
                } else {
                    sp.title
                };
                out.push(Section { title, items, cards: Vec::new(), style: 7, ..Default::default() });
            }
        }
    };
    let recent = |out: &mut Vec<Section>, seen: &mut HashSet<String>| {
        if let Some(rec) = find_title(p, "Kaldığın yerden") {
            let items = dedup(rec.items, seen, 4);
            if items.len() >= 3 {
                out.push(Section { title: rec.title, items, cards: Vec::new(), style: 0, ..Default::default() });
            }
        }
    };

    if personalized {
        // 3. Çünkü X dinliyorsun (odak bandı)
        spotlight(&mut out, &mut seen, similar.first().cloned().or_else(|| mix_sec.clone()));
        // 4. Yeniden dinle; geçmiş azken seçilen türlerin çalma listeleri
        if let Some(a) = find_title(p, recommend::LISTEN_AGAIN) {
            let items = dedup(a.items, &mut seen, 4);
            if items.len() >= 4 {
                out.push(Section { title: a.title, items, cards: Vec::new(), style: 0, ..Default::default() });
            }
        } else if let Some(pl) = find_title(p, TASTE_PLAYLISTS) {
            out.push(pl);
        }
        // 5. İkinci sevilen sanatçının benzerleri
        if let Some(s) = similar.get(1) {
            let items = dedup(s.items.clone(), &mut seen, 6);
            if items.len() >= 6 {
                out.push(Section { title: s.title.clone(), items, cards: Vec::new(), style: 0, ..Default::default() });
            }
        }
        // 6. Kaldığın yerden
        recent(&mut out, &mut seen);
        // 7. Ruh hâli ve türler
        if let Some(moods) = find_title(&h.explore, "Ruh hâli ve türler") {
            out.push(moods);
        }
        // 8. Keşfet: Türkiye trendleri en altta, sevmediklerin ayıklanmış ve kısa.
        if let Some(c) = find_title(&h.explore, "Trend şarkılar") {
            let items: Vec<TrackInfo> = dedup(c.items, &mut seen, 6).into_iter().take(12).collect();
            if !items.is_empty() {
                out.push(Section { title: "Keşfet · Türkiye'de trend".into(), items, cards: Vec::new(), style: 6, ..Default::default() });
            }
        }
        if let Some(albums) = find_title(&h.explore, "Yeni albümler") {
            out.push(albums);
        }
        if let Some(artists) = find_title(&h.explore, "Türkiye'de popüler sanatçılar") {
            out.push(artists);
        }
        return out;
    }

    // Kişisel sinyal yok: genel vitrin (ilk açılış ya da sıfırlama sonrası; Zevkler ekranı da açılır).
    let chart_src = find_title(&h.explore, "Trend şarkılar").or_else(|| ext_tracks.first().cloned());
    if let Some(c) = chart_src {
        let items = dedup(c.items, &mut seen, 6);
        if !items.is_empty() {
            out.push(Section { title: c.title, items, cards: Vec::new(), style: 6, ..Default::default() });
        }
    }
    if let Some(artists) = find_title(&h.explore, "Türkiye'de popüler sanatçılar") {
        out.push(artists);
    }
    spotlight(&mut out, &mut seen, similar.first().cloned().or_else(|| mix_sec.clone()).or_else(|| ext_tracks.get(1).cloned()));
    if let Some(moods) = find_title(&h.explore, "Ruh hâli ve türler") {
        out.push(moods);
    }
    if let Some(albums) = find_title(&h.explore, "Yeni albümler") {
        out.push(albums);
    }
    recent(&mut out, &mut seen);
    for s in h.external.iter().filter(|s| s.style != 0).take(2) {
        out.push(s.clone());
    }
    out
}

const TASTE_PLAYLISTS: &str = "Zevkine göre çalma listeleri";
const YTM_TASTE: &str = "YouTube Music zevkinden";

/// Ana sayfayı göster.
fn show_home(ui: &AppWindow, data: HomeData) {
    let all: Vec<Section> = with_state(|st| {
        st.mix = data.personal.iter().find(|s| s.title.ends_with("için karışım")).map(|s| s.items.clone()).unwrap_or_default();
        st.discover = data.personal.iter().find(|s| s.title == "Yeni keşifler").map(|s| s.items.clone()).unwrap_or_default();
        let all = compose(st, &data);
        st.home = data;
        if let Some(first) = all.first() {
            for t in first.items.iter().take(3) {
                speculate(st, t);
            }
        }
        // "Karışımı çal" anında başlasın.
        for t in st.mix.clone().iter().take(2) {
            speculate(st, t);
        }
        st.shelves = all.clone();
        all
    });
    dbg(&format!("raflar: {}", all.iter().map(|s| format!("{} ({})", s.title, s.items.len() + s.cards.len())).collect::<Vec<_>>().join(" | ")));
    let mix_shelf = all.iter().position(|s| s.title.ends_with("için karışım")).map(|i| i as i32).unwrap_or(-1);
    let shelves: Vec<Shelf> = all
        .iter()
        .map(|s| Shelf { title: shelf_title(&s.title).into(), items: model_of(&s.items), cards: cards_of(&s.cards), style: s.style, fresh: ModelRc::new(VecModel::from(s.fresh.clone())) })
        .collect();
    ui.set_mix_shelf(mix_shelf);
    let mix_card_shelf = all
        .iter()
        .position(|s| s.style == 5 && s.cards.first().is_some_and(|c| c.kind == "mix"))
        .map(|i| i as i32)
        .unwrap_or(-1);
    ui.set_mix_card_shelf(mix_card_shelf);
    SHELF_PAGES.with(|m| m.borrow_mut().retain(|&(g, _), _| g != 0));
    ui.set_shelves(ModelRc::new(VecModel::from(shelves)));
    ui.set_has_mix(with_state(|st| !st.mix.is_empty()));
    ui.set_greeting(greeting().into());
    schedule_visible_art(ui);
}

thread_local! {
    static HOME_RETRY: (Timer, std::cell::Cell<u32>) = (Timer::default(), std::cell::Cell::new(0));
}

/// Öneriler bağlantı yüzünden gelmediyse 10 sn'den 60 sn'ye uzayan aralıkla, en çok 8 kez yeniden dene.
/// Bu zaten bir yeniden denemeyse true döner.
fn schedule_home_retry(ui: &AppWindow) -> bool {
    HOME_RETRY.with(|(timer, tries)| {
        let n = tries.get();
        if n < 8 {
            tries.set(n + 1);
            let weak = ui.as_weak();
            timer.start(TimerMode::SingleShot, Duration::from_secs((10u64 << n.min(3)).min(60)), move || {
                if let Some(ui) = weak.upgrade() {
                    load_home_with(&ui, false);
                }
            });
        }
        n > 0
    })
}

/// Kullanıcının seçtiği örnekler ile YouTube Music'ten gelenler, birer birer sırayla.
fn taste_pool(tastes: Vec<TrackInfo>, yt_seeds: &[TrackInfo]) -> Vec<TrackInfo> {
    // Eski sürümler YouTube Music şarkılarını örneklerin sonuna ekliyordu: iki kez sayma.
    let yt: HashSet<String> = yt_seeds.iter().map(TrackInfo::key).collect();
    let mut own = tastes.into_iter().filter(|t| !yt.contains(&t.key()));
    let mut from_yt = yt_seeds.iter().cloned();
    let mut out = Vec::new();
    loop {
        let (a, b) = (own.next(), from_yt.next());
        if a.is_none() && b.is_none() {
            return out;
        }
        out.extend(a);
        out.extend(b);
    }
}

fn load_home(ui: &AppWindow) {
    load_home_with(ui, true);
}

fn load_home_with(ui: &AppWindow, from_cache: bool) {
    // Önce son hesaplanan ana sayfa: açılış anında dolu bir sayfa (yenilemede atlanır).
    if let Some(cached) = from_cache
        .then(|| std::fs::read(home_cache()).ok().and_then(|r| serde_json::from_slice::<HomeData>(&r).ok()))
        .flatten()
    {
        show_home(ui, cached);
        ui.set_home_loading(false);
    }
    let yt_seeds = with_state(|st| if yt_oauth_ready() { st.settings.yt_seeds.clone() } else { Vec::new() });
    let (providers, resolver, history_snapshot, taste_tracks, taste_genres, blocked_genres, taste_cache) = with_state(|st| {
        (
            st.providers.clone(),
            st.resolver.clone(),
            st.history.snapshot(),
            st.settings.taste_tracks.clone(),
            st.settings.taste_genres.clone(),
            st.settings.blocked_genres.clone(),
            st.taste_cache.clone(),
        )
    });
    let weak = ui.as_weak();
    thread::spawn(move || {
        // Keşfet isteği hemen yola çıksın.
        let (etx, erx) = mpsc::channel();
        resolver.request(serde_json::json!({"op": "explore"}), Prio::Soon, Box::new(move |r| {
            let _ = etx.send(r);
        }));
        let mut external = Vec::new();
        let mut errors = Vec::new();
        for p in &providers {
            match p.home() {
                Ok(mut s) => external.append(&mut s),
                Err(e) => errors.push(format!("{}: {e}", source_name(p.source()))),
            }
        }
        // Kullanıcı tür seçti ama tek tek şarkı işaretlemediyse, seçili türlerden 1'er tohum şarkı al.
        let mut effective_taste_tracks = taste_tracks;
        if effective_taste_tracks.is_empty() && !taste_genres.is_empty() {
            if let Some(ytm) = providers.iter().find(|p| p.source() == Source::Ytm) {
                for gid in taste_genres.iter().take(4) {
                    if let Some(list) = taste_cache.get(gid) {
                        if let Some(t) = list.first() {
                            effective_taste_tracks.push(t.clone());
                            continue;
                        }
                    }
                    if let Some(q) = recommend::genre_query(gid) {
                        if let Ok(found) = ytm.search(q, 3) {
                            if let Some(t) = found.into_iter().next() {
                                effective_taste_tracks.push(t);
                            }
                        }
                    }
                }
            }
        }
        let mut blocked_artists = HashSet::new();
        for gid in &blocked_genres {
            if let Some(list) = taste_cache.get(gid) {
                for t in list {
                    blocked_artists.insert(history::artist_id(t));
                }
            }
        }
        let effective_taste_tracks = taste_pool(effective_taste_tracks, &yt_seeds);
        let hist_seeds = recommend::seeds_with_tastes(&history_snapshot, &effective_taste_tracks);
        // Geçmiş ve Zevkler boşsa tohumlar YouTube Music'in genel önerilerinden.
        let seeds = if hist_seeds.is_empty() {
            external.iter().find(|s| s.style == 0).map(|s| s.items.iter().filter(|t| t.source == Source::Ytm).take(3).map(|t| (t.clone(), 0.6)).collect()).unwrap_or_default()
        } else {
            hist_seeds
        };
        let (tx, rx) = mpsc::channel();
        for (seed, _) in &seeds {
            let tx = tx.clone();
            let key = seed.key();
            resolver.radio(&seed.id, Prio::Soon, Box::new(move |r| {
                let _ = tx.send((key, r));
            }));
        }
        // YouTube Music zevki: her gün başka 3 YTM tohumunun radyosu (harmanlamanın görünür bölümü).
        let ytm_picks: Vec<TrackInfo> = if yt_seeds.is_empty() {
            Vec::new()
        } else {
            let day = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) / 86400) as usize;
            let n = yt_seeds.len();
            let mut picks: Vec<TrackInfo> = Vec::new();
            for k in 0..n {
                let t = &yt_seeds[(day * 3 + k) % n];
                if !picks.iter().any(|p| history::artist_id(p) == history::artist_id(t)) {
                    picks.push(t.clone());
                }
                if picks.len() == 3 {
                    break;
                }
            }
            picks
        };
        let ytm_keys: Vec<String> = ytm_picks.iter().map(|t| format!("ytm:{}", t.key())).collect();
        for (seed, key) in ytm_picks.iter().zip(ytm_keys.iter()) {
            let tx = tx.clone();
            let key = key.clone();
            resolver.radio(&seed.id, Prio::Soon, Box::new(move |r| {
                let _ = tx.send((key, r));
            }));
        }
        let expected = seeds.len() + ytm_picks.len();
        drop(tx);
        // Topluluk listeleri yalnız seçili türlerden, "Yeniden dinle" kurulacak kadar geçmiş yokken.
        // Sanatçı adıyla aramak o adı taşıyan rastgele kullanıcı listelerini getiriyordu.
        let (ptx, prx) = mpsc::channel();
        let mut queries: Vec<String> = Vec::new();
        if recommend::listen_again(&history_snapshot).len() < 4 {
            for gid in taste_genres.iter().take(3) {
                if let Some((_, name, _)) = recommend::GENRES.iter().find(|(g, _, _)| g == gid) {
                    queries.push(tr!("{} karışım", name));
                }
            }
        }
        if !queries.is_empty() {
            resolver.request(serde_json::json!({"op": "playlists", "queries": queries, "per": 3}), Prio::Soon, Box::new(move |r| {
                let _ = ptx.send(r);
            }));
        } else {
            drop(ptx);
        }
        let mut radios = HashMap::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while radios.len() < expected {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left) {
                Ok((key, Ok(list))) => {
                    radios.insert(key, list.into_iter().map(radio_track).collect::<Vec<_>>());
                }
                Ok((_, Err(e))) => errors.push(format!("radyo: {e}")),
                Err(_) => break,
            }
        }
        let explore = match erx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(d)) => explore_sections(&d),
            Ok(Err(e)) => {
                errors.push(format!("keşfet: {e}"));
                Vec::new()
            }
            Err(_) => Vec::new(),
        };
        let ytm_radios: Vec<Vec<TrackInfo>> = ytm_keys.iter().filter_map(|k| radios.remove(k)).collect();
        let mut personal = recommend::build_with_blocked(&history_snapshot, &seeds, &radios, &blocked_artists);
        if !ytm_radios.is_empty() {
            // Radyoları sırayla harmanla; tohumların kendisi ve engelli sanatçılar dışarıda.
            let mut seen: HashSet<String> = ytm_picks.iter().map(TrackInfo::key).collect();
            let mut items = Vec::new();
            let longest = ytm_radios.iter().map(Vec::len).max().unwrap_or(0);
            for i in 0..longest {
                for r in &ytm_radios {
                    if let Some(t) = r.get(i) {
                        if !blocked_artists.contains(&history::artist_id(t)) && !history_snapshot.is_disliked(t) && seen.insert(t.key()) {
                            items.push(t.clone());
                        }
                    }
                }
            }
            items.truncate(30);
            if items.len() >= 4 {
                personal.push(Section { title: YTM_TASTE.into(), items, cards: Vec::new(), style: 0, ..Default::default() });
            }
        }
        if let Ok(Ok(d)) = prx.recv_timeout(Duration::from_secs(8)) {
            let cards = cards_from_json(d.get("cards"));
            if cards.len() >= 3 {
                personal.push(Section { title: TASTE_PLAYLISTS.into(), items: Vec::new(), cards, style: 2, ..Default::default() });
            }
        }
        let data = HomeData { personal, external, explore };
        // Bağlantı yokken eldeki dolu sayfa (ve önbelleği) eksik sonuçla ezilmez.
        let offline = data.external.is_empty() && data.explore.is_empty() && errors.iter().any(|e| is_net_error(e));
        let keep = offline && home_cache().exists();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let mut data = data;
            // Keşfet isteği tek başına düşerse (zaman aşımı/hata) raflar sessizce kayboluyordu:
            // son başarılı keşfet verisi yerinde kalsın.
            if data.explore.is_empty() {
                data.explore = with_state(|st| st.home.explore.clone());
                if !data.explore.is_empty() {
                    dbg("keşfet gelmedi, önceki raflar korunuyor");
                }
            }
            if !offline && (!data.personal.is_empty() || !data.external.is_empty()) {
                let _ = std::fs::write(home_cache(), serde_json::to_vec(&data).unwrap_or_default());
            }
            let empty = data.external.is_empty() && data.explore.is_empty();
            if !keep {
                show_home(&ui, data);
            }
            ui.set_home_loading(false);
            ui.set_home_refreshing(false);
            let retrying = if offline { schedule_home_retry(&ui) } else { HOME_RETRY.with(|(_, n)| n.replace(0)) > 0 };
            if let Some(e) = errors.first() {
                // Kendiliğinden denemeler aynı bildirimi yinelemez
                if empty && !retrying {
                    toast(&ui, &tr!("Öneriler alınamadı: {}", e));
                }
            }
        });
    });
}

// ---------- Koleksiyonlar (liste, albüm, sanatçı, ruh hâli) ----------

/// Üst sayfayı aç: ruh hâli → liste iki katlı olabilir; aynı türden yeni sayfa üsttekinin yerine geçer.
fn open_sheet(ui: &AppWindow, kind: &str) {
    let closed = ui.get_sheet().is_empty(); // kenar çubuğu go() ile kapatmış olabilir
    with_state(|st| {
        if closed {
            st.sheets.clear();
        }
        if st.sheets.last().map(|x| x.as_str()) == Some(kind) {
            st.sheets.pop();
        }
        st.sheets.retain(|x| x != kind);
        st.sheets.push(kind.to_string());
    });
    ui.set_lyrics_open(false);
    ui.set_sheet(kind.into());
    ui.set_sheet_gen(ui.get_sheet_gen() + 1);
}

/// "A, B & C feat. D" → ["A", "B", "C", "D"] (sırayla, tekrarsız).
fn split_artists(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut t = s.to_string();
    for sep in [" & ", " feat. ", " ft. ", " Feat. ", " x ", " X ", " ve "] {
        t = t.replace(sep, ",");
    }
    for p in t.split(',') {
        let p = p.trim();
        if !p.is_empty() && p != "—" && !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    }
    out
}

/// Sanatçı adından sanatçı sayfası (kanal kimliğini çözücü bulur).
fn open_artist_by_name(ui: &AppWindow, name: &str, vid: &str) {
    let c = Card { kind: "artist".into(), key: format!("find:{name}\t{vid}"), title: name.to_string(), sub: String::new(), thumb: String::new() };
    open_artist(ui, c);
}

/// Sanatçı sayfası: afiş, popüler şarkılar, albümler, single'lar, benzer sanatçılar, hakkında.
fn open_artist(ui: &AppWindow, c: Card) {
    ui.set_artist_followed(with_state(|st| st.follows.iter().any(|f| f.key == c.key)));
    ui.set_artist_name(c.title.as_str().into());
    ui.set_artist_sub("".into());
    ui.set_artist_desc("".into());
    ui.set_artist_tracks(ModelRc::new(VecModel::from(Vec::<Track>::new())));
    ui.set_artist_shelves(ModelRc::new(VecModel::from(Vec::<Shelf>::new())));
    ui.set_has_banner(false);
    ui.set_artist_expanded(false);
    ui.set_artist_loading(true);
    open_sheet(ui, "artist");
    let seq = with_state(|st| {
        st.coll_gen += 1;
        st.artist = None;
        st.banner_key = format!("banner-{}", c.art_key());
        st.coll_gen
    });
    let resolver = with_state(|st| st.resolver.clone());
    let weak = ui.as_weak();
    let req = serde_json::json!({"op": "collection", "kind": "artist", "key": c.key});
    resolver.request(req, Prio::Now, Box::new(move |res| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if with_state(|st| st.coll_gen) != seq {
                return;
            }
            ui.set_artist_loading(false);
            let d = match res {
                Ok(d) => d,
                Err(e) => {
                    toast(&ui, &tr!("Sanatçı açılamadı: {}", e));
                    return;
                }
            };
            let text = |k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let tracks: Vec<TrackInfo> = d.get("tracks").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(track_from_json).collect()).unwrap_or_default();
            let shelves: Vec<Section> = d
                .get("shelves")
                .and_then(|x| x.as_array())
                .map(|a| {
                    a.iter()
                        .map(|s| Section {
                            title: s.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            items: Vec::new(),
                            cards: cards_from_json(s.get("cards")),
                            style: s.get("style").and_then(|x| x.as_i64()).unwrap_or(2) as i32,
            ..Default::default()
        })
                        .filter(|s| !s.cards.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let name = text("title");
            if !name.is_empty() {
                ui.set_artist_name(name.into());
            }
            ui.set_artist_sub(text("sub").into());
            ui.set_artist_desc(text("desc").into());
            let banner = text("banner");
            with_state(|st| {
                for t in tracks.iter().take(2) {
                    speculate(st, t);
                }
                st.artist = Some((c, tracks.clone(), shelves.clone()));
            });
            // Afiş kapak kuyruğunu beklemesin: kendi iş parçacığında.
            if !banner.is_empty() {
                let key = format!("W|{}", with_state(|st| st.banner_key.clone()));
                let weak = ui.as_weak();
                ART_IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
                thread::spawn(move || {
                    match art::load_wide(&key[2..], &banner, 1200, 500) {
                        Ok(a) => {
                            let _ = weak.upgrade_in_event_loop(move |ui| apply_art(&ui, key, a));
                        }
                        Err(_) => {
                            let _ = weak.upgrade_in_event_loop(move |ui| art_failed(Some(&ui), key));
                        }
                    }
                });
            }
            SHELF_PAGES.with(|m| m.borrow_mut().retain(|&(g, _), _| g != 2));
            ui.set_artist_tracks(model_of(&tracks));
            let sh: Vec<Shelf> = shelves.iter().map(|s| Shelf { title: shelf_title(&s.title).into(), items: model_of(&s.items), cards: cards_of(&s.cards), style: s.style, fresh: ModelRc::new(VecModel::from(s.fresh.clone())) }).collect();
            ui.set_artist_shelves(ModelRc::new(VecModel::from(sh)));
            schedule_visible_art(&ui);
            // Test kancası: sanal masaüstünde tekerlek Slint'e ulaşmıyor.
            if let Some(px) = std::env::var("VYNZ_SHEET_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
                ui.set_scroll_request(px);
            }
        });
    }));
}

/// Basit karıştırma (xorshift; ek bağımlılık gerekmez).
fn shuffled(mut v: Vec<TrackInfo>) -> Vec<TrackInfo> {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
    v
}

fn close_sheets(ui: &AppWindow) {
    with_state(|st| st.sheets.clear());
    ui.set_sheet("".into());
    drop_banner(ui);
}

/// Sanatçı sayfası kapanınca afişi (~2.4 MB RGBA) bellekten at.
/// Sayfa kapanış geçişi sürerken yerinde kalır; o arada yeni sanatçı açılırsa dokunulmaz.
fn drop_banner(ui: &AppWindow) {
    // Geç gelen afiş iş parçacığı kapanmış sayfaya yazmasın.
    with_state(|st| st.banner_key.clear());
    let a = ui.global::<Anim>();
    if !a.get_on() || !a.get_page() {
        drop_banner_now(ui);
        return;
    }
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(240), move || {
        let Some(ui) = weak.upgrade() else { return };
        if !with_state(|st| st.sheets.iter().any(|s| s == "artist")) {
            drop_banner_now(&ui);
        }
    });
}

fn drop_banner_now(ui: &AppWindow) {
    ui.set_has_banner(false);
    ui.set_artist_banner(Image::default());
    // Geç gelen afiş iş parçacığı kapanmış sayfaya yazmasın.
    with_state(|st| st.banner_key.clear());
    let keys: Vec<String> = BANNER_ORDER.with(|o| o.borrow_mut().drain(..).collect());
    ARTS.with(|m| {
        let mut map = m.borrow_mut();
        for k in &keys {
            map.remove(k);
        }
    });
    with_state(|st| {
        for k in keys {
            st.requested.remove(&k);
        }
    });
}

fn sheet_back(ui: &AppWindow) {
    let top = with_state(|st| {
        st.sheets.pop();
        st.coll_gen += 1; // bekleyen yanıt kapanan sayfaya yazmasın
        st.sheets.last().cloned()
    });
    ui.set_coll_loading(false);
    ui.set_artist_loading(false);
    if !with_state(|st| st.sheets.iter().any(|s| s == "artist")) {
        drop_banner(ui);
    }
    ui.set_sheet(top.unwrap_or_default().into());
}

fn open_card(ui: &AppWindow, c: Card) {
    if c.kind == "mix" {
        let list = with_state(|st| st.mix.clone());
        if !list.is_empty() {
            play_list(ui, list, 0, "mix");
        }
        return;
    }
    if c.kind == "discover" {
        let list = with_state(|st| st.discover.clone());
        if !list.is_empty() {
            play_list(ui, list, 0, "discover");
        }
        return;
    }
    if c.kind == "saved" {
        if let Some(i) = c.key.strip_prefix("saved-").and_then(|x| x.parse::<usize>().ok()) {
            open_playlist(ui, i);
            close_sheets(ui);
            ui.set_view("playlist".into());
        }
        return;
    }
    if c.kind == "artist" {
        open_artist(ui, c);
        return;
    }
    let mood = c.kind == "mood";
    ui.set_coll_loading(true);
    if mood {
        ui.set_browse_title(c.title.as_str().into());
        ui.set_browse_cards(ModelRc::new(VecModel::from(Vec::<CardUi>::new())));
    } else {
        ui.set_coll_title(c.title.as_str().into());
        ui.set_coll_sub(c.sub.as_str().into());
        ui.set_coll_kind(card_kind(&c.kind));
        ui.set_coll_tracks(ModelRc::new(VecModel::from(Vec::<Track>::new())));
        ui.set_coll_artist("".into());
        ui.set_coll_duration("".into());
        ui.set_coll_has_art(false);
    }
    open_sheet(ui, if mood { "browse" } else { "collection" });
    let seq = with_state(|st| {
        st.coll_gen += 1;
        st.coll_gen
    });
    let resolver = with_state(|st| st.resolver.clone());
    let weak = ui.as_weak();
    let req = serde_json::json!({"op": "collection", "kind": c.kind, "key": c.key});
    resolver.request(req, Prio::Now, Box::new(move |res| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if with_state(|st| st.coll_gen) != seq {
                return; // bu arada başka bir sayfa açıldı
            }
            ui.set_coll_loading(false);
            let d = match res {
                Ok(d) => d,
                Err(e) => {
                    toast(&ui, &tr!("Açılamadı: {}", e));
                    return;
                }
            };
            if mood {
                let cards = cards_from_json(d.get("cards"));
                with_state(|st| {
                    st.browse = cards.clone();
                });
                ui.set_browse_cards(cards_of(&cards));
                schedule_visible_art(&ui);
            } else {
                let tracks: Vec<TrackInfo> = d.get("tracks").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(track_from_json).collect()).unwrap_or_default();
                if let Some(t) = d.get("title").and_then(|x| x.as_str()).filter(|t| !t.is_empty()) {
                    ui.set_coll_title(t.into());
                }
                let artist = d.get("artist").and_then(|x| x.as_str()).unwrap_or_default().to_string();
                let artist_id = d.get("artist_id").and_then(|x| x.as_str()).unwrap_or_default().to_string();
                if let Some(sub) = d.get("sub").and_then(|x| x.as_str()).filter(|_| !artist.is_empty()) {
                    ui.set_coll_sub(sub.into());
                }
                ui.set_coll_artist(artist.as_str().into());
                ui.set_coll_duration(format_total_duration(&tracks).into());
                // Başlık kapağı: koleksiyonun kendi görseli (ilk şarkının önbellekteki video karesi değil).
                let thumb = d.get("thumb").and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(str::to_string).unwrap_or_else(|| c.thumb.clone());
                if !thumb.is_empty() {
                    let k = format!("coll-{}", c.art_key());
                    with_state(|st| st.coll_cover_key = k.clone());
                    let url = sources::ytm::big_thumb(&thumb);
                    let key = format!("C|{k}");
                    let weak = ui.as_weak();
                    ART_IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
                    thread::spawn(move || match art::load(&key[2..], &url, art::BIG) {
                        Ok(a) => {
                            let _ = weak.upgrade_in_event_loop(move |ui| apply_art(&ui, key, a));
                        }
                        Err(_) => {
                            let _ = weak.upgrade_in_event_loop(move |ui| art_failed(Some(&ui), key));
                        }
                    });
                }
                with_state(|st| st.coll_artist = (!artist.is_empty()).then(|| (artist.clone(), artist_id.clone())));
                with_state(|st| {
                    for t in tracks.iter().take(2) {
                        speculate(st, t);
                    }
                    st.coll = Some((c, tracks.clone()));
                });
                ui.set_coll_tracks(model_of(&tracks));
                schedule_visible_art(&ui);
            }
        });
    }));
}

fn save_collection(ui: &AppWindow) {
    let saved = with_state(|st| {
        let (c, tracks) = st.coll.clone()?;
        if tracks.is_empty() {
            return None;
        }
        let pl = library::Playlist { name: ui.get_coll_title().to_string(), origin: format!("ytm:{}", c.key), tracks, image: String::new(), hidden: true };
        let (new_n, _) = upsert_playlists(st, vec![pl]);
        Some(new_n > 0)
    });
    if let Some(is_new) = saved {
        refresh_playlists(ui);
        if is_new {
            toast_library(ui, &tr!("“{}” Kitaplık'a kaydedildi", ui.get_coll_title()));
        } else {
            toast_library(ui, &tr!("“{}” zaten Kitaplık'taydı, güncellendi", ui.get_coll_title()));
        }
    }
}

fn top_ui(t: &Top) -> TopResult {
    let (kind, title, sub, key) = match t {
        Top::Song(t) => (0, t.title.clone(), tr!("Şarkı · {}", t.artist), t.key()),
        Top::Card(c) => (card_kind(&c.kind).min(3), c.title.clone(), c.sub.clone(), c.art_key()),
    };
    let (art, has_art) = ARTS.with(|a| a.borrow().get(&key).map(|(i, _)| (i.clone(), true))).unwrap_or_default();
    TopResult { kind, title: title.into(), sub: sub.into(), art, has_art }
}

fn top_key(t: &Top) -> String {
    match t {
        Top::Song(t) => t.key(),
        Top::Card(c) => c.art_key(),
    }
}

/// Arama: YouTube Music (sıcak yardımcı, ~0.5-1 sn) hemen gösterilir; SoundCloud arkadan eklenir.
fn search(ui: &AppWindow, query: String) {
    let (seq, resolver, sc) = with_state(|st| {
        st.search_seq += 1;
        st.search_kinds_done.clear();
        (st.search_seq, st.resolver.clone(), provider(st, Source::SoundCloud))
    });
    ui.set_searching(true);
    ui.set_sc_searching(sc.is_some());
    ui.set_last_query(query.as_str().into());
    let weak = ui.as_weak();
    let req = serde_json::json!({"op": "search", "q": query});
    resolver.request(req, Prio::Now, Box::new(move |res| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if with_state(|st| st.search_seq) != seq {
                return; // daha yeni bir arama var
            }
            ui.set_searching(false);
            let d = match res {
                Ok(d) => d,
                Err(e) => {
                    toast(&ui, &tr!("Arama hatası: {}", e));
                    return;
                }
            };
            let songs: Vec<TrackInfo> = d.get("songs").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(track_from_json).collect()).unwrap_or_default();
            let mut shelves = Vec::new();
            for (k, title, style) in [("albums", "Albümler", 2), ("artists", "Sanatçılar", 3), ("playlists", "Listeler", 2)] {
                let cards = cards_from_json(d.get(k));
                if !cards.is_empty() {
                    shelves.push(Section { title: title.into(), items: Vec::new(), cards, style, ..Default::default() });
                }
            }
            let top = d.get("top").filter(|t| !t.is_null()).and_then(|t| {
                if t.get("kind").and_then(|k| k.as_str()) == Some("song") {
                    t.get("track").and_then(track_from_json).map(Top::Song)
                } else {
                    t.get("card").and_then(|c| serde_json::from_value::<Card>(c.clone()).ok()).map(|mut c| {
                        c.thumb = sources::ytm::big_thumb(&c.thumb);
                        Top::Card(c)
                    })
                }
            });
            with_state(|st| {
                match &top {
                    Some(Top::Song(t)) => {
                        remember_thumb(&t.key(), &t.thumb);
                        speculate(st, t);
                    }
                    Some(Top::Card(c)) => remember_thumb(&c.art_key(), &c.thumb),
                    None => {}
                }
                for t in songs.iter().take(2) {
                    speculate(st, t);
                }
                st.results = songs.clone();
                st.search_shelves = shelves.clone();
                st.top = top.clone();
            });
            SHELF_PAGES.with(|m| m.borrow_mut().retain(|&(g, _), _| g != 1));
            ui.set_results(model_of(&songs));
            ui.set_has_top(top.is_some());
            if let Some(t) = &top {
                ui.set_search_top(top_ui(t));
            }
            set_search_shelves_ui(&ui, &shelves);
            schedule_visible_art(&ui);
            if ui.get_search_tab() >= 2 {
                search_tab(&ui, ui.get_search_tab());
            }
        });
    }));
    // SoundCloud arkadan (yavaş, ~3-5 sn): gelince listeye eklenir.
    if let Some(sc) = sc {
        let weak = ui.as_weak();
        thread::spawn(move || {
            let r = sc.search(&query, 15);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if with_state(|st| st.search_seq) != seq {
                    return;
                }
                ui.set_sc_searching(false);
                if let Ok(found) = r {
                    let all = with_state(|st| {
                        st.results.extend(found);
                        st.results.clone()
                    });
                    ui.set_results(model_of(&all));
                    schedule_visible_art(&ui);
                }
            });
        });
    }
}

fn set_search_shelves_ui(ui: &AppWindow, shelves: &[Section]) {
    let sh: Vec<Shelf> = shelves.iter().map(|s| Shelf { title: shelf_title(&s.title).into(), items: model_of(&s.items), cards: cards_of(&s.cards), style: s.style, fresh: ModelRc::new(VecModel::from(s.fresh.clone())) }).collect();
    ui.set_search_shelves(ModelRc::new(VecModel::from(sh)));
}

/// İçerik dili için YouTube Music istemcisi (hl, gl arayüz dilinden).
fn core_client() -> vynz_core::innertube::Client {
    let (hl, gl) = match i18n::lang() {
        "tr" => ("tr", "TR"),
        "pt_BR" => ("pt", "BR"),
        _ => ("en", "US"),
    };
    vynz_core::innertube::Client::new(hl, gl)
}

/// Albümler / Sanatçılar / Listeler sekmesi: o türde ayrı, süzgeçli arama (eskiden yalnız
/// karışık sonuçtaki birkaç kart süzülüyordu). Her sorgu ve tür için bir kez.
fn search_tab(ui: &AppWindow, tab: i32) {
    let (kind, title, style) = match tab {
        2 => ("album", "Albümler", 2),
        3 => ("artist", "Sanatçılar", 3),
        4 => ("playlist", "Listeler", 2),
        _ => return,
    };
    let q = ui.get_last_query().to_string();
    if q.is_empty() || ui.get_searching() {
        return;
    }
    let seq = with_state(|st| {
        if !st.search_kinds_done.insert(tab) {
            return None;
        }
        Some(st.search_seq)
    });
    let Some(seq) = seq else { return };
    ui.set_searching(true);
    let weak = ui.as_weak();
    thread::spawn(move || {
        let r = core_client().search_kind(&q, kind);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if with_state(|st| st.search_seq) != seq {
                return;
            }
            ui.set_searching(false);
            let cards: Vec<Card> = match r {
                Ok(c) => c.into_iter().map(|mut c| {
                    c.thumb = sources::ytm::big_thumb(&c.thumb);
                    c
                }).collect(),
                Err(e) => {
                    with_state(|st| st.search_kinds_done.remove(&tab));
                    toast(&ui, &tr!("Arama hatası: {}", e));
                    return;
                }
            };
            if cards.is_empty() {
                return;
            }
            let shelves = with_state(|st| {
                let sec = Section { title: title.into(), items: Vec::new(), cards, style, ..Default::default() };
                match st.search_shelves.iter_mut().find(|s| s.title == title) {
                    Some(s) => *s = sec,
                    None => st.search_shelves.push(sec),
                }
                st.search_shelves.clone()
            });
            SHELF_PAGES.with(|m| m.borrow_mut().retain(|&(g, _), _| g != 1));
            set_search_shelves_ui(&ui, &shelves);
            schedule_visible_art(&ui);
        });
    });
}

const RECENT_SEARCHES_MAX: usize = 8;

fn recent_searches_path() -> std::path::PathBuf {
    paths::data_dir().join("search_history.json")
}

fn follows_path() -> std::path::PathBuf {
    paths::data_dir().join("follows.json")
}

fn load_follows() -> Vec<Card> {
    std::fs::read(follows_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_follows(list: &[Card]) {
    let _ = std::fs::create_dir_all(paths::data_dir());
    let tmp = follows_path().with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec(list).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, follows_path());
    }
}

/// Sanatçı sayfasındaki "Takip et": açık sanatçıyı ekler ya da çıkarır.
fn toggle_follow(ui: &AppWindow) {
    let r = with_state(|st| {
        let c = st.artist.as_ref()?.0.clone();
        if c.key.is_empty() {
            return None;
        }
        let on = if let Some(pos) = st.follows.iter().position(|f| f.key == c.key) {
            st.follows.remove(pos);
            false
        } else {
            let mut f = c.clone();
            f.kind = "artist".into();
            f.sub = String::new();
            st.follows.insert(0, f);
            true
        };
        save_follows(&st.follows);
        Some((on, c.title))
    });
    if let Some((on, name)) = r {
        ui.set_artist_followed(on);
        refresh_lib_view(ui);
        toast_library(ui, &if on { tr!("{} takip ediliyor", name) } else { tr!("{} takipten çıkarıldı", name) });
    }
}

/// Kitaplık: arama, süzgeç ve sıralamaya göre kart konumları (-1 gizli) ve sanatçı rafı.
fn refresh_lib_view(ui: &AppWindow) {
    let q = ui.get_lib_query().to_string().to_lowercase();
    let q = q.trim();
    let f = ui.get_lib_filter();
    let sort = ui.get_lib_sort();
    let (slots, count, show_liked, artists) = with_state(|st| {
        let liked = tr!("Beğendiklerim").to_lowercase();
        let show_liked = (f == 0 || f == 1) && (q.is_empty() || liked.contains(q));
        let mut idx: Vec<usize> = (0..st.playlists.len())
            .filter(|&i| {
                let p = &st.playlists[i];
                let saved = p.origin.starts_with("ytm:");
                let kind_ok = match f {
                    0 => true,
                    1 => !saved,
                    2 => saved,
                    _ => false,
                };
                kind_ok && (q.is_empty() || p.name.to_lowercase().contains(q))
            })
            .collect();
        match sort {
            1 => idx.sort_by_key(|&i| st.playlists[i].name.to_lowercase()),
            2 => idx.sort_by_key(|&i| std::cmp::Reverse(st.playlists[i].tracks.len())),
            _ => {}
        }
        let base = show_liked as i32;
        let mut slots = vec![-1; st.playlists.len()];
        for (pos, &i) in idx.iter().enumerate() {
            slots[i] = base + pos as i32;
        }
        let artists: Vec<Card> = st.follows.iter().filter(|a| q.is_empty() || a.title.to_lowercase().contains(q)).cloned().collect();
        st.lib_artists = artists.clone();
        (slots, idx.len() as i32 + base, show_liked, artists)
    });
    ui.set_lib_slots(ModelRc::new(VecModel::from(slots)));
    ui.set_lib_count(count);
    ui.set_lib_show_liked(show_liked);
    let shelves: Vec<Shelf> = if artists.is_empty() {
        Vec::new()
    } else {
        vec![Shelf {
            title: tr!("Takip ettiğin sanatçılar").into(),
            items: model_of(&[]),
            cards: cards_of(&artists),
            style: 3,
            fresh: ModelRc::new(VecModel::from(Vec::<bool>::new())),
        }]
    };
    ui.set_lib_shelves(ModelRc::new(VecModel::from(shelves)));
}

fn load_recent_searches() -> Vec<String> {
    std::fs::read(recent_searches_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_recent_searches(ui: &AppWindow, list: &[String]) {
    let _ = std::fs::create_dir_all(paths::data_dir());
    let _ = std::fs::write(recent_searches_path(), serde_json::to_vec(list).unwrap_or_default());
    let m: Vec<slint::SharedString> = list.iter().map(|s| s.as_str().into()).collect();
    ui.set_recent_searches(ModelRc::new(VecModel::from(m)));
}

/// Son aramalara ekle: yalnız bilinçli aramalar (Enter, öneri, sonuca dokunma); yazarken
/// yapılan ara aramalar ("sez", "sezen a") kaydedilmez.
fn remember_search(ui: &AppWindow, q: &str) {
    let q = q.trim();
    if q.chars().count() < 2 {
        return;
    }
    let mut list = load_recent_searches();
    list.retain(|x| !x.eq_ignore_ascii_case(q));
    list.insert(0, q.to_string());
    list.truncate(RECENT_SEARCHES_MAX);
    save_recent_searches(ui, &list);
}

/// Yazarken öneriler (YouTube Music tamamlaması), aramadan bağımsız.
fn fetch_suggestions(ui: &AppWindow, q: String) {
    let weak = ui.as_weak();
    thread::spawn(move || {
        let list = core_client().search_suggestions(&q).unwrap_or_default();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if ui.get_search_typed() != q.as_str() || ui.get_search_submitted() {
                return;
            }
            let m: Vec<slint::SharedString> = list.iter().filter(|s| !s.eq_ignore_ascii_case(q.trim())).take(6).map(|s| s.as_str().into()).collect();
            ui.set_search_suggestions(ModelRc::new(VecModel::from(m)));
        });
    });
}

/// Yazarken: 380 ms duraklayınca ara.
fn search_edited(ui: &AppWindow, text: String) {
    let q = text.trim().to_string();
    ui.set_search_typed(text.as_str().into());
    if q.chars().count() < 2 {
        ui.set_search_suggestions(ModelRc::default());
    }
    let weak = ui.as_weak();
    with_state(|st| {
        if q.chars().count() < 2 {
            st.search_timer.stop();
            return;
        }
        st.search_timer.start(TimerMode::SingleShot, Duration::from_millis(380), move || {
            let Some(ui) = weak.upgrade() else { return };
            fetch_suggestions(&ui, text.clone());
            if ui.get_last_query() == q.as_str() {
                return;
            }
            if ui.get_view() != "search" {
                ui.invoke_go("search".into());
            }
            search(&ui, q.clone());
        });
    });
}

// ---------- Liste aktarma ----------

fn import_row_ui(r: &import::Row) -> ImportRow {
    let pick = r.pick();
    let key = pick.map(|t| t.key()).unwrap_or_default();
    if let Some(t) = pick {
        remember_thumb(&key, &t.thumb);
    }
    ImportRow {
        key: key.into(),
        want_title: r.wanted.title.as_str().into(),
        want_artist: r.wanted.artist.as_str().into(),
        want_duration: r.wanted.duration,
        title: pick.map(|t| t.title.as_str()).unwrap_or("").into(),
        artist: pick.map(|t| t.artist.as_str()).unwrap_or("").into(),
        duration: pick.map(|t| t.duration).unwrap_or(0.0),
        source: pick.map(|t| t.source.index()).unwrap_or(0),
        status: r.status as i32,
        score: (r.score() * 100.0).round() as i32,
        alts: r.candidates.len() as i32,
        art: Image::default(),
        has_art: false,
    }
}

fn refresh_import(ui: &AppWindow) {
    let (rows, counts, name, note) = with_state(|st| {
        let Some(f) = st.imported.as_ref() else { return (Vec::new(), vec![0; 4], String::new(), String::new()) };
        let mut counts = vec![0; 4];
        for r in &f.rows {
            counts[r.status as usize] += 1;
        }
        let mut note = format!("{} · {}", f.source_label, trn!("{n} şarkı", f.rows.len()));
        if f.truncated {
            note.push_str(&tr!(" · Spotify ilk 100 şarkıyı verdi; tamamı için Spotify veri dışa aktarımıyla dosyadan aktarabilirsin"));
        }
        if f.unavailable > 0 {
            note.push_str(&tr!(" · {} şarkı kaynakta artık yok, atlandı", f.unavailable));
        }
        let rows: Vec<ImportRow> = f.rows.iter().map(import_row_ui).collect();
        let name = f.name.clone();
        (rows, counts, name, note)
    });
    ui.set_import_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_import_counts(ModelRc::new(VecModel::from(counts)));
    ui.set_import_name(name.into());
    ui.set_import_note(note.into());
    schedule_visible_art(ui);
}

fn looks_like_file(s: &str) -> bool {
    let s = s.trim();
    let b = s.as_bytes();
    let win_drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    s.starts_with('/') || s.starts_with("~/") || s.starts_with("~\\") || s.starts_with("\\\\") || s.starts_with("file://") || win_drive
}

/// Sistem dosya seçicisini aç (`rfd`); seçilen yolla aktar.
fn pick_file(ui: &AppWindow) {
    let weak = ui.as_weak();
    thread::spawn(move || {
        let path = rfd::FileDialog::new()
            .set_title(tr!("Liste dosyası seç"))
            .add_filter("Listeler", &["json", "csv"])
            .pick_file()
            .map(|p| p.to_string_lossy().into_owned());
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if let Some(p) = path {
                start_file_import(&ui, p);
            }
        });
    });
}

fn start_file_import(ui: &AppWindow, path: String) {
    ui.set_import_busy(true);
    ui.set_import_done(0);
    ui.set_import_total(0);
    ui.set_file_lists(ModelRc::new(VecModel::from(Vec::<slint::SharedString>::new())));
    let weak = ui.as_weak();
    thread::spawn(move || {
        let res = import::read_file(&path);
        let _ = weak.upgrade_in_event_loop(move |ui| match res {
            Ok(lists) if lists.len() == 1 => {
                let l = lists.into_iter().next().unwrap();
                with_state(|st| st.import_origin = format!("dosya: {path}"));
                match_file_list(&ui, l);
            }
            Ok(lists) => {
                ui.set_import_busy(false);
                let labels: Vec<slint::SharedString> = lists.iter().map(|l| format!("{} · {}", l.name, trn!("{n} şarkı", l.tracks.len())).into()).collect();
                with_state(|st| {
                    st.import_origin = format!("dosya: {path}");
                    st.file_lists = lists;
                });
                ui.set_file_lists(ModelRc::new(VecModel::from(labels)));
            }
            Err(e) => {
                ui.set_import_busy(false);
                toast(&ui, &e);
            }
        });
    });
}

/// Dosyadan gelen listeyi eşleştir ve inceleme ekranına koy.
fn match_file_list(ui: &AppWindow, l: import::FileList) {
    let providers = with_state(|st| provider(st, Source::Ytm).zip(provider(st, Source::SoundCloud)));
    let Some((ytm, sc)) = providers else { return };
    ui.set_import_busy(true);
    ui.set_import_filter(-1);
    ui.set_file_lists(ModelRc::new(VecModel::from(Vec::<slint::SharedString>::new())));
    let weak = ui.as_weak();
    thread::spawn(move || {
        let w = Mutex::new(weak.clone());
        let f = import::match_all(l.name, "Dosya", l.tracks, false, ytm, sc, |done, total| {
            let w = w.lock().unwrap().clone();
            let _ = w.upgrade_in_event_loop(move |ui| {
                ui.set_import_done(done as i32);
                ui.set_import_total(total as i32);
            });
        });
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_import_busy(false);
            with_state(|st| st.imported = Some(f));
            refresh_import(&ui);
        });
    });
}

fn start_import(ui: &AppWindow, url: String) {
    if looks_like_file(&url) {
        start_file_import(ui, url);
        return;
    }
    let providers = with_state(|st| {
        st.import_origin = url.clone();
        let ytm = st.providers.iter().find(|p| p.source() == Source::Ytm).cloned()?;
        let sc = st.providers.iter().find(|p| p.source() == Source::SoundCloud).cloned()?;
        Some((ytm, sc, st.resolver.clone()))
    });
    let Some((ytm, sc, resolver)) = providers else { return };
    ui.set_import_busy(true);
    ui.set_import_done(0);
    ui.set_import_total(0);
    ui.set_import_filter(-1);
    let weak = ui.as_weak();
    thread::spawn(move || {
        let w = Mutex::new(weak.clone());
        let res = import::run(&url, ytm, sc, &resolver, |done, total| {
            let w = w.lock().unwrap().clone();
            let _ = w.upgrade_in_event_loop(move |ui| {
                ui.set_import_done(done as i32);
                ui.set_import_total(total as i32);
            });
        });
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_import_busy(false);
            match res {
                Ok(f) => {
                    dbg(&format!("aktarma: {} şarkı", f.rows.len()));
                    with_state(|st| st.imported = Some(f));
                    refresh_import(&ui);
                }
                Err(e) => toast(&ui, &e),
            }
        });
    });
}

fn import_change(ui: &AppWindow, i: usize) {
    let row = with_state(|st| {
        let r = st.imported.as_mut()?.rows.get_mut(i)?;
        if r.candidates.len() < 2 {
            return None;
        }
        r.chosen = (r.chosen + 1) % r.candidates.len();
        // Kullanıcı seçtiyse onaylanmış sayılır.
        r.status = import::Status::Matched;
        let ui_row = import_row_ui(r);
        let pick = r.pick().cloned();
        if let Some(t) = pick {
            request_art(st, &t);
        }
        Some(ui_row)
    });
    if let Some(row) = row {
        ui.get_import_rows().set_row_data(i, row);
        // sayaçları güncelle
        let counts = with_state(|st| {
            let mut c = vec![0; 4];
            for r in st.imported.as_ref().map(|f| f.rows.as_slice()).unwrap_or(&[]) {
                c[r.status as usize] += 1;
            }
            c
        });
        ui.set_import_counts(ModelRc::new(VecModel::from(counts)));
    }
}

/// Kaydetmeden önce istenmeyen satırı çıkar.
fn import_remove(ui: &AppWindow, i: usize) {
    let left = with_state(|st| {
        let f = st.imported.as_mut()?;
        let row = (i < f.rows.len()).then(|| f.rows.remove(i))?;
        Some((f.rows.len(), row))
    });
    let Some((left, row)) = left else { return };
    if left == 0 {
        // Son satır: aktarımın tamamı gider, geri alma da tamamını geri getirir.
        with_state(|st| {
            if let Some(f) = st.imported.as_mut() {
                f.rows.push(row);
            }
        });
        import_clear(ui);
        return;
    }
    let title = row.wanted.title.clone();
    toast_undo(ui, &tr!("Aktarımdan çıkarıldı: {}", title), Undo::ImportRow { pos: i, row });
    let model = ui.get_import_rows();
    match model.as_any().downcast_ref::<VecModel<ImportRow>>() {
        // Yerinde sil: kaydırma konumu korunur.
        Some(vm) if i < vm.row_count() => {
            vm.remove(i);
            let counts = with_state(|st| {
                let mut c = vec![0; 4];
                for r in st.imported.as_ref().map(|f| f.rows.as_slice()).unwrap_or(&[]) {
                    c[r.status as usize] += 1;
                }
                c
            });
            ui.set_import_counts(ModelRc::new(VecModel::from(counts)));
            let note = with_state(|st| st.imported.as_ref().map(|f| format!("{} · {}", f.source_label, trn!("{n} şarkı", f.rows.len()))).unwrap_or_default());
            ui.set_import_note(note.into());
        }
        _ => refresh_import(ui),
    }
}

/// Yanlış gelen aktarımı tamamen at; ekran boş aktarma formuna döner.
fn import_clear(ui: &AppWindow) {
    let old = with_state(|st| st.imported.take());
    ui.set_import_rows(ModelRc::new(VecModel::from(Vec::<ImportRow>::new())));
    ui.set_import_counts(ModelRc::new(VecModel::from(vec![0; 4])));
    ui.set_import_name("".into());
    ui.set_import_note("".into());
    ui.set_import_filter(-1);
    if let Some(f) = old {
        let msg = tr!("“{}” aktarımı temizlendi", f.name);
        toast_undo(ui, &msg, Undo::Import(f));
    }
}

fn import_save(ui: &AppWindow) {
    let saved = with_state(|st| {
        let f = st.imported.take()?;
        let tracks: Vec<TrackInfo> = f
            .rows
            .iter()
            .filter(|r| r.status != import::Status::Missing)
            .filter_map(|r| r.pick().cloned())
            .collect();
        let n = tracks.len();
        let origin = st.import_origin.clone();
        // Aynı bağlantı daha önce aktarıldıysa yeni liste açma, var olanı güncelle.
        let k = library::origin_key(&origin);
        let existing = st.playlists.iter().position(|p| !k.is_empty() && library::origin_key(&p.origin) == k);
        let (idx, updated, name) = if let Some(i) = existing {
            st.playlists[i].tracks = tracks;
            (i, true, st.playlists[i].name.clone())
        } else {
            st.playlists.push(library::Playlist { name: f.name.clone(), origin: origin.clone(), tracks, image: String::new(), hidden: true });
            (st.playlists.len() - 1, false, f.name.clone())
        };
        if let Err(e) = library::save(&st.playlists) {
            eprintln!("kütüphane kaydedilemedi: {e}");
        }
        let origin = st.playlists[idx].origin.clone();
        Some((name, origin, n, idx, f.cover_url, updated))
    });
    let Some((name, origin, n, idx, cover_url, updated)) = saved else { return };
    ui.set_import_rows(ModelRc::new(VecModel::from(Vec::<ImportRow>::new())));
    refresh_playlists(ui);
    if updated {
        toast_library(ui, &tr!("“{}” zaten vardı, güncellendi: {} şarkı", name, n));
    } else {
        toast_library(ui, &tr!("“{}” Kitaplık'a kaydedildi: {} şarkı", name, n));
    }
    open_playlist(ui, idx);
    ui.set_view("playlist".into());
    if let Some(url) = cover_url {
        let weak = ui.as_weak();
        thread::spawn(move || {
            let Ok(img_name) = art::import_playlist_cover_url(&url) else { return };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let attached = with_state(|st| {
                    let target = st
                        .playlists
                        .get(idx)
                        .filter(|p| p.name == name && p.origin == origin && p.image.is_empty())
                        .map(|_| idx)
                        .or_else(|| {
                            st.playlists
                                .iter()
                                .rposition(|p| p.name == name && p.origin == origin && p.image.is_empty())
                        })?;
                    st.playlists[target].image = img_name.clone();
                    let _ = library::save(&st.playlists);
                    Some(())
                });
                if attached.is_some() {
                    refresh_playlists_ui_only(&ui);
                } else {
                    art::remove_playlist_cover(&img_name);
                }
            });
        });
    }
}

// ---------- Kaydedilen listeler ----------

fn format_total_duration(tracks: &[TrackInfo]) -> String {
    let total = tracks.iter().map(|t| t.duration.max(0.0) as u64).sum::<u64>();
    if total == 0 {
        return String::new();
    }
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        tr!("{} sa {} dk", h, m)
    } else if m > 0 {
        tr!("{} dk {} sn", m, s)
    } else {
        tr!("{} sn", s)
    }
}

fn build_playlist_infos(st: &mut State) -> Vec<PlaylistInfo> {
    let mut out = Vec::with_capacity(st.playlists.len());
    // Mozaik için yalnız özel kapağı yüklenemeyen listelerde ilk 4 farklı kapağı iste; hazır mozaik varsa isteme.
    let mut sample_tracks: Vec<TrackInfo> = Vec::new();
    for p in &st.playlists {
        if playlist_cover(&p.image).is_some() {
            continue;
        }
        let mut seen_thumbs: HashSet<&str> = HashSet::new();
        let tiles: Vec<&TrackInfo> = p.tracks.iter().filter(|t| !t.thumb.is_empty() && seen_thumbs.insert(t.thumb.as_str())).take(4).collect();
        let ready = MOSAICS.with(|m| m.borrow().get(&p.name).is_some_and(|(keys, _)| keys.iter().eq(tiles.iter().map(|t| t.key()).collect::<Vec<_>>().iter())));
        if !ready {
            sample_tracks.extend(tiles.into_iter().cloned());
        }
    }
    for t in &sample_tracks {
        request_art(st, t);
    }
    for (idx, p) in st.playlists.iter().enumerate() {
        let (idx, hidden) = (idx as i32, p.hidden);
        let source: slint::SharedString = playlist_source(&p.origin).into();
        // Özel kapak varsa mozaik yerine o.
        if let Some((img, accent)) = playlist_cover(&p.image) {
            out.push(PlaylistInfo {
                name: p.name.as_str().into(),
                count: p.tracks.len() as i32,
                duration_text: format_total_duration(&p.tracks).into(),
                soft: soft_art(&format!("pl:{}", p.image), &img).unwrap_or_default(),
                has_soft: true,
                art: img,
                has_art: true,
                mosaic: false,
                custom: true,
                accent,
                idx,
                hidden,
                source,
                ..Default::default()
            });
            continue;
        }
        // Mozaik: listenin ilk 4 farklı kapaklı şarkısı (sırayla, yüklenmiş olsun olmasın). Dördü de
        // yüklenince kurulur ve liste adına saklanır; kapak önbelleğinden düşse ya da eşitleme
        // listeyi tazelese de aynı mozaik kalır (önceden her tazelemede o an yüklü olanlardan
        // kurulduğu için birkaç kez değişip yanıp sönüyordu).
        let mut want: Vec<String> = Vec::with_capacity(4);
        let mut seen_thumbs: HashSet<&str> = HashSet::new();
        for t in &p.tracks {
            if t.thumb.is_empty() || !seen_thumbs.insert(t.thumb.as_str()) {
                continue;
            }
            want.push(t.key());
            if want.len() == 4 {
                break;
            }
        }
        let loaded: Vec<(Image, Color)> =
            want.iter().filter_map(|k| ARTS.with(|a| a.borrow().get(k).cloned())).collect();
        let (used, tiles): (Option<String>, Vec<(Image, Color)>) = MOSAICS.with(|m| {
            let mut m = m.borrow_mut();
            match m.get(&p.name) {
                Some((keys, tiles)) if *keys == want => (keys.first().cloned(), tiles.clone()),
                _ if !want.is_empty() && loaded.len() == want.len() => {
                    m.insert(p.name.clone(), (want.clone(), loaded.clone()));
                    (want.first().cloned(), loaded)
                }
                // Yeni kapaklar henüz yüklenmedi: hazır olana kadar eski mozaik kalsın.
                Some((keys, tiles)) => (keys.first().cloned(), tiles.clone()),
                // İlk açılış: 4 kapaklık listede mozaik dördü birden yüklenince gelir (önce tek kapak,
                // sonra mozaik diye iki kez değişmesin); daha az kapaklı listede yüklenen gösterilir.
                None if want.len() == 4 => (None, Vec::new()),
                None => (None, loaded),
            }
        });
        let accent = tiles.first().map(|(_, c)| *c).unwrap_or(NEUTRAL);
        // Bulanık zemin ilk döşemeden; anahtarı o döşemenin şarkısı (eksik mozaikte önbelleğe alınmaz).
        let soft = match (&used, tiles.first()) {
            (Some(k), Some((i, _))) => soft_art(k, i),
            (None, Some((i, _))) => soft_art(&format!("mz-tmp:{}:{}", p.name, tiles.len()), i),
            _ => None,
        };
        let has_soft = soft.is_some();
        let mosaic = tiles.len() == 4;
        let (art, has_art) = tiles.first().map(|(i, _)| (i.clone(), true)).unwrap_or_default();
        let (art2, has_art2) = tiles.get(1).map(|(i, _)| (i.clone(), true)).unwrap_or_default();
        let (art3, has_art3) = tiles.get(2).map(|(i, _)| (i.clone(), true)).unwrap_or_default();
        let (art4, has_art4) = tiles.get(3).map(|(i, _)| (i.clone(), true)).unwrap_or_default();
        out.push(PlaylistInfo {
            name: p.name.as_str().into(),
            count: p.tracks.len() as i32,
            duration_text: format_total_duration(&p.tracks).into(),
            art,
            has_art,
            art2,
            has_art2,
            art3,
            has_art3,
            art4,
            has_art4,
            mosaic,
            custom: false,
            accent,
            idx,
            hidden,
            soft: soft.unwrap_or_default(),
            has_soft,
            source,
        });
    }
    out
}

/// Kitaplık kartında listenin kaynağı.
fn playlist_source(origin: &str) -> String {
    let k = library::origin_key(origin);
    if k.starts_with("yt:") {
        "YouTube Music".into()
    } else if k.contains("spotify.com") {
        "Spotify".into()
    } else if k.contains("soundcloud.com") {
        "SoundCloud".into()
    } else if origin.starts_with("dosya:") {
        tr!("Dosyadan")
    } else {
        "Vynz".into()
    }
}

thread_local! {
    /// Liste adı → (mozaikteki 4 şarkının anahtarı, kapakları). Bkz. build_playlist_infos.
    static MOSAICS: RefCell<HashMap<String, (Vec<String>, Vec<(Image, Color)>)>> = RefCell::new(HashMap::new());
    /// Kapak anahtarı → 12×12 yumuşatılmış kapak (Kitaplık kartlarının bulanık zemini; ~600 B/adet).
    static SOFTS: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
}

/// Kapağı 12×12'ye küçültüp hafifçe bulanıklaştırır ve koyulaştırır; arayüz bunu büyütüp
/// yumuşak ölçekleyince gerçek bir bulanıklık gibi görünür. Sonuç anahtarla önbelleğe alınır.
fn soft_art(key: &str, img: &Image) -> Option<Image> {
    if let Some(i) = SOFTS.with(|m| m.borrow().get(key).cloned()) {
        return Some(i);
    }
    let buf = img.to_rgba8()?;
    let (w, h) = (buf.width(), buf.height());
    let src = image::RgbaImage::from_raw(w, h, buf.as_bytes().to_vec())?;
    let small = image::imageops::resize(&src, 12, 12, image::imageops::FilterType::Triangle);
    let mut small = image::imageops::blur(&small, 1.2);
    for p in small.pixels_mut() {
        for c in 0..3 {
            p[c] = (p[c] as f32 * 0.62) as u8;
        }
        p[3] = 255;
    }
    let out = Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(small.as_raw(), 12, 12));
    SOFTS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 512 {
            m.clear();
        }
        m.insert(key.to_string(), out.clone());
    });
    Some(out)
}

/// Özel liste kapağı: bellekte yoksa diskten çöz (320 px PNG, ~5 ms).
fn playlist_cover(name: &str) -> Option<(Image, Color)> {
    if name.is_empty() {
        return None;
    }
    if let Some(c) = PL_COVERS.with(|m| m.borrow().get(name).cloned()) {
        return Some(c);
    }
    let a = art::load_playlist_cover(name).ok()?;
    let img = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height));
    let c = (img, Color::from_rgb_u8(a.accent.0, a.accent.1, a.accent.2));
    PL_COVERS.with(|m| m.borrow_mut().insert(name.to_string(), c.clone()));
    Some(c)
}

/// Liste için resim seç (sistem dosya seçicisi), kırp-küçült, kaydet.
fn pick_playlist_image(ui: &AppWindow, i: usize) {
    let weak = ui.as_weak();
    thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(tr!("Liste kapağı seç"))
            .add_filter("Resimler", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        else {
            return;
        };
        let res = art::import_playlist_cover(&path);
        let _ = weak.upgrade_in_event_loop(move |ui| match res {
            Ok(name) => {
                let old = with_state(|st| {
                    let p = st.playlists.get_mut(i)?;
                    let old = std::mem::replace(&mut p.image, name);
                    let _ = library::save(&st.playlists);
                    Some(old)
                });
                if let Some(old) = old {
                    PL_COVERS.with(|m| m.borrow_mut().remove(&old));
                    art::remove_playlist_cover(&old);
                    refresh_playlists_ui_only(&ui);
                    toast(&ui, &tr!("Liste kapağı güncellendi"));
                }
            }
            Err(e) => toast(&ui, &e),
        });
    });
}

/// Özel kapağı kaldır, mozaiğe dön.
fn clear_playlist_image(ui: &AppWindow, i: usize) {
    let old = with_state(|st| {
        let p = st.playlists.get_mut(i)?;
        let old = std::mem::take(&mut p.image);
        let _ = library::save(&st.playlists);
        Some(old)
    });
    if let Some(old) = old.filter(|o| !o.is_empty()) {
        PL_COVERS.with(|m| m.borrow_mut().remove(&old));
        art::remove_playlist_cover(&old);
        refresh_playlists_ui_only(ui);
        toast(ui, &tr!("Özel kapak kaldırıldı"));
    }
}

fn refresh_playlists_ui_only(ui: &AppWindow) {
    let infos = with_state(build_playlist_infos);
    let side: Vec<PlaylistInfo> = infos.iter().filter(|p| !p.hidden).cloned().collect();
    ui.set_hidden_playlists((infos.len() - side.len()) as i32);
    ui.set_side_playlists(ModelRc::new(VecModel::from(side)));
    ui.set_playlists(ModelRc::new(VecModel::from(infos)));
    refresh_lib_view(ui);
}

fn refresh_playlists(ui: &AppWindow) {
    let data = with_state(|st| (!st.home.personal.is_empty() || !st.home.external.is_empty()).then(|| st.home.clone()));
    if let Some(d) = data {
        show_home(ui, d);
    }
    refresh_playlists_ui_only(ui);
}

/// Liste adı için hata metni; sorun yoksa boş. `except`: yeniden adlandırılan listenin kendisi.
fn playlist_name_error(name: &str, except: Option<usize>) -> String {
    let n = name.trim();
    if n.is_empty() {
        return tr!("Liste adı boş olamaz");
    }
    let low = n.to_lowercase();
    let reserved = [tr!("Beğendiklerim"), tr!("İndirilenler"), "Beğendiklerim".to_string(), "Liked Songs".to_string(), "İndirilenler".to_string(), "Downloads".to_string()];
    if reserved.iter().any(|r| r.to_lowercase() == low) {
        return tr!("Bu ad Vynz'e ayrılmış, başka bir ad seç");
    }
    // Arayüz bağlamasından da çağrılır: durum o an ödünçteyse çökmemek için try_borrow.
    let taken = STATE.with(|s| {
        s.try_borrow().ok().and_then(|g| {
            g.as_ref().map(|st| st.playlists.iter().enumerate().any(|(i, p)| Some(i) != except && p.name.trim().to_lowercase() == low))
        })
    }).unwrap_or(false);
    if taken {
        return tr!("Bu adda bir liste zaten var");
    }
    String::new()
}

fn create_new_playlist(ui: &AppWindow, name: String) {
    let name = name.trim().to_string();
    if !playlist_name_error(&name, None).is_empty() {
        return;
    }
    with_state(|st| {
        st.playlists.insert(0, library::Playlist { name: name.clone(), origin: String::new(), tracks: Vec::new(), image: String::new(), hidden: false });
        let _ = library::save(&st.playlists);
    });
    refresh_playlists(ui);
    open_playlist(ui, 0);
    ui.invoke_go("playlist".into());
    toast(ui, &tr!("'{}' oluşturuldu", name));
}

// ---------- Zevkler (ilk açılış & Ayarlar) ----------

fn refresh_taste_summary(ui: &AppWindow) {
    let summary = with_state(|st| {
        let names: Vec<String> = recommend::GENRES
            .iter()
            .filter(|(id, _, _)| st.settings.taste_genres.iter().any(|g| g == id))
            .map(|(_, label, _)| tr_genre(label))
            .collect();
        let mut parts = Vec::new();
        if !names.is_empty() {
            parts.push(names.join(", "));
        }
        if !st.settings.taste_tracks.is_empty() {
            parts.push(tr!("{} örnek şarkı", st.settings.taste_tracks.len()));
        }
        if st.settings.yt_seed_count > 0 {
            parts.push(tr!("YouTube Music'ten {} şarkı harmanlandı", st.settings.yt_seed_count));
        }
        if !st.settings.blocked_genres.is_empty() {
            parts.push(tr!("{} engelli tür", st.settings.blocked_genres.len()));
        }
        if parts.is_empty() { tr!("Henüz seçilmedi") } else { parts.join(" · ") }
    });
    ui.set_taste_summary(summary.into());
}

thread_local! {
    /// Tür kartlarındaki kapaklar (tür kimliği → kapak). Gelene kadar kartta renkli kare durur.
    static TASTE_ART: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
    // Karşılamanın arka planı ve "Hazırsın" yelpazesi için türden iki kapak daha.
    static TASTE_EXTRA: RefCell<HashMap<String, Vec<Image>>> = RefCell::new(HashMap::new());
}
static TASTE_ART_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tür kartlarına kapak: türleri arka planda sırayla arar, ilk kapaklı sonucu karta koyar.
/// Bulunan örnekler zevk önbelleğine girer; türe dokununca örnekler beklemeden açılır.
/// Bağlantı yoksa ya da arama boş dönerse kart renkli karesiyle kalır.
fn prefetch_genre_art(ui: &AppWindow) {
    use std::sync::atomic::Ordering;
    let Some(ytm) = with_state(|st| provider(st, Source::Ytm)) else { return };
    let todo: Vec<(String, Option<Vec<TrackInfo>>)> = with_state(|st| {
        recommend::GENRES
            .iter()
            .filter(|(id, _, _)| !TASTE_ART.with(|m| m.borrow().contains_key(*id)))
            .map(|(id, _, _)| (id.to_string(), st.taste_cache.get(*id).cloned()))
            .collect()
    });
    if todo.is_empty() || TASTE_ART_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let weak = ui.as_weak();
    thread::spawn(move || {
        let mut lists: Vec<(String, Vec<TrackInfo>)> = Vec::new();
        for (gid, cached) in todo {
            let fetched = cached.is_none();
            let list = match cached {
                Some(l) => l,
                None => recommend::genre_query(&gid).and_then(|q| ytm.search(q, 8).ok()).unwrap_or_default(),
            };
            let art = list
                .iter()
                .find(|t| !t.thumb.is_empty())
                .and_then(|t| art::load(&format!("G|{}", t.key()), &t.thumb, art::SMALL).ok());
            lists.push((gid.clone(), list.clone()));
            let alive = weak
                .upgrade_in_event_loop(move |ui| {
                    if fetched && !list.is_empty() {
                        with_state(|st| {
                            st.taste_cache.entry(gid.clone()).or_insert(list);
                        });
                    }
                    if let Some(a) = art {
                        let img = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height));
                        TASTE_ART.with(|m| m.borrow_mut().insert(gid, img));
                        sync_taste_genres_ui(&ui);
                    }
                })
                .is_ok();
            if !alive {
                TASTE_ART_RUNNING.store(false, Ordering::SeqCst);
                return;
            }
        }
        // İkinci tur: her türden iki kapak daha (ilk kapakların hepsi geldikten sonra).
        for (gid, list) in lists {
            let mut seen = std::collections::HashSet::new();
            let extra: Vec<_> = list
                .iter()
                .filter(|t| !t.thumb.is_empty())
                .skip(1)
                .filter(|t| seen.insert(t.thumb.clone()))
                .take(2)
                .filter_map(|t| art::load(&format!("G|{}", t.key()), &t.thumb, art::SMALL).ok())
                .collect();
            if extra.is_empty() {
                continue;
            }
            let alive = weak
                .upgrade_in_event_loop(move |ui| {
                    let imgs: Vec<Image> = extra
                        .iter()
                        .map(|a| Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&a.rgba, a.width, a.height)))
                        .collect();
                    TASTE_EXTRA.with(|m| m.borrow_mut().insert(gid, imgs));
                    sync_taste_genres_ui(&ui);
                })
                .is_ok();
            if !alive {
                break;
            }
        }
        TASTE_ART_RUNNING.store(false, Ordering::SeqCst);
    });
}

fn sync_taste_genres_ui(ui: &AppWindow) {
    let rows: Vec<TasteGenre> = with_state(|st| {
        recommend::GENRES
            .iter()
            .map(|(id, label, _)| {
                let art = TASTE_ART.with(|m| m.borrow().get(*id).cloned());
                TasteGenre {
                    id: (*id).into(),
                    label: tr_genre(label).into(),
                    selected: st.taste_draft_genres.iter().any(|g| g == id),
                    blocked: st.taste_draft_blocked.iter().any(|g| g == id),
                    has_art: art.is_some(),
                    art: art.unwrap_or_default(),
                }
            })
            .collect()
    });
    ui.set_taste_count(rows.iter().filter(|g| g.selected).count() as i32);
    // "Hazırsın" yelpazesi: seçilen türlerden sırayla en çok 6 kapak (seçim yoksa bütün türlerden).
    let ids: Vec<String> = {
        let sel: Vec<String> = rows.iter().filter(|g| g.selected).map(|g| g.id.to_string()).collect();
        if sel.is_empty() { rows.iter().map(|g| g.id.to_string()).collect() } else { sel }
    };
    let mut covers: Vec<Image> = Vec::new();
    'fill: for round in 0..3 {
        for id in &ids {
            let img = if round == 0 {
                TASTE_ART.with(|m| m.borrow().get(id).cloned())
            } else {
                TASTE_EXTRA.with(|m| m.borrow().get(id).and_then(|v| v.get(round - 1).cloned()))
            };
            if let Some(i) = img {
                covers.push(i);
                if covers.len() == 6 {
                    break 'fill;
                }
            }
        }
    }
    ui.set_welcome_covers(ModelRc::new(VecModel::from(covers)));
    ui.set_taste_genres(ModelRc::new(VecModel::from(rows)));
}

fn sync_taste_samples_ui(ui: &AppWindow) {
    let (samples, picked) = with_state(|st| {
        let samples = st.taste_samples.clone();
        let picked: Vec<bool> = samples
            .iter()
            .map(|t| st.taste_draft_tracks.iter().any(|x| x.key() == t.key()))
            .collect();
        (samples, picked)
    });
    ui.set_taste_samples(model_of(&samples));
    ui.set_taste_picked(ModelRc::new(VecModel::from(picked)));
    schedule_visible_art(ui);
}

fn load_genre_samples(ui: &AppWindow, gid: String, show_in_ui: bool) {
    let label = recommend::GENRES.iter().find(|(id, _, _)| *id == gid).map(|(_, l, _)| tr_genre(l)).unwrap_or_default();
    let label = label.as_str();
    let cached = with_state(|st| st.taste_cache.get(&gid).cloned());
    if let Some(list) = cached {
        if show_in_ui {
            with_state(|st| st.taste_samples = list);
            ui.set_taste_active_genre(label.into());
            ui.set_taste_samples_loading(false);
            sync_taste_samples_ui(ui);
        }
        return;
    }
    let Some(q) = recommend::genre_query(&gid) else { return };
    let ytm = with_state(|st| provider(st, Source::Ytm));
    let Some(ytm) = ytm else { return };
    if show_in_ui {
        ui.set_taste_active_genre(label.into());
        ui.set_taste_samples_loading(true);
    }
    let weak = ui.as_weak();
    let label_s = label.to_string();
    thread::spawn(move || {
        let list = ytm.search(q, 8).unwrap_or_default();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            with_state(|st| {
                st.taste_cache.insert(gid.clone(), list.clone());
                if show_in_ui && ui.get_taste_active_genre() == label_s.as_str() {
                    st.taste_samples = list;
                }
            });
            if show_in_ui && ui.get_taste_active_genre() == label_s.as_str() {
                ui.set_taste_samples_loading(false);
                sync_taste_samples_ui(&ui);
            }
        });
    });
}

/// İlk açılış: tam ekran karşılama (açılış → zevk → görünüm → hesap → hazırsın).
fn open_welcome(ui: &AppWindow) {
    prepare_tastes(ui);
    ui.set_welcome_step(0);
    ui.set_welcome_open(true);
}

fn open_tastes(ui: &AppWindow) {
    if let Some(gid) = prepare_tastes(ui) {
        load_genre_samples(ui, gid, true);
    }
    ui.set_tastes_step(0);
    ui.set_tastes_open(true);
}

/// Zevk taslağını ayarlardan kur; ilk seçili tür döner (örnek şarkılar için).
fn prepare_tastes(ui: &AppWindow) -> Option<String> {
    let first_selected = with_state(|st| {
        st.taste_draft_genres = st.settings.taste_genres.clone();
        st.taste_draft_blocked = st.settings.blocked_genres.clone();
        st.taste_draft_tracks = st.settings.taste_tracks.clone();
        st.taste_samples.clear();
        st.taste_draft_genres.first().cloned()
    });
    sync_taste_genres_ui(ui);
    prefetch_genre_art(ui);
    ui.set_taste_active_genre("".into());
    ui.set_taste_samples(ModelRc::new(VecModel::from(Vec::<Track>::new())));
    ui.set_taste_picked(ModelRc::new(VecModel::from(Vec::<bool>::new())));
    ui.set_taste_samples_loading(false);
    first_selected
}

fn taste_toggle_genre(ui: &AppWindow, gid: String) {
    let selected_now = with_state(|st| {
        if let Some(pos) = st.taste_draft_genres.iter().position(|g| g == &gid) {
            st.taste_draft_genres.remove(pos);
            false
        } else {
            st.taste_draft_blocked.retain(|g| g != &gid);
            st.taste_draft_genres.push(gid.clone());
            true
        }
    });
    sync_taste_genres_ui(ui);
    if selected_now {
        load_genre_samples(ui, gid, true);
    }
}

fn taste_block_genre(ui: &AppWindow, gid: String) {
    let blocked_now = with_state(|st| {
        if let Some(pos) = st.taste_draft_blocked.iter().position(|g| g == &gid) {
            st.taste_draft_blocked.remove(pos);
            false
        } else {
            st.taste_draft_genres.retain(|g| g != &gid);
            st.taste_draft_blocked.push(gid.clone());
            true
        }
    });
    sync_taste_genres_ui(ui);
    if blocked_now {
        // Engellenen türün örnek sanatçılarını arka planda önbellekle (ana sayfa filtresi için)
        load_genre_samples(ui, gid, false);
    }
}

fn taste_toggle_sample(ui: &AppWindow, idx: usize) {
    with_state(|st| {
        let Some(t) = st.taste_samples.get(idx).cloned() else { return };
        if let Some(pos) = st.taste_draft_tracks.iter().position(|x| x.key() == t.key()) {
            st.taste_draft_tracks.remove(pos);
        } else {
            st.taste_draft_tracks.push(t);
        }
    });
    sync_taste_samples_ui(ui);
}

fn taste_preview_sample(ui: &AppWindow, idx: usize) {
    if let Some(t) = with_state(|st| st.taste_samples.get(idx).cloned()) {
        play_list(ui, vec![t], 0, "preview");
    }
}

fn taste_save(ui: &AppWindow) {
    with_state(|st| {
        st.settings.taste_genres = st.taste_draft_genres.clone();
        st.settings.blocked_genres = st.taste_draft_blocked.clone();
        st.settings.taste_tracks = st.taste_draft_tracks.clone();
        st.settings.tastes_done = true;
        let _ = st.settings.save();
    });
    ui.set_tastes_step(1);
    refresh_taste_summary(ui);
    // Karşılama sırasında arkada bildirim çıkmasın
    if !ui.get_welcome_open() {
        toast(ui, &tr!("Zevkler kaydedildi; ana sayfa yenileniyor…"));
    }
    load_home(ui);
}

/// Algoritmayı sıfırla. Beğeniler kütüphane sayıldığı için her iki durumda da korunur.
fn reset_recs(ui: &AppWindow, with_history: bool) {
    let undo = with_state(|st| Undo::Reset {
        boosts: st.history.boosted_tracks.clone(),
        disliked_tracks: st.history.disliked_tracks.clone(),
        disliked_artists: st.history.disliked_artists.clone(),
        listens: with_history.then(|| st.history.listens.clone()),
        taste_genres: st.settings.taste_genres.clone(),
        blocked_genres: st.settings.blocked_genres.clone(),
        taste_tracks: st.settings.taste_tracks.clone(),
        tastes_done: st.settings.tastes_done,
    });
    with_state(|st| {
        st.history.reset_profile();
        if with_history {
            st.history.clear_listens();
        }
        st.settings.taste_genres.clear();
        st.settings.blocked_genres.clear();
        st.settings.taste_tracks.clear();
        st.settings.tastes_done = false;
        let _ = st.settings.save();
    });
    let _ = std::fs::remove_file(home_cache());
    refresh_hidden(ui);
    refresh_taste_summary(ui);
    if with_history {
        refresh_profile(ui);
    }
    toast_undo(ui, &if with_history { tr!("Geçmiş ve öneri profili sıfırlandı") } else { tr!("Öneri profili sıfırlandı") }, undo);
    load_home(ui);
    // Boş kalmasın: yeni zevkleri seçmeye yönlendir (vitrin yedek olarak arkada dolar).
    open_tastes(ui);
}

fn taste_skip(ui: &AppWindow) {
    with_state(|st| {
        if !st.settings.tastes_done {
            st.settings.tastes_done = true;
            let _ = st.settings.save();
        }
    });
    ui.set_tastes_step(1);
}

/// Süzülmüş satırların şarkıları.
fn pick_rows(tracks: &[TrackInfo], rows: &[usize]) -> Vec<TrackInfo> {
    rows.iter().filter_map(|&i| tracks.get(i).cloned()).collect()
}

thread_local! {
    static FILTER_TIMER: Timer = Timer::default();
}

/// Yazarken her harfte bütün satırlar baştan kurulmasın: yazma durunca uygulanır, silinince hemen.
fn filter_soon(ui: &AppWindow, q: String, apply: fn(&AppWindow, String)) {
    FILTER_TIMER.with(|t| t.stop());
    if q.trim().is_empty() {
        apply(ui, q);
        return;
    }
    let weak = ui.as_weak();
    FILTER_TIMER.with(|t| {
        t.start(TimerMode::SingleShot, Duration::from_millis(120), move || {
            if let Some(ui) = weak.upgrade() {
                apply(&ui, q.clone());
            }
        });
    });
}

/// Beğendiklerim ya da İndirilenler'de liste içi arama.
fn filter_list(ui: &AppWindow, q: String) {
    with_state(|st| st.list_filter = q);
    sync_liked_view(ui);
    sync_downloads_view(ui);
    schedule_visible_art(ui);
}

fn sync_playlist_view(ui: &AppWindow) {
    let tracks = with_state(|st| {
        let Some(pi) = st.current_pl else { return Vec::new() };
        let Some(pl) = st.playlists.get(pi) else { return Vec::new() };
        let vis = ListQuery::new(&st.pl_filter).rows(&pl.tracks);
        let out = pick_rows(&pl.tracks, &vis);
        st.pl_visible = vis;
        out
    });
    ui.set_playlist_tracks(list_model(&tracks));
    schedule_visible_art(ui);
}

fn open_playlist(ui: &AppWindow, i: usize) {
    // Bekleyen arama yeni açılan listeye uygulanmasın.
    FILTER_TIMER.with(|t| t.stop());
    let ok = with_state(|st| {
        let p = st.playlists.get(i)?.tracks.clone();
        st.current_pl = Some(i);
        st.pl_filter.clear();
        for t in p.iter().take(2) {
            speculate(st, t);
        }
        Some(())
    });
    if ok.is_none() {
        return;
    }
    ui.set_current_playlist(i as i32);
    ui.set_pl_filter("".into());
    ui.set_pl_rename_open(false);
    sync_playlist_view(ui);
}

fn rename_playlist(ui: &AppWindow, i: usize, name: String) {
    let name = name.trim().to_string();
    if !playlist_name_error(&name, Some(i)).is_empty() {
        return;
    }
    let ok = with_state(|st| {
        let pl = st.playlists.get_mut(i)?;
        pl.name = name.clone();
        let _ = library::save(&st.playlists);
        Some(())
    });
    if ok.is_some() {
        refresh_playlists(ui);
        toast(ui, &tr!("Liste adı güncellendi: {}", name));
    }
}

fn move_playlist_track(ui: &AppWindow, vis_i: usize, delta: i32) {
    let ok = with_state(|st| {
        if !st.pl_filter.trim().is_empty() {
            return false;
        }
        let Some(pi) = st.current_pl else { return false };
        let Some(pl) = st.playlists.get_mut(pi) else { return false };
        let j = vis_i as i64 + delta as i64;
        if j < 0 || j as usize >= pl.tracks.len() || vis_i >= pl.tracks.len() {
            return false;
        }
        pl.tracks.swap(vis_i, j as usize);
        let _ = library::save(&st.playlists);
        true
    });
    if ok {
        sync_playlist_view(ui);
        refresh_playlists_ui_only(ui);
    }
}

fn remove_from_playlist(ui: &AppWindow, vis_i: usize) {
    let ok = with_state(|st| {
        let pi = st.current_pl?;
        let real_i = st.pl_visible.get(vis_i).copied().unwrap_or(vis_i);
        let pl = st.playlists.get_mut(pi)?;
        if real_i >= pl.tracks.len() {
            return None;
        }
        let t = pl.tracks.remove(real_i);
        let _ = library::save(&st.playlists);
        Some(Undo::PlaylistTrack { pl: pi, pos: real_i, t })
    });
    if let Some(u) = ok {
        sync_playlist_view(ui);
        refresh_playlists_ui_only(ui);
        toast_undo(ui, &tr!("Listeden çıkarıldı"), u);
    }
}

fn filter_playlist(ui: &AppWindow, q: String) {
    with_state(|st| st.pl_filter = q);
    sync_playlist_view(ui);
}

fn shuffle_playlist(ui: &AppWindow) {
    let list = with_state(|st| st.current_pl.and_then(|i| st.playlists.get(i)).map(|p| p.tracks.clone())).unwrap_or_default();
    if !list.is_empty() {
        play_list(ui, shuffled(list), 0, "playlist");
    }
}

/// Kitaplıkta listenin yerini değiştir (kenar çubuğu sırası da bu).
fn move_playlist(ui: &AppWindow, from: usize, to: usize) {
    let moved = with_state(|st| {
        if from >= st.playlists.len() || to >= st.playlists.len() || from == to {
            return false;
        }
        let p = st.playlists.remove(from);
        st.playlists.insert(to, p);
        // Açık listenin indeksi de taşınır.
        st.current_pl = st.current_pl.map(|c| {
            if c == from {
                to
            } else if from < c && c <= to {
                c - 1
            } else if to <= c && c < from {
                c + 1
            } else {
                c
            }
        });
        let _ = library::save(&st.playlists);
        true
    });
    if moved {
        ui.set_current_playlist(with_state(|st| st.current_pl).map(|c| c as i32).unwrap_or(-1));
        refresh_playlists(ui);
    }
}

fn delete_playlist(ui: &AppWindow, i: usize) {
    let removed = with_state(|st| {
        if i >= st.playlists.len() {
            return None;
        }
        let pl = st.playlists.remove(i);
        // Açık olan başka bir listeyse indeksini kaydır, silinen açıksa kapat.
        st.current_pl = match st.current_pl {
            Some(c) if c == i => None,
            Some(c) if c > i => Some(c - 1),
            c => c,
        };
        if let Err(e) = library::save(&st.playlists) {
            eprintln!("kütüphane kaydedilemedi: {e}");
        }
        Some(pl)
    });
    ui.set_current_playlist(with_state(|st| st.current_pl).map(|c| c as i32).unwrap_or(-1));
    refresh_playlists(ui);
    if let Some(pl) = removed {
        let msg = format!("“{}” silindi", pl.name);
        toast_undo(ui, &msg, Undo::Playlist { idx: i, pl });
    }
}

// ---------- Profil ve canlı spektrum ----------

fn refresh_profile(ui: &AppWindow) {
    let (s, tracks) = with_state(|st| {
        let s = stats::compute(&st.history);
        let tracks: Vec<TrackInfo> = s.top_tracks.iter().map(|t| t.0.clone()).collect();
        st.prof_tracks = tracks.clone();
        (s, tracks)
    });
    ui.set_prof_total(stats::human(s.total_secs).into());
    ui.set_prof_week(stats::human(s.week_secs).into());
    ui.set_prof_tracks_count(s.tracks as i32);
    ui.set_prof_artists_count(s.artists as i32);
    ui.set_prof_likes(s.likes as i32);
    let max_a = s.top_artists.first().map(|a| a.1).unwrap_or(1.0).max(1.0);
    let artists: Vec<ArtistStat> = s
        .top_artists
        .iter()
        .map(|(n, secs)| ArtistStat { name: n.as_str().into(), label: stats::human(*secs).into(), frac: secs / max_a })
        .collect();
    ui.set_prof_top_artists(ModelRc::new(VecModel::from(artists)));
    ui.set_prof_top_tracks(model_of(&tracks));
    schedule_visible_art(ui);
    let max_h = s.hours.iter().cloned().fold(0.0f32, f32::max).max(1.0);
    ui.set_prof_hours(ModelRc::new(VecModel::from(s.hours.iter().map(|h| h / max_h).collect::<Vec<f32>>())));
    let peak = s.hours.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(h, _)| h).unwrap_or(0);
    ui.set_prof_peak(if s.total_secs > 0.0 {
        tr!("En çok {} civarında dinliyorsun.", format!("{:02}:00", peak)).into()
    } else {
        tr!("Dinledikçe burası dolacak.").into()
    });
}

/// Spektrumu yalnız gerekince çalıştır: profil ekranı açıkken ya da "müziğe tepki" açık ve zemin
/// görünürken (ana sayfa / söz ekranı). Tepki; Sade stilde, hareket kapalıyken ve pilde çalışmaz.
fn update_viz(ui: &AppWindow) {
    let zemin = ui.get_bg_reactive()
        && ui.get_bg_style() != 2
        && ui.get_bg_moves()
        && !ui.get_window_hidden()
        && !with_state(|st| st.on_battery.load(Ordering::Relaxed))
        && if ui.get_lyrics_open() { ui.get_lyr_moves() } else { ui.get_view() == "home" };
    let want = ui.get_playing() && (ui.get_view() == "profile" || zemin);
    let running = with_state(|st| st.viz.is_some());
    if want == running {
        return;
    }
    if !want {
        with_state(|st| st.viz = None); // Drop cava'yı kapatır
        ui.set_viz_on(false);
        ui.set_beat(0.0);
        ui.set_mid(0.0);
        ui.set_spectrum(ModelRc::new(VecModel::from(vec![0.0f32; viz::BARS])));
        return;
    }
    ui.set_spectrum(ModelRc::new(VecModel::from(vec![0.0f32; viz::BARS])));
    let weak = ui.as_weak();
    let pulse = Mutex::new(viz::Pulse::default());
    match viz::Viz::start(move |frame| {
        let (beat, mid) = {
            let mut p = pulse.lock().unwrap();
            p.feed(&frame);
            (p.beat, p.mid)
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if (beat - ui.get_beat()).abs() > 0.01 {
                ui.set_beat(beat);
            } else if beat == 0.0 && ui.get_beat() != 0.0 {
                ui.set_beat(0.0);
            }
            ui.set_mid(mid);
            // Fişten çekilince tepki durur
            if ui.get_view() != "profile" && with_state(|st| st.on_battery.load(Ordering::Relaxed)) {
                update_viz(&ui);
            }
            if ui.get_view() == "profile" {
                let m = ui.get_spectrum();
                for (i, v) in frame.into_iter().enumerate() {
                    // Hızlı yükselir, yumuşak iner
                    m.set_row_data(i, v.max(m.row_data(i).unwrap_or(0.0) * 0.82));
                }
            }
        });
    }) {
        Ok(v) => {
            with_state(|st| st.viz = Some(v));
            ui.set_viz_on(true);
        }
        Err(e) => {
            eprintln!("spektrum: {e}");
            // Düğmeye basılıp hiçbir şey olmaması kafa karıştırır; oturumda bir kez söyle
            static TOLD: AtomicBool = AtomicBool::new(false);
            if cfg!(target_os = "linux") && !TOLD.swap(true, Ordering::Relaxed) {
                toast(ui, &tr!("Müziğe tepki için cava kurulu olmalı"));
            }
        }
    }
}

thread_local! {
    /// Akan zemin üreteci ve kaynağının kapak anahtarı (yalnız söz ekranında, Sıvı kapak stilinde).
    static FLOW: RefCell<(flow::Flow, String)> = RefCell::default();
}

/// Y18: söz ekranı açık ve zemin Sıvı kapak ise akan zeminin sıradaki karesi.
fn flow_tick(ui: &AppWindow) {
    if !ui.get_lyrics_open() || ui.get_bg_style() != 3 || !ui.get_has_now() {
        if ui.get_has_flow() {
            ui.set_has_flow(false);
            ui.set_flow_img(Image::default());
        }
        return;
    }
    FLOW.with(|f| {
        let (flow, src) = &mut *f.borrow_mut();
        let key = ui.get_now().key;
        // Yeni kapağın bulanığı gelene kadar eski renklerle akmayı sürdürür
        if ui.get_has_blur() && src.as_str() != key.as_str() {
            if let Some(px) = ui.get_now_blur().to_rgba8() {
                flow.set_source(px.as_bytes(), px.width() as usize, px.height() as usize);
                *src = key.to_string();
            }
        }
        let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(flow::W as u32, flow::H as u32);
        // Müziğe tepki: orta bant akışı hızlandırır, bas zemini hafifçe büker
        let k = ui.get_react_k();
        if flow.render(0.033 * (1.0 + 1.5 * k * ui.get_mid()), k * ui.get_beat(), buf.make_mut_bytes()) {
            ui.set_flow_img(Image::from_rgba8(buf));
            ui.set_has_flow(true);
        }
    });
}

/// Ortam zemini zamanlayıcısı (33 ms): yalnız gerekince çalışır.
/// - İlk açılış/Ayarlar "Görünümünü seç" adımı görünürken (önizlemeler canlı)
/// - Veya Sade (2) dışındaki bir stilde, hareket açıkken, çalarken ve ana sayfa/söz ekranı görünürken
/// Pencere gizliyse ya da oyun modundaysa hiç çalışmaz.
fn update_amb_timer(ui: &AppWindow) {
    let preview_step = ui.get_tastes_open() && ui.get_tastes_step() == 1;
    let lyrics_motion_ok = !ui.get_lyrics_open() || ui.get_lyr_moves();
    let bg_active = ui.get_bg_style() != 2
        && ui.get_bg_moves()
        && lyrics_motion_ok
        && ui.get_playing()
        && (ui.get_lyrics_open() || ui.get_view() == "home");
    let want = !ui.get_window_hidden() && (preview_step || bg_active);
    let weak = ui.as_weak();
    with_state(|st| {
        if want == st.amb_running {
            return;
        }
        st.amb_running = want;
        if !want {
            st.amb_timer.stop();
            return;
        }
        st.amb_timer.start(TimerMode::Repeated, Duration::from_millis(33), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_amb_t(ui.get_amb_t() + 0.033);
                flow_tick(&ui);
            }
        });
    });
}

// ---------- Ayarlar ----------

fn human_bytes(b: u64) -> String {
    let mb = b as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

fn refresh_usage(ui: &AppWindow) {
    let weak = ui.as_weak();
    thread::spawn(move || {
        let used = cache::usage();
        let _ = weak.upgrade_in_event_loop(move |ui| ui.set_cache_usage(human_bytes(used).into()));
    });
}

fn load_settings_ui(ui: &AppWindow, s: &Settings) {
    ui.set_cache_index(s.cache_index());
    ui.set_prefetch_on(s.prefetch);
    ui.set_normalize_on(s.normalize);
    ui.set_discord_on(s.discord_rpc);
    ui.set_close_to_tray(s.close_to_tray);
    ui.set_readahead_index(s.readahead_index());
    ui.set_download_index(s.download_index());
    ui.set_autoradio_on(s.autoradio);
    ui.set_lyrics_style(s.lyrics_style);
    ui.set_lyrics_size(s.lyrics_size);
    ui.set_lyrics_align(s.lyrics_align);
    ui.set_lyrics_spacing(s.lyrics_spacing.clamp(0, 2));
    ui.set_lyrics_motion(s.lyrics_motion);
    ui.set_lyrics_offset_buttons(s.lyrics_offset_buttons);
    ui.set_lyrics_duet(s.lyrics_duet);
    ui.global::<LyricFx>().set_duet_lines(s.lyrics_duet);
    ui.set_eq_button(s.eq_button);
    ui.set_yt_seed_count(s.yt_seed_count as i32);
    ui.set_lyrics_translate(s.lyrics_translate);
    ui.set_keep_index(s.keep_index());
    ui.set_crossfade_index(s.crossfade_index());
    ui.set_eq_on(s.eq_on);
    ui.set_eq_preset(s.eq_preset);
    ui.set_eq_gains(ModelRc::new(VecModel::from(s.eq_gains.to_vec())));
    ui.set_theme_accent(s.theme_accent);
    ui.set_windows_accent(s.windows_accent);
    winaccent::set_enabled(s.windows_accent);
    ui.set_theme_backdrop(s.theme_backdrop);
    ui.set_auto_update(s.auto_update);
    ui.set_halo_color(s.halo_color.clamp(0, 1));
    ui.set_halo_spread(s.halo_spread.clamp(0.6, 1.8));
    ui.set_sidebar_dim(s.sidebar_dim.clamp(0, 2));
    ui.set_lang_index(match s.lang.as_str() { "tr" => 1, "en" => 2, "pt_BR" => 3, _ => 0 });
    ui.set_bg_style(s.bg_style.clamp(0, 4));
    ui.set_bg_level(s.bg_level.clamp(0, 2));
    ui.set_bg_motion(s.bg_motion);
    let an = ui.global::<Anim>();
    an.set_on(s.anim_on);
    an.set_color(s.anim_color);
    an.set_scroll(s.anim_scroll);
    an.set_nav(s.anim_nav);
    an.set_page(s.anim_page);
    ui.set_bg_reactive(s.bg_reactive);
    ui.set_bg_grain(s.bg_grain);
    ui.set_yt_sync_back(s.yt_sync_back);
    ui.set_anon_ping(s.anon_ping);
    apply_theme(ui, s);
}

/// Ekolayzır değişti: arayüz, çalar ve ayar dosyası.
fn eq_changed(ui: &AppWindow, gains: [f32; 10]) {
    let (on, preset) = with_state(|st| (st.settings.eq_on, st.settings.eq_preset));
    ui.set_eq_on(on);
    ui.set_eq_preset(preset);
    ui.set_eq_gains(ModelRc::new(VecModel::from(gains.to_vec())));
    apply_settings(ui);
}

fn rgb(c: u32) -> Color {
    Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

thread_local! {
    /// Tam ekrana geçmeden önce pencere ekranı kaplıyor muydu (çıkınca geri dönsün).
    static FS_WAS_MAX: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Ekranı kaplamadan çıkıp tam ekrana geçme arasındaki kısa an.
    static FS_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Kapaktan türetilen son vurgu (sabit vurgudan otomatiğe dönünce kullanılır)
    static COVER_ACCENT: std::cell::Cell<Option<Color>> = const { std::cell::Cell::new(None) };
}

/// Tema: sabit vurgu (0 = kapaktan) ve zemin renkleri.
fn apply_theme(ui: &AppWindow, s: &Settings) {
    let th = ui.global::<Theme>();
    let bd = settings::BACKDROPS[s.theme_backdrop.clamp(0, settings::BACKDROPS.len() as i32 - 1) as usize];
    th.set_canvas(rgb(bd[0]));
    th.set_outer(rgb(bd[1]));
    th.set_floating(rgb(bd[2]));
    th.set_drawer(rgb(bd[3]));
    let a = settings::ACCENTS[s.theme_accent.clamp(0, settings::ACCENTS.len() as i32 - 1) as usize];
    if a != 0 {
        th.set_accent_to(rgb(a));
    } else if let Some(c) = COVER_ACCENT.with(|x| x.get()) {
        th.set_accent_to(c);
    }
    refresh_amb_discs(ui);
}

/// Kapaktan gelen vurgu: sabit vurgu seçiliyse yalnız saklanır.
fn set_cover_accent(ui: &AppWindow, c: Color) {
    COVER_ACCENT.with(|x| x.set(Some(c)));
    // NEUTRAL: the cover is not loaded yet; keep the old Windows color instead of flashing gray.
    if c != NEUTRAL {
        winaccent::set_color((c.red(), c.green(), c.blue()));
    }
    if ui.get_theme_accent() == 0 {
        ui.global::<Theme>().set_accent_to(c);
    }
    refresh_amb_discs(ui);
}

fn apply_settings(ui: &AppWindow) {
    let prev = with_state(|st| st.settings.clone());
    let s = Settings {
        cache_gb: settings::CACHE_GB[ui.get_cache_index().clamp(0, 4) as usize],
        prefetch: ui.get_prefetch_on(),
        normalize: ui.get_normalize_on(),
        discord_rpc: ui.get_discord_on(),
        close_to_tray: ui.get_close_to_tray(),
        readahead_secs: settings::READAHEAD_SECS[ui.get_readahead_index().clamp(0, 3) as usize],
        download_kbps: settings::DOWNLOAD_KBPS[ui.get_download_index().clamp(0, 3) as usize],
        autoradio: ui.get_autoradio_on(),
        lyrics_style: ui.get_lyrics_style(),
        lyrics_size: ui.get_lyrics_size(),
        lyrics_align: ui.get_lyrics_align(),
        lyrics_spacing: ui.get_lyrics_spacing(),
        lyrics_motion: ui.get_lyrics_motion(),
        lyrics_offset_buttons: ui.get_lyrics_offset_buttons(),
        lyrics_duet: ui.get_lyrics_duet(),
        eq_button: ui.get_eq_button(),
        lyrics_translate: ui.get_lyrics_translate(),
        keep_days: settings::KEEP_DAYS[ui.get_keep_index().clamp(0, 3) as usize],
        volume: ui.get_volume(),
        crossfade_secs: settings::CROSSFADE_SECS[ui.get_crossfade_index().clamp(0, 4) as usize],
        eq_on: ui.get_eq_on(),
        theme_accent: ui.get_theme_accent(),
        windows_accent: ui.get_windows_accent(),
        theme_backdrop: ui.get_theme_backdrop(),
        auto_update: ui.get_auto_update(),
        bg_style: ui.get_bg_style().clamp(0, 4),
        bg_level: ui.get_bg_level(),
        bg_motion: ui.get_bg_motion(),
        anim_on: ui.global::<Anim>().get_on(),
        anim_color: ui.global::<Anim>().get_color(),
        anim_scroll: ui.global::<Anim>().get_scroll(),
        anim_nav: ui.global::<Anim>().get_nav(),
        anim_page: ui.global::<Anim>().get_page(),
        bg_reactive: ui.get_bg_reactive(),
        bg_grain: ui.get_bg_grain(),
        halo_color: ui.get_halo_color().clamp(0, 1),
        halo_spread: ui.get_halo_spread().clamp(0.6, 1.8),
        sidebar_dim: ui.get_sidebar_dim().clamp(0, 2),
        lang: ["", "tr", "en", "pt_BR"][ui.get_lang_index().clamp(0, 3) as usize].to_string(),
        yt_sync_back: ui.get_yt_sync_back(),
        anon_ping: ui.get_anon_ping(),
        ..prev
    };
    with_state(|st| {
        st.player.send(Cmd::Readahead(s.readahead_secs));
        st.player.send(Cmd::Normalize(s.normalize));
        st.player.send(Cmd::Eq(s.eq_on.then_some(s.eq_gains)));
        st.player.send(Cmd::Crossfade(s.crossfade_secs as f64));
        discord::set_enabled(s.discord_rpc);
        winaccent::set_enabled(s.windows_accent);
        if !s.prefetch && st.appended.is_some() {
            st.player.send(Cmd::ClearNext);
            st.appended = None;
        }
        let limit = s.cache_bytes();
        let keep = s.keep_days;
        st.fetcher.set_limits(s.download_kbps as u64 * 1024, limit);
        thread::spawn(move || {
            cache::expire(keep);
            cache::enforce(limit);
        });
        if let Err(e) = s.save() {
            eprintln!("ayarlar kaydedilemedi: {e}");
        }
        st.settings = s;
    });
    let s = with_state(|st| st.settings.clone());
    if s.lang != prev.lang {
        let was = i18n::lang();
        i18n::set(i18n::resolve(&s.lang));
        if was != i18n::lang() {
            // Slint metinleri hemen değişir; Rust'ta kurulan metinler (raflar, bildirimler)
            // yenilenir, YouTube Music içerik dili çözücü yeniden açılınca.
            ui.set_greeting(greeting().into());
            refresh_taste_summary(ui);
            // Raf başlıkları ve kart metinleri Rust'ta kurulur: eldeki veriden yeniden diz ki
            // "Önerileri yenile"ye basmadan yeni dile geçsin.
            let home = with_state(|st| st.home.clone());
            if !(home.personal.is_empty() && home.external.is_empty() && home.explore.is_empty()) {
                show_home(ui, home);
            }
            toast(ui, &tr!("Dil değişti; bazı bölümler yeniden açılınca tamamen güncellenir"));
        }
    }
    apply_theme(ui, &s);
    update_viz(ui);
    update_amb_timer(ui);
    refresh_usage(ui);
}

/// Dokunulan satır zaten çalan şarkıysa baştan başlatma: yanlışlıkla dokunuş müziği bölmesin.
/// Duraklatılmışsa kaldığı yerden sürer. Yüklenirken ya da şarkı bitmişken false döner ki
/// dokunuş yeniden denemeye yarasın.
fn tap_current(ui: &AppWindow, t: Option<&TrackInfo>) -> bool {
    let Some(t) = t else { return false };
    if !ui.get_has_now() || ui.get_now().key != t.key().as_str() || (ui.get_buffering() && ui.get_position() < 1.0) {
        return false;
    }
    if ui.get_playing() {
        return true;
    }
    let (pos, dur) = (ui.get_position(), ui.get_duration());
    if dur > 0.0 && pos >= dur - 1.5 {
        return false;
    }
    ui.invoke_toggle_play();
    true
}

/// Ana sayfa rafının dinleme kaydındaki adı.
fn shelf_src(s: &Section) -> &'static str {
    match s.style {
        1 => "quick",
        6 => "trend",
        _ if s.title == YTM_TASTE => "ytm",
        _ if s.title.starts_with("Çünkü ") || s.title.ends_with(" ve benzerleri") => "similar",
        _ if s.title == "Kaldığın yerden" => "recent",
        _ if s.title == recommend::LISTEN_AGAIN => "again",
        _ => "shelf",
    }
}

/// `src`: listenin nereden geldiği; dinleme kaydına yazılır.
fn play_list(ui: &AppWindow, list: Vec<TrackInfo>, i: usize, src: &str) {
    let model = model_of(&list);
    with_state(|st| {
        st.queue = list;
        st.queue_src = src.to_string();
        st.track_src.clear();
    });
    ui.set_queue(model);
    play_index(ui, i);
}

/// Konuma atla: arayüz hedefi hemen gösterir, mpv'den gelen eski konumlar kısa süre yok sayılır.
fn seek_to(ui: &AppWindow, secs: f64) {
    let prev = ui.get_position();
    let secs = secs.max(0.0);
    // B6C: Uzun sarmada (≥ 8 sn) söz akışı kaymak yerine çapraz geçişle hedefe atlar.
    if (secs as f32 - prev).abs() >= 8.0 && ui.get_lyrics_open() && ui.get_lyric_state() == 2 {
        ui.set_lyric_seek_seq(ui.get_lyric_seek_seq().wrapping_add(1));
    }
    ui.set_position(secs as f32);
    with_state(|st| {
        st.seek_guard = Some((secs as f32, std::time::Instant::now()));
        st.player.send(Cmd::Seek(secs));
    });
    update_lyrics(ui, secs as f32);
    save_session(ui);
}

fn session_path() -> std::path::PathBuf {
    paths::data_dir().join("session.json")
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Session {
    queue: Vec<TrackInfo>,
    index: usize,
    position: f64,
    #[serde(default)]
    src: String,
    #[serde(default)]
    track_src: HashMap<String, String>,
}

/// Pencere boyutu ve ekranı kapla durumunu `settings.json`'a yazar (yalnız değiştiyse).
/// Tam ekran, tepsiye gizli veya küçültülmüş durumları normal boyutu ezmez.
fn capture_window_geometry(ui: &AppWindow) {
    // Tam ekrana geçiş sürerken ya da tam ekrandayken normal boyut/kaplama ezilmesin.
    if ui.get_window_hidden() || FS_PENDING.with(|c| c.get()) || FS_WAS_MAX.with(|c| c.get()) {
        return;
    }
    use slint::winit_030::WinitWindowAccessor;
    let mut info: Option<(u32, u32, bool, Option<[i32; 2]>)> = None;
    ui.window().with_winit_window(|w| {
        if w.fullscreen().is_some() || w.is_minimized() == Some(true) {
            return;
        }
        let max = w.is_maximized();
        let logical = w.inner_size().to_logical::<f32>(w.scale_factor());
        let ww = logical.width.round().max(0.0) as u32;
        let hh = logical.height.round().max(0.0) as u32;
        // Windows küçültülmüş pencereyi -32000'e taşır; ekranı kaplarken de normal konum ezilmesin.
        let pos = if max { None } else { w.outer_position().ok().filter(|p| p.x > -10000 && p.y > -10000).map(|p| [p.x, p.y]) };
        info = Some((ww, hh, max, pos));
    });
    let Some((ww, hh, max, pos)) = info else { return };
    with_state(|st| {
        let mut changed = false;
        if pos.is_some() && st.settings.win_pos != pos {
            st.settings.win_pos = pos;
            changed = true;
        }
        if st.settings.win_maximized != max {
            st.settings.win_maximized = max;
            changed = true;
        }
        if !max && ww >= 640 && hh >= 480 && (st.settings.win_w != ww || st.settings.win_h != hh) {
            st.settings.win_w = ww;
            st.settings.win_h = hh;
            changed = true;
        }
        if changed {
            let _ = st.settings.save();
        }
    });
}

/// Pencere boyutu/konumu ve ses düzeyi: değiştiyse hemen yazılır. Çıkıştaki kayda
/// güvenilmez (görev yöneticisi, Windows oturum kapanışı, çıkışta çökme), bu yüzden
/// birkaç saniyede bir de çağrılır.
fn save_prefs(ui: &AppWindow) {
    capture_window_geometry(ui);
    let vol = ui.get_volume();
    with_state(|st| {
        if (st.settings.volume - vol).abs() > 0.001 {
            st.settings.volume = vol;
            let _ = st.settings.save();
        }
    });
}

/// Kuyruk, çalan parça ve konumu kaydet (kapanışta ve çalarken arada bir).
fn save_session(ui: &AppWindow) {
    save_prefs(ui);
    let s = with_state(|st| {
        st.last_session_save = std::time::Instant::now();
        let i = st.index?;
        if st.queue.is_empty() {
            return None;
        }
        // Dinlenmeye başlanmadan kapatıldıysa geri yüklenen konumu koru
        let pos = st.resume_pos.unwrap_or(ui.get_position() as f64);
        Some(Session { queue: st.queue.clone(), index: i, position: pos, src: st.queue_src.clone(), track_src: st.track_src.clone() })
    });
    let Some(s) = s else { return };
    let p = session_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec(&s).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(tmp, p);
    }
}

/// Açılışta son oturumu geri getir: parça duraklatılmış hazır bekler.
fn restore_session(ui: &AppWindow) {
    let Some(s) = std::fs::read(session_path()).ok().and_then(|r| serde_json::from_slice::<Session>(&r).ok()) else { return };
    let Some(t) = s.queue.get(s.index).cloned() else { return };
    let model = model_of(&s.queue);
    with_state(|st| {
        st.queue = s.queue.clone();
        st.queue_src = s.src.clone();
        st.track_src = s.track_src.clone();
        st.index = Some(s.index);
        st.loaded = false;
        st.resume_pos = Some(s.position);
        st.resume_key = Some(t.key());
        st.pending_start = s.position;
    });
    ui.set_queue(model);
    set_now_ui(ui, &t, s.index);
    with_state(|st| {
        st.listen = None; // geri yükleme dinleme sayılmasın
        st.load_at = None; // bekçi tetiklenmesin
        st.mpris.send(mpris::Msg::Playing(false));
        st.mpris.send(mpris::Msg::Position(s.position));
    });
    ui.set_playing(false);
    ui.set_position(s.position as f32);
    dbg(&format!("oturum geri yüklendi: {} @ {:.0} sn", t.key(), s.position));
}

/// MPRIS (medya tuşları, çubuk) komutlarını uygula.
// ---------- Yenilikler ----------

const NOTES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/notes/v", env!("CARGO_PKG_VERSION"), ".md"));
/// Çevrilmiş notlar (notes/<dil>/vX.Y.Z.md); yoksa boş.
const NOTES_EN: &str = include_str!(concat!(env!("OUT_DIR"), "/notes_en.md"));
const NOTES_PT_BR: &str = include_str!(concat!(env!("OUT_DIR"), "/notes_pt_BR.md"));

fn notes() -> &'static str {
    let pick = |x: &'static str| (!x.trim().is_empty()).then_some(x);
    match i18n::lang() {
        "tr" => NOTES,
        "pt_BR" => pick(NOTES_PT_BR).or(pick(NOTES_EN)).unwrap_or(NOTES),
        _ => pick(NOTES_EN).unwrap_or(NOTES),
    }
}
const CUR_VERSION: &str = env!("CARGO_PKG_VERSION");
const TOUR_TR: &str = include_str!(concat!(env!("OUT_DIR"), "/tour_tr.md"));
const TOUR_EN: &str = include_str!(concat!(env!("OUT_DIR"), "/tour_en.md"));
const TOUR_PT_BR: &str = include_str!(concat!(env!("OUT_DIR"), "/tour_pt_BR.md"));

fn tour_text() -> &'static str {
    let pick = |x: &'static str| (!x.trim().is_empty()).then_some(x);
    match i18n::lang() {
        "tr" => TOUR_TR,
        "pt_BR" => pick(TOUR_PT_BR).or(pick(TOUR_EN)).unwrap_or(TOUR_TR),
        _ => pick(TOUR_EN).unwrap_or(TOUR_TR),
    }
}

/// Tanıtım dosyası: "# Başlık", bir alt yazı satırı, sonra "- simge | başlık | metin" kartları.
fn parse_tour(md: &str) -> Option<(String, String, Vec<TourCard>)> {
    let mut title = String::new();
    let mut sub = String::new();
    let mut cards = Vec::new();
    for raw in md.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix("# ") {
            title = clean_md(h.trim());
        } else if let Some(c) = line.strip_prefix("- ") {
            let mut parts = c.splitn(3, '|').map(str::trim);
            if let (Some(icon), Some(t), Some(text)) = (parts.next(), parts.next(), parts.next()) {
                cards.push(TourCard { icon: icon.into(), title: clean_md(t).into(), text: clean_md(text).into() });
            }
        } else if sub.is_empty() {
            sub = clean_md(line);
        }
    }
    (!title.is_empty() && !cards.is_empty()).then_some((title, sub, cards))
}

/// "0.6.3" → (0, 6). Orta/büyük güncelleme: ilk iki sayıdan biri değişti.
fn minor_of(v: &str) -> Option<(u32, u32)> {
    let mut it = v.trim().trim_start_matches('v').split('.');
    Some((it.next()?.parse().ok()?, it.next()?.split('-').next()?.parse().ok()?))
}

fn is_feature_update(last: &str, cur: &str) -> bool {
    match (minor_of(last), minor_of(cur)) {
        (Some(a), Some(b)) => a != b,
        // Sürüm kaydı olmayan eski kurulum: güncelleme sayılır.
        _ => true,
    }
}

fn clean_md(s: &str) -> String {
    s.replace("**", "").replace('`', "")
}

fn tr_upper(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'i' => out.push('İ'),
            'ı' => out.push('I'),
            _ => {
                for u in c.to_uppercase() {
                    out.push(u);
                }
            }
        }
    }
    out
}

/// Sürüm notu markdown metnini "Yenilikler" penceresi satırlarına ayırır.
/// kind: 0 özet paragraf, 1 bölüm başlığı (`## `), 2 madde (`- `).
fn parse_news(md: &str) -> Vec<NewsRow> {
    let mut rows = Vec::new();
    for raw in md.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix("## ") {
            rows.push(NewsRow {
                kind: 1,
                title: if i18n::is_tr() { tr_upper(&clean_md(h.trim())) } else { clean_md(h.trim()).to_uppercase() }.into(),
                text: "".into(),
            });
        } else if let Some(rest) = line.strip_prefix("- ") {
            let rest = rest.trim();
            let (title, text) = if let Some(after) = rest.strip_prefix("**") {
                if let Some((t, body)) = after.split_once(":**") {
                    (clean_md(t.trim()), clean_md(body.trim()))
                } else {
                    (String::new(), clean_md(rest))
                }
            } else {
                (String::new(), clean_md(rest))
            };
            rows.push(NewsRow {
                kind: 2,
                title: title.into(),
                text: text.into(),
            });
        } else {
            rows.push(NewsRow {
                kind: 0,
                title: "".into(),
                text: clean_md(line).into(),
            });
        }
    }
    rows
}

fn mark_news_seen() {
    with_state(|st| {
        if st.settings.last_seen_version != CUR_VERSION {
            st.settings.last_seen_version = CUR_VERSION.into();
            if let Err(e) = st.settings.save() {
                eprintln!("ayarlar kaydedilemedi: {e}");
            }
        }
    });
}

// ---------- Güncelleme ----------

/// Son sürümü denetle; yenisi varsa (atlanmamışsa) indirip kurmaya başla.
/// `manual`: Ayarlar'dan istendi (pencereyi göster, sonuç ne olursa bildir, atlanan sürümü de kur).
/// Açılıştaki denetim sessizdir: her şey arka planda olur, müzik kesilmez.
fn check_update(ui: &AppWindow, manual: bool) {
    if updater::is_dev_build() {
        if manual {
            toast(ui, &tr!("Geliştirici derlemesi: kendini güncellemez (cargo build ile güncelle)"));
        }
        return;
    }
    if ui.get_update_ready() {
        // Yeni sürüm zaten yerinde; ikinci kez indirme.
        if manual {
            ui.set_update_state(UPD_READY);
        }
        return;
    }
    if manual && updater::BUSY.load(Ordering::SeqCst) && !updater::CANCEL.load(Ordering::Relaxed) {
        ui.set_update_state(UPD_DOWNLOADING); // arka planda sürüyor: penceresini aç
        return;
    }
    if manual {
        ui.set_update_checking(true);
    }
    let skip = with_state(|st| st.settings.skip_version.clone());
    let weak = ui.as_weak();
    thread::spawn(move || {
        let res = updater::check();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_update_checking(false);
            match res {
                Ok(Some(u)) if manual || u.version != skip => start_update(&ui, u, manual),
                Ok(_) => {
                    if manual {
                        toast(&ui, &tr!("Vynz güncel ({})", updater::current()));
                    }
                }
                Err(e) => {
                    eprintln!("güncelleme denetlenemedi: {e}");
                    if manual {
                        toast(&ui, &tr!("Güncelleme denetlenemedi (bağlantı?)"));
                    }
                }
            }
        });
    });
}

// app.slint `update-state` değerleri (0: pencere kapalı)
const UPD_DOWNLOADING: i32 = 1;
const UPD_READY: i32 = 2;
const UPD_FAILED: i32 = 3;
const UPD_RESTARTING: i32 = 4;

/// `show`: ilerleme penceresini aç. Sonuç her durumda kullanıcının onayını bekler; uygulama
/// kendiliğinden yeniden başlamaz.
fn start_update(ui: &AppWindow, u: updater::Update, show: bool) {
    if updater::BUSY.swap(true, Ordering::SeqCst) {
        return; // önceki kurulum (iptal edilmiş olsa da) henüz bitmedi
    }
    ui.set_update_version(u.version.as_str().into());
    ui.set_update_notes(u.notes.as_str().into());
    ui.set_update_progress(0.0);
    ui.set_update_error("".into());
    ui.set_update_busy(true);
    if show {
        ui.set_update_state(UPD_DOWNLOADING);
    }
    updater::CANCEL.store(false, Ordering::Relaxed);
    with_state(|st| st.pending_update = Some(u.clone()));
    let weak = ui.as_weak();
    thread::spawn(move || {
        let w = weak.clone();
        let res = updater::install(&u, &updater::CANCEL, move |p| {
            let _ = w.upgrade_in_event_loop(move |ui| ui.set_update_progress(p));
        });
        updater::BUSY.store(false, Ordering::SeqCst);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_update_busy(false);
            let open = ui.get_update_state() == UPD_DOWNLOADING;
            match res {
                Ok(()) => {
                    ui.set_update_ready(true);
                    if open {
                        ui.set_update_state(UPD_READY);
                    } else {
                        toast(&ui, &tr!("Vynz {} hazır; bir sonraki açılışta geçerli olur", u.version));
                    }
                }
                Err(_) if updater::CANCEL.load(Ordering::Relaxed) => ui.set_update_state(0),
                Err(e) => {
                    eprintln!("güncelleme kurulamadı: {e}");
                    ui.set_update_error(e.into());
                    if open {
                        ui.set_update_state(UPD_FAILED);
                    } else if show {
                        toast(&ui, &tr!("Güncelleme kurulamadı"));
                    }
                }
            }
        });
    });
}

/// Kurulu yeni sürüme geç. Müzik çalıyorsa yeni süreç kaldığı yerden sürdürür.
fn restart_for_update(ui: &AppWindow) {
    ui.set_update_state(UPD_RESTARTING);
    updater::RESUME.store(ui.get_playing(), Ordering::Relaxed);
    // "Yeniden başlatılıyor" bir an görünsün.
    Timer::single_shot(Duration::from_millis(400), || {
        updater::RESTART.store(true, Ordering::Relaxed);
        let _ = slint::quit_event_loop();
    });
}

fn on_mpris(ui: &AppWindow, a: mpris::Act) {
    use mpris::Act;
    match a {
        Act::PlayPause => ui.invoke_toggle_play(),
        Act::Play | Act::Pause => {
            let want_play = matches!(a, Act::Play);
            if ui.get_has_now() && want_play != ui.get_playing() {
                ui.invoke_toggle_play();
            }
        }
        Act::Next => ui.invoke_next(),
        Act::Prev => ui.invoke_prev(),
        Act::Seek(off) => seek_to(ui, ui.get_position() as f64 + off),
        Act::SetPosition(p) => seek_to(ui, p),
        Act::Volume(v) => {
            let v = v.clamp(0.0, 1.0);
            ui.set_volume(v as f32);
            with_state(|st| {
                st.player.send(Cmd::Volume(v));
                // Yeni değeri MPRIS'e geri bildir; yoksa istemciler eski sesi görüp oradan hesaplar.
                st.mpris.send(mpris::Msg::Volume(v));
            });
        }
        Act::Shuffle(on) => {
            if on != ui.get_shuffle_on() {
                toggle_shuffle(ui);
            }
        }
        Act::Loop(mode) => {
            for _ in 0..3 {
                if ui.get_repeat_mode() == mode {
                    break;
                }
                cycle_repeat(ui);
            }
        }
    }
}

/// Pencereyi sistem tepsisine gizle. Mini oynatıcıya geçişle aynı yol: kaynaklar bırakılır,
/// yüzey (GPU bağlamı ve dokular) kaldırılır, ayırıcı boş sayfaları geri verir.
fn hide_to_tray(ui: &AppWindow) {
    hide_main(ui);
}

/// Düşük kaynak: animasyonları durdur, çalan dışındaki kapakları bellekten at, spektrumu kapat.
/// Tepsiye inerken ve oyun modunda kullanılır.
fn release_ram(ui: &AppWindow) {
    ui.set_window_hidden(true);
    ui.global::<Motion>().set_paused(true);
    let now_key = if ui.get_has_now() { Some(ui.get_now().key.to_string()) } else { None };
    ARTS.with(|m| m.borrow_mut().retain(|k, _| now_key.as_deref() == Some(k.as_str())));
    ART_ORDER.with(|q| q.borrow_mut().retain(|k| now_key.as_deref() == Some(k.as_str())));
    BANNER_ORDER.with(|q| q.borrow_mut().clear());
    BLURS.with(|m| m.borrow_mut().clear());
    BLUR2S.with(|m| m.borrow_mut().clear());
    PALETTES.with(|m| m.borrow_mut().clear());
    BLUR_ORDER.with(|q| q.borrow_mut().clear());
    BLUR2_ORDER.with(|q| q.borrow_mut().clear());
    BIGS.with(|m| m.borrow_mut().clear());
    BIG_ORDER.with(|q| q.borrow_mut().clear());
    strip_model_art(ui, now_key.as_deref());
    with_state(|st| {
        st.requested.clear();
        if let Some(k) = &now_key {
            st.requested.insert(k.clone());
        }
        st.viz = None;
    });
    ui.set_viz_on(false);
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Pencerenin başlık çubuğu hiçbir etkin monitörde görünmüyorsa (monitör söküldü, Windows'ta
/// Win+P "Yalnız bilgisayar ekranı" ile ikinci ekran kapatıldı vb.) ana monitörde ortala.
fn ensure_on_screen(ui: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| {
        if w.is_maximized() || w.fullscreen().is_some() {
            // Ekranı kaplayan pencere de kapalı monitörde kalmış olabilir: monitörü yoksa önce normale al.
            if w.current_monitor().is_some() {
                return;
            }
            w.set_maximized(false);
        }
        let Ok(p) = w.outer_position() else { return };
        let (x, y) = (p.x, p.y);
        let visible = w.available_monitors().any(|m| {
            let (mp, ms) = (m.position(), m.size());
            x + 120 > mp.x && x + 120 < mp.x + ms.width as i32 && y + 20 >= mp.y && y + 20 < mp.y + ms.height as i32
        });
        if !visible {
            // Kapalı monitör current_monitor olarak dönebilir: önce birincil monitör.
            if let Some(m) = w.primary_monitor().or_else(|| w.available_monitors().next()) {
                let (mp, ms, ws) = (m.position(), m.size(), w.outer_size());
                let cx = mp.x + (ms.width as i32 - ws.width as i32).max(0) / 2;
                let cy = mp.y + (ms.height as i32 - ws.height as i32).max(0) / 2;
                w.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(cx, cy));
            }
        }
    });
}

/// Tepsiden geri dön: pencereyi göster ve kapakları disk önbelleğinden hızla doldur.
#[allow(dead_code)]
fn show_from_tray(ui: &AppWindow) {
    ui.set_window_hidden(false);
    ui.global::<Motion>().set_paused(false);
    use slint::winit_030::WinitWindowAccessor;
    let _ = ui.show();
    ui.window().with_winit_window(|w| {
        w.set_visible(true);
        w.set_minimized(false);
    });
    ensure_on_screen(ui);
    ui.window().with_winit_window(|w| w.focus_window());
    reload_art(ui);
}

/// Bellekten atılan kapakları disk önbelleğinden yeniden iste (yalnız çalan, sıradaki ve görünür pencere).
fn reload_art(ui: &AppWindow) {
    if ui.get_has_now() {
        let key = ui.get_now().key.to_string();
        with_state(|st| {
            if let Some(idx) = st.index {
                if let Some(t) = st.queue.get(idx).filter(|t| t.key() == key).cloned() {
                    st.requested.remove(&format!("B|{key}"));
                    request_big(st, &t);
                }
                if let Some(next) = st.queue.get(idx + 1).cloned() {
                    st.requested.remove(&format!("B|{}", next.key()));
                    request_big(st, &next);
                    request_art(st, &next);
                }
            }
        });
    }
    sync_visible_art(ui);
}

/// Alıntı kartı önizlemesinin son isteği (eski sonuçlar atılır).
static QUOTE_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Alıntı kartı için UI'dan toplanan girdiler; çizim arka iş parçacığında yapılır.
struct QuoteJob {
    lines: Vec<String>,
    title: String,
    artist: String,
    cover: Option<(Vec<u8>, u32, u32)>,
    colors: [(u8, u8, u8); 3],
}

impl QuoteJob {
    fn from_ui(ui: &AppWindow, lines: &ModelRc<slint::SharedString>) -> Option<Self> {
        let lines: Vec<String> = (0..lines.row_count())
            .filter_map(|i| lines.row_data(i))
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
            .collect();
        if lines.is_empty() {
            return None;
        }
        let now = ui.get_now();
        let cover = if now.has_art {
            now.art.to_rgba8().map(|b| (b.as_bytes().to_vec(), b.width(), b.height()))
        } else {
            None
        };
        let rgb = |c: slint::Color| (c.red(), c.green(), c.blue());
        Some(Self {
            lines,
            title: now.title.to_string(),
            artist: now.artist.to_string(),
            cover,
            colors: [rgb(ui.get_amb1()), rgb(ui.get_amb2()), rgb(ui.get_amb3())],
        })
    }

    fn render(&self) -> image::RgbaImage {
        let cov = self.cover.as_ref().map(|(v, w, h)| (v.as_slice(), *w, *h));
        quote_card::render(&self.lines, &self.title, &self.artist, cov, self.colors)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Güncellemeden sonra yeniden açıldıysak eski süreç kapanana kadar bekle (MPRIS adı vb.).
    updater::wait_for_parent();
    // Zaten açıksa onu öne getir ve çık (güncelleme yeniden açılışı eski süreci yukarıda bekler)
    // `vynz --quit`: çalışan kopyayı (tepside/minide olsa da) düzgünce kapat; oturum kaydedilir.
    if std::env::args().any(|a| a == "--quit") {
        if !single::send("quit") {
            eprintln!("çalışan Vynz bulunamadı");
            std::process::exit(1);
        }
        return Ok(());
    }
    // `vynz vynz://track/…`: paylaşım bağlantısı (tarayıcıdan ya da işletim sisteminden).
    let shared = share::from_args();
    if single::enabled() {
        let sent = match &shared {
            Some((t, n)) => single::send(&format!("open {}{}", t.uri(), n.as_ref().map(|n| format!("?n={n}")).unwrap_or_default())),
            None => single::signal_existing(),
        };
        if sent {
            return Ok(());
        }
    }
    // Tek kopya biziz: güncelleme arka planda kurulduysa eski kopya bir süre daha çalışabilir;
    // onun dosyalarına (python, .old) ikinci bir açılış dokunmasın diye buradan sonra.
    updater::cleanup_old();
    std::thread::spawn(updater::sync_uninstall_entry);
    std::thread::spawn(share::register_handler);
    lyrics::prune_cache_bg();
    // Y14: kasayı pencere kurulurken arka planda ısıt; çözücünün ilk başlatılması (ana iş parçacığında
    // olabilir) böylece kasaya değil belleğe bakar. Doğrulanmadı: kilitli kasada kilit penceresi
    // açıkken ilk istek bu ısıtma bitene kadar bekleyebilir (OnceLock).
    std::thread::spawn(|| {
        if secrets::usable() {
            let _ = secrets::get(resolve::OAUTH_SECRET);
            let _ = secrets::get(YT_COOKIE_SECRET);
        }
    });
    let ui = AppWindow::new()?;
    // Dil: Slint çevirisi platform hazır olunca seçilebiliyor (AppWindow::new sonrası)
    i18n::set(i18n::resolve(&Settings::load().lang));
    if single::enabled() {
        let w = ui.as_weak();
        single::listen(move |cmd| {
            if cmd == "quit" {
                let _ = slint::invoke_from_event_loop(|| {
                    let _ = slint::quit_event_loop();
                });
                return;
            }
            let raw = cmd.strip_prefix("open ").unwrap_or("");
            let target = share::parse(raw);
            let n = share::nonce(raw);
            let _ = w.upgrade_in_event_loop(move |ui| {
                // Tepside ya da mini oynatıcıdaysa ana pencereyi getir
                show_from_tray(&ui);
                mini_close();
                if let Some(t) = target {
                    open_shared(&ui, t);
                    if let Some(n) = n {
                        share::confirm_opened(n);
                    }
                }
            });
        });
    }
    // Wayland app_id. Needs the platform (so after AppWindow::new) but must come before
    // the native window is created on first show. Without it the window has an empty
    // class and docks cannot match it to vynz.desktop.
    let _ = slint::set_xdg_app_id("vynz");
    ui.set_app_version(updater::current().into());
    if let Ok(t) = std::env::var("VYNZ_TITLE") {
        ui.set_window_title(t.into()); // testte pencereyi ayırt etmek için
    }
    let weak = ui.as_weak();
    let settings = Settings::load();
    load_settings_ui(&ui, &settings);

    let player = {
        let weak = weak.clone();
        Player::spawn(settings.readahead_secs, move |ev| {
            let _ = weak.upgrade_in_event_loop(move |ui| on_player_event(&ui, ev));
        })?
    };
    ui.set_volume(settings.volume.clamp(0.0, 1.0));
    player.send(Cmd::Volume(ui.get_volume() as f64));
    let repeat0 = settings.repeat_mode.clamp(0, 2);
    ui.set_repeat_mode(repeat0);
    player.send(Cmd::LoopFile(repeat0 == 2));

    let metered = Arc::new(AtomicBool::new(false));
    let on_battery = Arc::new(AtomicBool::new(false));
    start_env_monitor(metered.clone(), on_battery.clone());
    let resolver = Resolver::new(None);
    runtime::maybe_update_background();
    discord::start(settings.discord_rpc);
    let mpris_server = {
        let weak = weak.clone();
        mpris::Mpris::start(move |a| {
            let _ = weak.upgrade_in_event_loop(move |ui| on_mpris(&ui, a));
        })
    };
    mpris_server.send(mpris::Msg::Volume(ui.get_volume() as f64));
    let fetcher = fetcher::Fetcher::new(settings.download_kbps as u64 * 1024, settings.cache_bytes(), metered.clone());
    {
        // Açılışta ve sonra günde bir: süresi dolan şarkılar, eski kapaklar.
        let limit = settings.cache_bytes();
        let keep = settings.keep_days;
        thread::spawn(move || loop {
            cache::expire(keep);
            cache::enforce(limit);
            art::prune(30, 150 * 1024 * 1024);
            thread::sleep(Duration::from_secs(24 * 3600));
        });
    }

    let downloader = {
        let w = weak.clone();
        downloads::Downloader::new(move |ev| {
            let _ = w.upgrade_in_event_loop(move |ui| on_download_event(&ui, ev));
        })
    };
    let pool = start_art_pool(weak.clone());
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            providers: vec![Arc::new(Ytm::new(resolver.clone())), Arc::new(SoundCloud::new(resolver.clone()))],
            player,
            resolver: resolver.clone(),
            settings,
            art_tx: pool.0,
            art_hot: pool.1,
            shelves: Vec::new(),
            results: Vec::new(),
            queue: Vec::new(),
            index: None,
            appended: None,
            fetcher: fetcher.clone(),
            dl_list: downloads::load(),
            dl_pending: Vec::new(),
            dl_ok: Vec::new(),
            dl_failed: Vec::new(),
            downloader: downloader.clone(),
            cache_queued: 0,
            play_seq: 0,
            loaded: false,
            fallback_tried: false,
            fail_streak: 0,
            refreshed: false,
            search_seq: 0,
            search_kinds_done: Default::default(),
            coll_artist: None,
            follows: load_follows(),
            lib_artists: Vec::new(),
            requested: HashSet::new(),
            toast_timer: Timer::default(),
            undo: None,
            hover_timer: Timer::default(),
            metered,
            on_battery,
            imported: None,
            import_origin: String::new(),
            playlists: library::load(),
            current_pl: None,
            pl_visible: Vec::new(),
            pl_filter: String::new(),
            list_filter: String::new(),
            liked_visible: Vec::new(),
            dl_visible: Vec::new(),
            lyrics: HashMap::new(),
            lyr_pending: HashSet::new(),
            lyr_error: None,
            lyr_retry_attempt: 0,
            lyr_retry_timer: Timer::default(),
            lyr_line: None,
            lyr_spoken: 0,
            lyr_seg: None,
            lyr_hi: 0.0,
            lyr_force: false,
            lyr_offsets: load_offsets(),
            history: history::History::load(),
            listen: None,
            listen_src: String::new(),
            queue_src: String::new(),
            track_src: HashMap::new(),
            shuffle_orig: None,
            repeat: repeat0,
            radio_busy: false,
            skip_seq: None,
            menu: None,
            artist_pick: (Vec::new(), String::new()),
            pending_update: None,
            sync_status: None,

            mix: Vec::new(),
            discover: Vec::new(),
            coll: None,
            artist: None,
            banner_key: String::new(),
            coll_cover_key: String::new(),
            browse: Vec::new(),
            home: HomeData::default(),
            viz: None,
            prof_tracks: Vec::new(),
            file_lists: Vec::new(),
            mpris: mpris_server.clone(),
            seek_pending: false,
            last_pos: (0.0, std::time::Instant::now()),
            nav: vec!["home".into()],
            sheets: Vec::new(),
            coll_gen: 0,
            nav_skip: false,
            top: None,
            search_shelves: Vec::new(),
            search_timer: Timer::default(),
            translations: HashMap::new(),
            tr_pending: HashSet::new(),
            load_at: None,
            progressed: false,
            watchdog: Timer::default(),
            seek_guard: None,
            pending_start: 0.0,
            resume_pos: None,
            resume_key: None,
            last_session_save: std::time::Instant::now(),
            taste_cache: HashMap::new(),
            taste_samples: Vec::new(),
            taste_draft_genres: Vec::new(),
            taste_draft_blocked: Vec::new(),
            taste_draft_tracks: Vec::new(),
            amb_timer: Timer::default(),
            amb_running: false,
        })
    });
    with_state(|st| {
        st.player.send(Cmd::Normalize(st.settings.normalize));
        st.player.send(Cmd::Eq(st.settings.eq_on.then_some(st.settings.eq_gains)));
        st.player.send(Cmd::Crossfade(st.settings.crossfade_secs as f64));
    });
    refresh_playlists(&ui);
    refresh_liked(&ui);
    refresh_downloads(&ui);
    refresh_hidden(&ui);
    refresh_taste_summary(&ui);
    ui.set_runtime_status(runtime::status_text().into());
    if !runtime::is_ready() {
        ui.set_setup_banner(tr!("Çözücü ortamı arka planda hazırlanıyor…").into());
        let weak = weak.clone();
        thread::spawn(move || {
            let _ = runtime::ensure_ready();
            let status = runtime::status_text();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_setup_banner("".into());
                ui.set_runtime_status(status.into());
            });
        });
    }

    ui.on_art_viewport_changed({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                schedule_visible_art(&ui);
            }
        }
    });
    ui.on_shelf_page_changed({
        let weak = weak.clone();
        move |group, si, page| {
            SHELF_PAGES.with(|m| {
                m.borrow_mut().insert((group, si.max(0) as usize), page.max(0) as usize);
            });
            if let Some(ui) = weak.upgrade() {
                schedule_visible_art(&ui);
            }
        }
    });
    ui.on_play_shelf({
        let weak = weak.clone();
        move |si, i| {
            let Some(ui) = weak.upgrade() else { return };
            let shelf = with_state(|st| st.shelves.get(si as usize).map(|s| (s.items.clone(), shelf_src(s))));
            let Some((list, src)) = shelf else { return };
            if i < 0 {
                // Odak bandı "Tümünü çal": tüm listeyi sırayla çal
                if !list.is_empty() {
                    play_list(&ui, list, 0, src);
                }
            } else if let Some(t) = list.get(i as usize).cloned() {
                if tap_current(&ui, Some(&t)) {
                    return;
                }
                // Tekil şarkı tıklaması: hemen çal ve o şarkının radyosunu başlat
                play_list(&ui, vec![t.clone()], 0, src);
                start_radio(&ui, t);
            }
        }
    });
    ui.on_play_result({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            remember_search(&ui, &ui.get_last_query());
            if let Some(t) = with_state(|st| st.results.get(i as usize).cloned()) {
                if tap_current(&ui, Some(&t)) {
                    return;
                }
                play_list(&ui, vec![t.clone()], 0, "search");
                start_radio(&ui, t);
            }
        }
    });
    ui.on_play_queue({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                if tap_current(&ui, with_state(|st| st.queue.get(i as usize).cloned()).as_ref()) {
                    return;
                }
                play_index(&ui, i as usize);
            }
        }
    });
    ui.on_hover_shelf(|si, i, on| {
        let t = if on {
            with_state(|st| st.shelves.get(si as usize).and_then(|s| s.items.get(i as usize).cloned()))
        } else {
            None
        };
        on_hover(t);
    });
    ui.on_hover_result(|i, on| {
        let t = if on { with_state(|st| st.results.get(i as usize).cloned()) } else { None };
        on_hover(t);
    });
    ui.on_search({
        let weak = weak.clone();
        move |q| {
            if let Some(ui) = weak.upgrade() {
                // Yapıştırılan Vynz / YouTube Music bağlantısı doğrudan açılır.
                if let Some(t) = share::parse(&q) {
                    open_shared(&ui, t);
                    return;
                }
                remember_search(&ui, &q);
                search(&ui, q.trim().to_string());
            }
        }
    });
    ui.on_split_words(|s| {
        ModelRc::new(VecModel::from(s.split_whitespace().map(slint::SharedString::from).collect::<Vec<_>>()))
    });
    ui.on_first_letter(|s| {
        s.trim().chars().next().map(|c| if i18n::is_tr() { tr_upper(&c.to_string()) } else { c.to_uppercase().collect() }).unwrap_or_default().into()
    });
    ui.on_search_tab_changed({
        let weak = weak.clone();
        move |tab| {
            if let Some(ui) = weak.upgrade() {
                search_tab(&ui, tab);
            }
        }
    });
    ui.on_clear_recent_searches({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_recent_searches(&ui, &[]);
            }
        }
    });
    {
        let m: Vec<slint::SharedString> = load_recent_searches().iter().map(|s| s.as_str().into()).collect();
        ui.set_recent_searches(ModelRc::new(VecModel::from(m)));
    }
    ui.on_toggle_play({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            // Geri yüklenen oturum: parça henüz mpv'de değil, kaldığı yerden başlat
            let resume = with_state(|st| (!st.loaded && st.resume_pos.is_some()).then_some(st.index).flatten());
            if let Some(i) = resume {
                play_index(&ui, i);
                return;
            }
            let playing = ui.get_playing();
            with_state(|st| st.player.send(Cmd::SetPause(playing)));
        }
    });
    ui.on_seek({
        let weak = weak.clone();
        move |secs| {
            if let Some(ui) = weak.upgrade() {
                seek_to(&ui, secs as f64);
            }
        }
    });
    ui.on_set_volume(|v| {
        with_state(|st| {
            st.player.send(Cmd::Volume(v as f64));
            st.mpris.send(mpris::Msg::Volume(v as f64));
        })
    });
    ui.on_next({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                step(&ui, 1)
            }
        }
    });
    ui.on_prev({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            // Geri yüklenen oturum: parça henüz mpv'de değil, Seek boşa gider ve konum
            // hep >3 sn kalırdı; önceki şarkıya hiç geçilemiyordu. Önce başa sar (yerel),
            // ikinci basışta öncekine geç.
            let restored = with_state(|st| !st.loaded && st.resume_pos.is_some());
            if restored && ui.get_position() > 3.0 {
                with_state(|st| {
                    st.resume_pos = Some(0.0);
                    st.pending_start = 0.0;
                    st.mpris.send(mpris::Msg::Position(0.0));
                });
                ui.set_position(0.0);
                update_lyrics(&ui, 0.0);
            } else if !restored && ui.get_position() > 3.0 {
                with_state(|st| st.player.send(Cmd::Seek(0.0)));
            } else {
                step(&ui, -1)
            }
        }
    });
    ui.on_settings_changed({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                apply_settings(&ui);
            }
        }
    });
    ui.on_clear_cache({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            thread::spawn(cache::clear);
            ui.set_cache_usage("0 MB".into());
            toast(&ui, &tr!("Önbellek temizlendi"));
        }
    });

    ui.on_view_changed({
        let weak = weak.clone();
        move |v| {
            let Some(ui) = weak.upgrade() else { return };
            let can = with_state(|st| {
                if st.nav_skip {
                    st.nav_skip = false;
                } else if st.nav.last().map(|x| x.as_str()) != Some(v.as_str()) {
                    st.nav.push(v.to_string());
                    if st.nav.len() > 30 {
                        st.nav.remove(0);
                    }
                }
                st.nav.len() > 1
            });
            ui.set_can_back(can);
            if v == "profile" {
                refresh_profile(&ui);
            }
            update_viz(&ui);
            update_amb_timer(&ui);
        }
    });
    ui.on_play_profile_track({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let list = with_state(|st| st.prof_tracks.clone());
            if !list.is_empty() {
                if tap_current(&ui, list.get(i as usize)) {
                    return;
                }
                play_list(&ui, list, i as usize, "profile");
            }
        }
    });
    ui.on_lyric_relayout({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            with_state(|st| st.lyr_force = true);
            let pos = ui.get_position();
            update_lyrics(&ui, pos);
        }
    });
    ui.on_open_lyric_link({
        let weak = weak.clone();
        move |which| {
            let Some(ui) = weak.upgrade() else { return };
            let key = ui.get_now().key.to_string();
            let url = with_state(|st| {
                let c = st.lyrics.get(&key)?.as_lyrics()?.credit.clone()?;
                Some(if which == 0 { c.song_url } else { c.user_url })
            });
            if let Some(u) = url.filter(|u| !u.is_empty()) {
                let _ = open::that_detached(u);
            }
        }
    });
    ui.on_sheet_back({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                sheet_back(&ui);
            }
        }
    });
    ui.on_go_back({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let prev = with_state(|st| {
                if st.nav.len() < 2 {
                    return None;
                }
                st.nav.pop();
                st.nav_skip = true;
                st.nav.last().cloned()
            });
            if let Some(p) = prev {
                ui.set_lyrics_open(false);
                ui.set_view(p.into());
                ui.set_can_back(with_state(|st| st.nav.len() > 1));
            }
        }
    });
    ui.on_search_edited({
        let weak = weak.clone();
        move |t| {
            if let Some(ui) = weak.upgrade() {
                search_edited(&ui, t.to_string());
            }
        }
    });
    ui.on_play_top({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            remember_search(&ui, &ui.get_last_query());
            match with_state(|st| st.top.clone()) {
                Some(Top::Song(t)) => {
                    if tap_current(&ui, Some(&t)) {
                        return;
                    }
                    play_list(&ui, vec![t.clone()], 0, "search");
                    start_radio(&ui, t);
                }
                Some(Top::Card(c)) => open_card(&ui, c),
                None => {}
            }
        }
    });
    ui.on_open_search_card({
        let weak = weak.clone();
        move |si, i| {
            let Some(ui) = weak.upgrade() else { return };
            remember_search(&ui, &ui.get_last_query());
            let c = with_state(|st| st.search_shelves.get(si as usize).and_then(|s| s.cards.get(i as usize)).cloned());
            if let Some(c) = c {
                open_card(&ui, c);
            }
        }
    });
    ui.on_open_card({
        let weak = weak.clone();
        move |si, i| {
            let Some(ui) = weak.upgrade() else { return };
            let c = with_state(|st| st.shelves.get(si as usize).and_then(|s| s.cards.get(i as usize)).cloned());
            if let Some(c) = c {
                open_card(&ui, c);
            }
        }
    });
    ui.on_open_browse_card({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(c) = with_state(|st| st.browse.get(i as usize).cloned()) {
                open_card(&ui, c);
            }
        }
    });
    ui.on_play_collection({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(list) = with_state(|st| st.coll.as_ref().map(|c| c.1.clone())) {
                if !list.is_empty() {
                    if i >= 0 && tap_current(&ui, list.get(i as usize)) {
                        return;
                    }
                    play_list(&ui, list, i.max(0) as usize, "collection");
                }
            }
        }
    });
    ui.on_play_artist({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let list = with_state(|st| st.artist.as_ref().map(|a| a.1.clone())).unwrap_or_default();
            if !list.is_empty() {
                if i >= 0 && tap_current(&ui, list.get(i as usize)) {
                    return;
                }
                play_list(&ui, list, i.max(0) as usize, "artist");
            }
        }
    });
    ui.on_shuffle_artist({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let list = with_state(|st| st.artist.as_ref().map(|a| a.1.clone())).unwrap_or_default();
            if !list.is_empty() {
                play_list(&ui, shuffled(list), 0, "artist");
            }
        }
    });
    ui.on_radio_artist({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(t) = with_state(|st| st.artist.as_ref().and_then(|a| a.1.first().cloned())) {
                start_radio(&ui, t);
            }
        }
    });
    ui.on_open_artist_card({
        let weak = weak.clone();
        move |si, i| {
            let Some(ui) = weak.upgrade() else { return };
            let c = with_state(|st| st.artist.as_ref().and_then(|a| a.2.get(si as usize)).and_then(|s| s.cards.get(i as usize)).cloned());
            if let Some(c) = c {
                open_card(&ui, c);
            }
        }
    });
    ui.on_share_collection({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                share_collection(&ui);
            }
        }
    });
    ui.on_toggle_follow({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_follow(&ui);
            }
        }
    });
    ui.on_lib_view_changed({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                refresh_lib_view(&ui);
            }
        }
    });
    ui.on_lib_open_artist({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(c) = with_state(|st| st.lib_artists.get(i as usize).cloned()) {
                open_card(&ui, c);
            }
        }
    });
    ui.on_save_collection({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_collection(&ui);
            }
        }
    });
    ui.on_toggle_like({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_like_current(&ui);
            }
        }
    });
    ui.on_toggle_shuffle({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_shuffle(&ui);
            }
        }
    });
    ui.on_cycle_repeat({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                cycle_repeat(&ui);
            }
        }
    });
    ui.on_play_mix({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mix = with_state(|st| st.mix.clone());
            if !mix.is_empty() {
                play_list(&ui, mix, 0, "mix");
            }
        }
    });
    ui.on_refresh_home({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                // Önbellekteki eski sayfa yeniden basılmaz (kapaklar bir an yenilenir gibi oluyordu);
                // raflar yerinde kalır, düğme "Yenileniyor…" der, yeni öneriler tek seferde gelir.
                ui.set_home_refreshing(true);
                load_home_with(&ui, false);
            }
        }
    });
    ui.on_radio_from_current({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(t) = with_state(|st| st.index.and_then(|i| st.queue.get(i).cloned())) {
                start_radio(&ui, t);
            }
        }
    });
    ui.on_queue_remove({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                queue_remove(&ui, i as usize);
            }
        }
    });
    ui.on_queue_move({
        let weak = weak.clone();
        move |i, d| {
            if let Some(ui) = weak.upgrade() {
                queue_move(&ui, i as usize, d);
            }
        }
    });
    ui.on_queue_clear({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                queue_clear(&ui);
            }
        }
    });
    ui.on_update_later({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            updater::CANCEL.store(true, Ordering::Relaxed);
            ui.set_update_state(0);
        }
    });
    ui.on_update_skip({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            updater::CANCEL.store(true, Ordering::Relaxed);
            ui.set_update_state(0);
            with_state(|st| {
                if let Some(u) = &st.pending_update {
                    st.settings.skip_version = u.version.clone();
                    let _ = st.settings.save();
                }
            });
            toast(&ui, &tr!("Bu sürüm atlanacak; Ayarlar'dan yine kurabilirsin"));
        }
    });
    ui.on_update_retry({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(u) = with_state(|st| st.pending_update.clone()) {
                start_update(&ui, u, true);
            }
        }
    });
    ui.on_update_restart({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                restart_for_update(&ui);
            }
        }
    });
    ui.on_update_open_page(|| {
        let _ = open::that_detached(updater::RELEASES_PAGE);
    });
    ui.on_check_updates({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                check_update(&ui, true);
            }
        }
    });
    ui.on_tour_closed({
        let weak = weak.clone();
        move |show_notes| {
            if let Some(ui) = weak.upgrade() {
                ui.set_tour_open(false);
                if show_notes {
                    // Notlar kapanınca news-closed işaretler.
                    ui.set_news_open(true);
                } else {
                    mark_news_seen();
                    maybe_show_welcome_login(&ui);
                }
            }
        }
    });
    ui.on_news_closed({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_news_open(false);
                mark_news_seen();
                maybe_show_welcome_login(&ui);
            }
        }
    });
    ui.on_news_try_look({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_news_open(false);
                mark_news_seen();
                ui.set_settings_tab(3);
                ui.set_settings_open(true);
            }
        }
    });
    ui.on_welcome_finished({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                // Görünüm adımında seçilen ayarlar kalıcı olsun
                ui.invoke_settings_changed();
                ui.invoke_go("home".into());
            }
        }
    });
    ui.on_welcome_login_dismiss(|| {
        mark_login_prompt_done();
    });
    ui.on_eq_set({
        let weak = weak.clone();
        move |band, gain| {
            let Some(ui) = weak.upgrade() else { return };
            let gains = with_state(|st| {
                if let Some(g) = st.settings.eq_gains.get_mut(band as usize) {
                    *g = gain.clamp(-12.0, 12.0);
                }
                st.settings.eq_preset = settings::EQ_PRESETS.iter().position(|(_, p)| *p == st.settings.eq_gains).map(|i| i as i32).unwrap_or(-1);
                st.settings.eq_on = true;
                st.settings.eq_gains
            });
            eq_changed(&ui, gains);
        }
    });
    ui.on_eq_pick({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let Some((_, g)) = settings::EQ_PRESETS.get(i as usize) else { return };
            with_state(|st| {
                st.settings.eq_gains = *g;
                st.settings.eq_preset = i;
                st.settings.eq_on = i != 0 || st.settings.eq_on;
            });
            eq_changed(&ui, *g);
        }
    });
    ui.global::<Motion>().on_rtl(|t| vynz_core::lyrics::is_rtl(&t));
    ui.global::<Nav>().on_artist({
        let weak = weak.clone();
        move |artists, key, x, y| {
            let Some(ui) = weak.upgrade() else { return };
            let names = split_artists(&artists);
            // Yalnız YouTube Music anahtarında videoId ipucu var ("0-<id>")
            let vid = key.strip_prefix("0-").unwrap_or("").to_string();
            match names.len() {
                0 => {}
                1 => open_artist_by_name(&ui, &names[0], &vid),
                _ => {
                    ui.set_artist_pick_names(ModelRc::new(VecModel::from(names.iter().map(|n| slint::SharedString::from(n.as_str())).collect::<Vec<_>>())));
                    ui.set_artist_pick_x(x);
                    ui.set_artist_pick_y(y);
                    ui.set_menu_open(false);
                    ui.set_artist_pick_open(true);
                    with_state(|st| st.artist_pick = (names, vid));
                }
            }
        }
    });
    ui.on_artist_pick({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let pick = with_state(|st| st.artist_pick.0.get(i as usize).cloned().map(|n| (n, st.artist_pick.1.clone())));
            if let Some((name, vid)) = pick {
                open_artist_by_name(&ui, &name, &vid);
            }
        }
    });
    ui.on_menu_for({
        let weak = weak.clone();
        move |kind, a, b| {
            let Some(ui) = weak.upgrade() else { return };
            let t = with_state(|st| {
                let t = menu_target(st, kind, a, b);
                st.menu = t.clone();
                t.map(|t| (t.title.clone(), st.history.is_liked(&t.key()), st.history.is_boosted(&t.key())))
            });
            match t {
                Some((title, liked, boosted)) => {
                    let dl = with_state(|st| st.menu.as_ref().map(|t| dl_state(&t.key()))).unwrap_or(0.0);
                    ui.set_menu_dl(if dl >= 3.0 { 2 } else { (dl >= 1.0) as i32 });
                    ui.set_menu_title(title.into());
                    ui.set_menu_liked(liked);
                    ui.set_menu_boosted(boosted);
                    let (ytm, album) = with_state(|st| st.menu.as_ref().map(|t| (t.source == Source::Ytm, !t.album.is_empty()))).unwrap_or_default();
                    ui.set_menu_can_artist(ytm);
                    // Albüm adı boş olsa da (arama satırları) kimlik şarkının kaydından bulunur.
                    let _ = album;
                    ui.set_menu_can_album(ytm);
                }
                None => ui.set_menu_open(false),
            }
        }
    });
    ui.on_menu_action({
        let weak = weak.clone();
        move |a| {
            if let Some(ui) = weak.upgrade() {
                ui.set_menu_open(false);
                menu_action(&ui, a);
            }
        }
    });
    ui.on_lyrics_web_search({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let now = ui.get_now();
            let q = tr!("{} {} şarkı sözleri", now.artist, now.title);
            let enc: String = q
                .bytes()
                .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") })
                .collect();
            let _ = open::that_detached(format!("https://www.google.com/search?q={enc}"));
        }
    });
    ui.on_lyrics_retry({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                retry_current_lyrics(&ui);
            }
        }
    });
    ui.on_lyric_tick({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                lyric_tick(&ui);
            }
        }
    });
    ui.on_lyric_seek({
        let weak = weak.clone();
        move |t| {
            let Some(ui) = weak.upgrade() else { return };
            let off = with_state(|st| st.lyr_offsets.get(&ui.get_now().key.to_string()).copied().unwrap_or(0.0));
            seek_to(&ui, (t - off).max(0.0) as f64);
        }
    });
    // B13A: Söz satırını düz metin kopyala
    ui.on_lyric_copy_line({
        let weak = weak.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else { return };
            match share::copy(lyrics::strip_dir_mark(&text)) {
                Ok(()) => toast(&ui, &tr!("Satır kopyalandı")),
                Err(e) => toast(&ui, &tr!("Panoya kopyalanamadı: {}", e)),
            }
        }
    });
    // B13A: Alıntı kartını 1080×1350 görsel olarak panoya kopyala
    // B13A: Alıntı kartı. Önizleme, kopyalama ve kayıt aynı PNG'yi kullanır (önizleme = çıktı).
    ui.on_quote_render({
        let weak = weak.clone();
        move |lines| {
            let Some(ui) = weak.upgrade() else { return };
            let seq = QUOTE_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            let Some(job) = QuoteJob::from_ui(&ui, &lines) else { return };
            let weak2 = weak.clone();
            thread::spawn(move || {
                let img = job.render();
                if QUOTE_GEN.load(std::sync::atomic::Ordering::SeqCst) != seq {
                    return;
                }
                let (w, h) = img.dimensions();
                let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(img.as_raw(), w, h);
                let _ = weak2.upgrade_in_event_loop(move |ui| {
                    if QUOTE_GEN.load(std::sync::atomic::Ordering::SeqCst) == seq {
                        ui.set_quote_preview(slint::Image::from_rgba8(buf));
                        ui.set_quote_preview_ok(true);
                    }
                });
            });
        }
    });
    ui.on_quote_copy_image({
        let weak = weak.clone();
        move |lines| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(job) = QuoteJob::from_ui(&ui, &lines) else { return };
            let weak2 = weak.clone();
            thread::spawn(move || {
                let img = job.render();
                let (w, h) = img.dimensions();
                let res = share::copy_image(w as usize, h as usize, img.into_raw());
                let _ = weak2.upgrade_in_event_loop(move |ui| match res {
                    Ok(()) => toast(&ui, &tr!("Alıntı kartı panoya kopyalandı")),
                    Err(e) => toast(&ui, &tr!("Görsel kopyalanamadı: {}", e)),
                });
            });
        }
    });
    // B13A: Alıntı kartını 1080×1350 PNG olarak doğrudan Resimler/Vynz'e kaydet
    ui.on_quote_save_image({
        let weak = weak.clone();
        move |lines| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(job) = QuoteJob::from_ui(&ui, &lines) else { return };
            let weak2 = weak.clone();
            thread::spawn(move || {
                let dir = quote_card::default_save_dir();
                let _ = std::fs::create_dir_all(&dir);
                // Dosya seçici bazı masaüstlerinde klasörü yok sayıp çalışma dizininde açılıyordu;
                // sormadan kaydedilir, aynı ad varsa " (2)" eklenir.
                let path = quote_card::unique_path(&dir, &quote_card::default_filename(&job.artist, &job.title));
                let img = job.render();
                let res = quote_card::save_png(&img, &path);
                let _ = weak2.upgrade_in_event_loop(move |ui| match res {
                    Ok(()) => toast_open_dir(&ui, &tr!("Alıntı kartı kaydedildi"), dir),
                    Err(e) => toast(&ui, &tr!("Kaydedilemedi: {}", e)),
                });
            });
        }
    });
    ui.on_lyrics_style_changed({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            apply_settings(&ui);
            // Boyut ya da çeviri değişince satırlar yeniden kurulsun
            render_lyrics(&ui);
        }
    });
    ui.on_lyric_shift({
        let weak = weak.clone();
        move |d| {
            let Some(ui) = weak.upgrade() else { return };
            let key = ui.get_now().key.to_string();
            let off = with_state(|st| {
                let o = st.lyr_offsets.entry(key).or_insert(0.0);
                *o = ((*o + d) * 10.0).round() / 10.0;
                let v = *o;
                st.lyr_line = None;
                st.lyr_spoken = usize::MAX;
                // Şarkıya özel ayar kalıcı olsun (UI iş parçacığını bloklamadan atomik yaz).
                st.lyr_offsets.retain(|_, x| x.abs() > 0.01);
                save_offsets_async(&st.lyr_offsets);
                v
            });
            ui.set_lyric_offset(off);
            update_lyrics(&ui, ui.get_position());
        }
    });
    ui.on_start_import({
        let weak = weak.clone();
        move |url| {
            if let Some(ui) = weak.upgrade() {
                start_import(&ui, url.trim().to_string());
            }
        }
    });
    ui.on_pick_file({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                pick_file(&ui);
            }
        }
    });
    ui.on_import_file_list({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(l) = with_state(|st| st.file_lists.get(i as usize).cloned()) {
                match_file_list(&ui, l);
            }
        }
    });
    ui.on_import_change({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                import_change(&ui, i as usize);
            }
        }
    });
    ui.on_import_save({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                import_save(&ui);
            }
        }
    });
    ui.on_open_playlist({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                open_playlist(&ui, i as usize);
            }
        }
    });
    ui.on_play_playlist({
        let weak = weak.clone();
        move |j| {
            let Some(ui) = weak.upgrade() else { return };
            let (list, real_i) = with_state(|st| {
                let row = j.max(0) as usize;
                let real = st.pl_visible.get(row).copied().unwrap_or(row);
                let list = st.current_pl.and_then(|i| st.playlists.get(i)).map(|p| p.tracks.clone());
                (list, real)
            });
            if let Some(list) = list {
                if !list.is_empty() {
                    let idx = real_i.min(list.len() - 1);
                    if j >= 0 && tap_current(&ui, list.get(idx)) {
                        return;
                    }
                    play_list(&ui, list, idx, "playlist");
                }
            }
        }
    });
    ui.on_rename_playlist({
        let weak = weak.clone();
        move |i, name| {
            if let Some(ui) = weak.upgrade() {
                rename_playlist(&ui, i as usize, name.to_string());
            }
        }
    });
    ui.on_shuffle_playlist({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shuffle_playlist(&ui);
            }
        }
    });
    ui.on_move_playlist_track({
        let weak = weak.clone();
        move |i, d| {
            if let Some(ui) = weak.upgrade() {
                move_playlist_track(&ui, i as usize, d);
            }
        }
    });
    ui.on_remove_from_playlist({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                remove_from_playlist(&ui, i as usize);
            }
        }
    });
    ui.on_filter_playlist({
        let weak = weak.clone();
        move |q| {
            if let Some(ui) = weak.upgrade() {
                filter_soon(&ui, q.to_string(), filter_playlist);
            }
        }
    });
    ui.on_filter_list({
        let weak = weak.clone();
        move |q| {
            if let Some(ui) = weak.upgrade() {
                filter_soon(&ui, q.to_string(), filter_list);
            }
        }
    });
    ui.on_import_remove({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                import_remove(&ui, i as usize);
            }
        }
    });
    ui.on_pick_playlist_image({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                pick_playlist_image(&ui, i as usize);
            }
        }
    });
    ui.on_clear_playlist_image({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                clear_playlist_image(&ui, i as usize);
            }
        }
    });
    ui.on_undo({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                apply_undo(&ui);
            }
        }
    });
    ui.on_import_clear({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                import_clear(&ui);
            }
        }
    });
    ui.on_delete_playlist({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                delete_playlist(&ui, i as usize);
            }
        }
    });
    ui.on_playlist_name_error(|name, except| {
        let ex = if except >= 0 { Some(except as usize) } else { None };
        playlist_name_error(name.as_str(), ex).into()
    });
    ui.on_create_playlist({
        let weak = weak.clone();
        move |name| {
            if let Some(ui) = weak.upgrade() {
                create_new_playlist(&ui, name.to_string());
            }
        }
    });
    ui.on_create_playlist_with_track({
        let weak = weak.clone();
        move |name| {
            if let Some(ui) = weak.upgrade() {
                create_playlist_with_track(&ui, name.to_string());
            }
        }
    });
    ui.on_add_to_playlist({
        let weak = weak.clone();
        move |pl_idx| {
            if let Some(ui) = weak.upgrade() {
                add_menu_track_to_playlist(&ui, pl_idx as usize);
            }
        }
    });
    ui.on_play_downloads({
        let weak = weak.clone();
        move |i, shuffle| {
            let Some(ui) = weak.upgrade() else { return };
            let (mut list, row) = with_state(|st| (st.dl_list.clone(), st.dl_visible.get(i.max(0) as usize).copied().unwrap_or(0)));
            if list.is_empty() {
                return;
            }
            let mut start = if i < 0 { 0 } else { row };
            if i >= 0 && !shuffle && tap_current(&ui, list.get(start)) {
                return;
            }
            if shuffle {
                let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
                for k in (1..list.len()).rev() {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    list.swap(k, (seed as usize) % (k + 1));
                }
                start = 0;
            }
            play_list(&ui, list, start, "downloads");
        }
    });
    ui.global::<Dl>().on_state(|key, _| dl_state(&key));
    ui.global::<Dl>().on_view(|view, _, _| view_dl_state(&view));
    ui.on_cancel_download({
        let weak = weak.clone();
        move |key| {
            if let Some(ui) = weak.upgrade() {
                cancel_download(&ui, &key);
            }
        }
    });
    ui.on_download_view({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let view = ui.get_view().to_string();
            let tracks = with_state(|st| match view.as_str() {
                "liked" => st.history.likes.clone(),
                "playlist" => st.current_pl.and_then(|p| st.playlists.get(p)).map(|p| p.tracks.clone()).unwrap_or_default(),
                _ => Vec::new(),
            });
            if !tracks.is_empty() {
                download_tracks(&ui, tracks);
            }
        }
    });
    ui.on_history_open({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                refresh_history(&ui);
            }
        }
    });
    ui.on_play_history({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            // Ekranda görünen liste (sayfa açıkken yeni dinleme eklense de sıra kaymasın)
            let list = HISTORY_LIST.with(|h| h.borrow().clone());
            if !list.is_empty() {
                let idx = (i.max(0) as usize).min(list.len() - 1);
                if tap_current(&ui, list.get(idx)) {
                    return;
                }
                play_list(&ui, list, idx, "history");
            }
        }
    });
    ui.on_play_liked({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let (list, row) = with_state(|st| {
                let row = st.liked_visible.get(i.max(0) as usize).copied().unwrap_or(0);
                (st.history.likes.clone(), if i < 0 { 0 } else { row })
            });
            if !list.is_empty() {
                if i >= 0 && tap_current(&ui, list.get(row)) {
                    return;
                }
                play_list(&ui, list, row, "liked");
            }
        }
    });
    ui.on_coll_open_artist({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some((name, id)) = with_state(|st| st.coll_artist.clone()) {
                if id.is_empty() {
                    open_artist_by_name(&ui, &name, "");
                } else {
                    open_artist(&ui, Card { kind: "artist".into(), key: id, title: name, sub: String::new(), thumb: String::new() });
                }
            }
        }
    });
    ui.on_shuffle_collection({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut list = with_state(|st| st.coll.as_ref().map(|(_, t)| t.clone()).unwrap_or_default());
            if list.len() < 2 {
                return;
            }
            let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
            for i in (1..list.len()).rev() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                list.swap(i, (seed as usize) % (i + 1));
            }
            play_list(&ui, list, 0, "collection");
        }
    });
    ui.on_download_collection({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let tracks = with_state(|st| st.coll.as_ref().map(|(_, t)| t.clone()).unwrap_or_default());
            if !tracks.is_empty() {
                download_tracks(&ui, tracks);
            }
        }
    });
    ui.on_shuffle_liked({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut list = with_state(|st| st.history.likes.clone());
            if list.is_empty() {
                return;
            }
            let n = list.len();
            let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
            for i in (1..n).rev() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let j = (seed as usize) % (i + 1);
                list.swap(i, j);
            }
            play_list(&ui, list, 0, "liked");
        }
    });
    ui.on_open_logs(|| {
        let dir = paths::data_dir().join("logs");
        let _ = std::fs::create_dir_all(&dir);
        let _ = open::that_detached(dir);
    });
    if yt_cookie_ready() {
        let weak = weak.clone();
        let res = resolver.clone();
        thread::spawn(move || {
            migrate_cookie_to_vault();
            if let Ok(mut d) = res.request_sync(serde_json::json!({"op": "yt_cookie_status"}), Prio::Maybe) {
                // Kasadaki çerez kaybolduysa (kasa sıfırlandı vb.) yarım bağlantı bırakma.
                let external = d.get("external").and_then(serde_json::Value::as_bool).unwrap_or(false);
                // Yalnız "kasada kesin yok" ise; kilitli kasa bağlantıyı silmez (dinleme o oturumda TV yoluna düşer).
                let lost = external && matches!(secrets::lookup(YT_COOKIE_SECRET), Ok(None));
                if lost {
                    let _ = res.request_sync(serde_json::json!({"op": "yt_cookie_clear"}), Prio::Maybe);
                    d = serde_json::json!({"connected": false});
                }
                let connected = d.get("connected").and_then(serde_json::Value::as_bool).unwrap_or(false);
                res.set_auth(if connected { age_auth() } else { None });
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    apply_cookie_status(&ui, &d);
                    if lost {
                        toast(&ui, &tr!("YTM geçmişi çerezi sistem kasasında bulunamadı; Ayarlar'dan yeniden bağla"));
                    }
                });
            }
        });
    }
    // YouTube Music OAuth durumu (açılışta arka planda kontrol et). Önce kasa ısıtılır (Y14):
    // ilk kasa erişimi kilit açma penceresi bekletebilir, ana iş parçacığında yapılmaz.
    if yt_oauth_ready() {
        ui.set_yt_connected(true);
    }
    {
        let weak = weak.clone();
        let res = resolver.clone();
        thread::spawn(move || {
            // Isıtma başta başladı; burada bitmesini bekle (bu iş parçacığında sorun değil).
            if secrets::usable() {
                let _ = secrets::get(resolve::OAUTH_SECRET);
            }
            if !yt_oauth_ready() {
                return;
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_yt_connected(true));
            if let Ok(d) = res.request_sync(serde_json::json!({"op": "yt_oauth_status"}), Prio::Soon) {
                let connected = d.get("connected").and_then(serde_json::Value::as_bool).unwrap_or(false);
                let account = d.get("account").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_yt_connected(connected);
                    ui.set_yt_account(account.into());
                    // Bağlı ama zevk hiç harmanlanmadıysa (v0.5.0'daki hatalar) şimdi harmanla.
                    if connected {
                        blend_ytm_algorithm(&ui, false);
                    }
                });
            }
        });
    }
    let yt_oauth_abort = Arc::new(AtomicBool::new(false));
    ui.on_yt_oauth_start({
        let weak = weak.clone();
        let abort = yt_oauth_abort.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            abort.store(false, Ordering::Relaxed);
            ui.set_yt_oauth_busy(true);
            let res = with_state(|st| st.resolver.clone());
            let w = weak.clone();
            let ab = abort.clone();
            thread::spawn(move || {
                match res.request_sync(serde_json::json!({"op": "yt_oauth_start"}), Prio::Now) {
                    Ok(d) => {
                        let device_code = d.get("device_code").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        let user_code = d.get("user_code").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        let url = d.get("verification_url").and_then(serde_json::Value::as_str).unwrap_or("https://www.google.com/device").to_string();
                        let interval = d.get("interval").and_then(serde_json::Value::as_u64).unwrap_or(5).clamp(3, 15);
                        let expires = d.get("expires_in").and_then(serde_json::Value::as_u64).unwrap_or(600).min(1800);
                        let _ = share::copy(&user_code);
                        let _ = open::that_detached(&url);
                        let code_ui = user_code.clone();
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_yt_oauth_busy(false);
                            ui.set_yt_oauth_code(code_ui.into());
                            toast(&ui, &tr!("Kod panoya kopyalandı, tarayıcıda onayla"));
                        });
                        let deadline = std::time::Instant::now() + Duration::from_secs(expires);
                        while std::time::Instant::now() < deadline {
                            thread::sleep(Duration::from_secs(interval));
                            if ab.load(Ordering::Relaxed) {
                                return;
                            }
                            match res.request_sync(serde_json::json!({"op": "yt_oauth_poll", "device_code": device_code}), Prio::Soon) {
                                Ok(p) => match p.get("status").and_then(serde_json::Value::as_str) {
                                    Some("ok") => {
                                        let account = p.get("account").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                                        let _ = w.upgrade_in_event_loop(move |ui| {
                                            ui.set_yt_oauth_code("".into());
                                            ui.set_yt_connected(true);
                                            ui.set_yt_account(account.into());
                                            toast(&ui, &tr!("YouTube Music hesabı bağlandı"));
                                            blend_ytm_algorithm(&ui, false);
                                        });
                                        return;
                                    }
                                    Some("pending") => continue,
                                    _ => {
                                        let err = p.get("error").and_then(serde_json::Value::as_str).unwrap_or("iptal edildi").to_string();
                                        let _ = w.upgrade_in_event_loop(move |ui| {
                                            ui.set_yt_oauth_code("".into());
                                            toast(&ui, &tr!("YouTube girişi tamamlanamadı: {}", err));
                                        });
                                        return;
                                    }
                                },
                                Err(_) => continue,
                            }
                        }
                        let _ = w.upgrade_in_event_loop(|ui| {
                            ui.set_yt_oauth_code("".into());
                            toast(&ui, &tr!("YouTube giriş süresi doldu"));
                        });
                    }
                    Err(e) => {
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_yt_oauth_busy(false);
                            toast(&ui, &tr!("YouTube OAuth başlatılamadı: {}", e));
                        });
                    }
                }
            });
        }
    });
    ui.on_yt_oauth_copy_code({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let code = ui.get_yt_oauth_code().to_string();
            if !code.is_empty() {
                copy_link(&ui, &code, &tr!("Kod kopyalandı: {}", code));
            }
        }
    });
    ui.on_yt_oauth_cancel({
        let weak = weak.clone();
        let abort = yt_oauth_abort.clone();
        move || {
            abort.store(true, Ordering::Relaxed);
            if let Some(ui) = weak.upgrade() {
                ui.set_yt_oauth_code("".into());
                ui.set_yt_oauth_busy(false);
            }
        }
    });
    ui.on_yt_oauth_disconnect({
        let weak = weak.clone();
        let abort = yt_oauth_abort.clone();
        move || {
            abort.store(true, Ordering::Relaxed);
            let res = with_state(|st| st.resolver.clone());
            let w = weak.clone();
            thread::spawn(move || {
                let _ = res.request_sync(serde_json::json!({"op": "yt_oauth_disconnect"}), Prio::Now);
                let _ = w.upgrade_in_event_loop(|ui| {
                    ui.set_yt_connected(false);
                    ui.set_yt_account("".into());
                    ui.set_yt_oauth_code("".into());
                    ui.set_yt_pl_open(false);
                    // Başka bir hesapla yeniden bağlanırsa onun zevki de harmanlansın.
                    with_state(|st| {
                        st.settings.yt_seed_count = 0;
                        st.settings.yt_seeds.clear();
                        let _ = st.settings.save();
                    });
                    ui.set_yt_seed_count(0);
                    refresh_taste_summary(&ui);
                    toast(&ui, &tr!("YouTube Music bağlantısı kesildi"));
                    let _ = std::fs::remove_file(home_cache());
                    load_home(&ui);
                });
            });
        }
    });
    ui.on_yt_cookie_browser({
        let weak = weak.clone();
        move |b| {
            if let Some(ui) = weak.upgrade() {
                yt_cookie_set(&ui, serde_json::json!({"op": "yt_cookie_set", "mode": "browser", "browser": b.as_str()}));
            }
        }
    });
    ui.set_yt_login_available(login_helper().is_some());
    ui.on_yt_cookie_login({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let Some(bin) = login_helper() else { return };
            if ui.get_yt_cookie_busy() {
                return;
            }
            ui.set_yt_cookie_busy(true);
            let w = weak.clone();
            thread::spawn(move || {
                let res = run_login_helper(&bin);
                let _ = w.upgrade_in_event_loop(move |ui| {
                    ui.set_yt_cookie_busy(false);
                    match res {
                        Ok(Some(cookie)) => {
                            yt_cookie_set(&ui, serde_json::json!({"op": "yt_cookie_set", "mode": "text", "text": cookie, "external": true, "via": "login"}));
                        }
                        Ok(None) => toast(&ui, &tr!("Giriş penceresi kapatıldı")),
                        Err(e) => toast(&ui, &tr!("Giriş penceresi açılamadı: {}", e)),
                    }
                });
            });
        }
    });
    ui.on_yt_cookie_paste({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            match share::paste() {
                Ok(text) if !text.trim().is_empty() => {
                    yt_cookie_set(&ui, serde_json::json!({"op": "yt_cookie_set", "mode": "text", "text": text, "external": true}));
                }
                _ => toast(&ui, &tr!("Panoda çerez yok")),
            }
        }
    });
    ui.on_yt_cookie_clear({
        let weak = weak.clone();
        move || {
            let res = with_state(|st| st.resolver.clone());
            let w = weak.clone();
            thread::spawn(move || {
                let _ = res.request_sync(serde_json::json!({"op": "yt_cookie_clear"}), Prio::Now);
                secrets::delete(YT_COOKIE_SECRET);
                res.set_auth(None);
                let _ = w.upgrade_in_event_loop(|ui| {
                    apply_cookie_status(&ui, &serde_json::json!({"connected": false}));
                    toast(&ui, &tr!("Çerez oturumu kaldırıldı; dinlemeler yeniden YouTube geçmişine gider"));
                });
            });
        }
    });
    ui.on_yt_blend_algorithm({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toast(&ui, &tr!("YouTube Music zevkin çekiliyor…"));
                blend_ytm_algorithm(&ui, true);
            }
        }
    });
    ui.on_yt_fetch_playlists({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_yt_pl_open(true);
            ui.set_yt_pl_loading(true);
            ui.set_yt_pl_items(ModelRc::new(VecModel::from(Vec::<YtLibPlaylist>::new())));
            task_show(&ui, &tr!("YouTube Music listelerin alınıyor"), "", 0, 0);
            let res = with_state(|st| st.resolver.clone());
            let w = weak.clone();
            thread::spawn(move || {
                match res.request_sync(serde_json::json!({"op": "yt_library_playlists"}), Prio::Now) {
                    Ok(d) => {
                        let items: Vec<YtLibPlaylist> = d
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|x| {
                                        let id = x.get("id")?.as_str()?.to_string();
                                        let title = x.get("title").and_then(serde_json::Value::as_str).unwrap_or("Liste").to_string();
                                        let count = x.get("count").and_then(serde_json::Value::as_i64).unwrap_or(0) as i32;
                                        Some(YtLibPlaylist { id: id.into(), title: title.into(), count, selected: true })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            task_end(&ui);
                            ui.set_yt_pl_loading(false);
                            ui.set_yt_pl_items(ModelRc::new(VecModel::from(items)));
                        });
                    }
                    Err(e) => {
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            task_end(&ui);
                            ui.set_yt_pl_loading(false);
                            toast(&ui, &tr!("Listeler alınamadı: {}", e));
                        });
                    }
                }
            });
        }
    });
    ui.on_yt_toggle_playlist({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let m = ui.get_yt_pl_items();
            let idx = i as usize;
            if let Some(mut it) = m.row_data(idx) {
                it.selected = !it.selected;
                m.set_row_data(idx, it);
            }
        }
    });
    ui.on_yt_import_selected({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if ui.get_task_active() {
                toast(&ui, &tr!("Bir aktarım zaten sürüyor"));
                return;
            }
            let m = ui.get_yt_pl_items();
            let picked: Vec<(String, String, i32)> = (0..m.row_count())
                .filter_map(|i| m.row_data(i))
                .filter(|x| x.selected)
                .map(|x| (x.id.to_string(), x.title.to_string(), x.count.max(0)))
                .collect();
            if picked.is_empty() {
                toast(&ui, &tr!("Aktarılacak liste seçmedin"));
                return;
            }
            ui.set_yt_pl_open(false);
            let lists_total = picked.len();
            let songs_total: i32 = picked.iter().map(|p| p.2).sum();
            task_show(&ui, &tr!("YouTube Music listeleri aktarılıyor"), &picked[0].1, 0, songs_total);
            let res = with_state(|st| st.resolver.clone());
            let w = weak.clone();
            thread::spawn(move || {
                let mut added: Vec<library::Playlist> = Vec::new();
                let mut likes: Option<library::Playlist> = None;
                let mut done = 0i32;
                for (n, (pid, fallback_title, count)) in picked.into_iter().enumerate() {
                    {
                        let title = fallback_title.clone();
                        let _ = w.upgrade_in_event_loop(move |ui| {
                            ui.set_task_detail(tr!("{} · {}/{} liste", title, n + 1, lists_total).into());
                        });
                    }
                    // Sayfa sayfa: ilerleme her ~100 şarkıda bir ilerler.
                    let list_start = done;
                    let Ok(mut d) = res.request_sync(serde_json::json!({"op": "yt_playlist_tracks", "id": pid, "paged": true}), Prio::Soon) else {
                        done = list_start + count;
                        let _ = w.upgrade_in_event_loop(move |ui| ui.set_task_done(done));
                        continue;
                    };
                    let mut all_tracks: Vec<serde_json::Value> = d.get("tracks").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
                    let mut next = d.get("next").and_then(serde_json::Value::as_str).map(str::to_string);
                    let mut pages = 1;
                    loop {
                        done = list_start + if count > 0 { (all_tracks.len() as i32).min(count) } else { 0 };
                        let _ = w.upgrade_in_event_loop(move |ui| ui.set_task_done(done));
                        let Some(c) = next.take() else { break };
                        if pages >= 200 {
                            break;
                        }
                        match res.request_sync(serde_json::json!({"op": "yt_playlist_tracks", "id": pid, "paged": true, "cont": c}), Prio::Soon) {
                            Ok(p) => {
                                all_tracks.extend(p.get("tracks").and_then(serde_json::Value::as_array).cloned().unwrap_or_default());
                                next = p.get("next").and_then(serde_json::Value::as_str).map(str::to_string);
                                pages += 1;
                            }
                            Err(_) => break,
                        }
                    }
                    // Sunucu listeyi saydığından az döndürebilir; çubuk listenin sonuna tamamlanır.
                    done = list_start + count;
                    let _ = w.upgrade_in_event_loop(move |ui| ui.set_task_done(done));
                    if let Some(o) = d.as_object_mut() {
                        o.insert("tracks".into(), serde_json::Value::Array(all_tracks));
                    }
                    let title = d
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&fallback_title)
                        .to_string();
                    let thumb = d.get("thumb").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                    let tracks: Vec<TrackInfo> = d
                        .get("tracks")
                        .and_then(serde_json::Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|t| {
                                    let id = t.get("id")?.as_str()?.to_string();
                                    let t_title = t.get("title").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                                    let artist = t.get("artist").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                                    let album = t.get("album").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                                    let duration = t.get("duration").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
                                    let t_thumb = t
                                        .get("thumb")
                                        .and_then(serde_json::Value::as_str)
                                        .map(sources::ytm::big_thumb)
                                        .unwrap_or_default();
                                    Some(TrackInfo { source: Source::Ytm, id, title: t_title, artist, album, duration, thumb: t_thumb, url: None })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut seen_ids = HashSet::new();
                    let tracks: Vec<TrackInfo> = tracks.into_iter().filter(|t| seen_ids.insert(t.id.clone())).collect();
                    if tracks.is_empty() {
                        continue;
                    }
                    let origin = format!("https://music.youtube.com/playlist?list={pid}");
                    // Beğenilenler listesi: Beğendiklerim ile birleştirme kullanıcıya sorulur.
                    if pid == "LM" {
                        likes = Some(library::Playlist { name: tr!("Beğendiğim şarkılar (YouTube)"), origin, tracks, image: String::new(), hidden: false });
                        continue;
                    }
                    let image = if !thumb.is_empty() {
                        art::import_playlist_cover_url(&sources::ytm::big_thumb(&thumb)).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    added.push(library::Playlist { name: title, origin, tracks, image, hidden: true });
                }
                let _ = w.upgrade_in_event_loop(move |ui| {
                    task_end(&ui);
                    let count = added.len();
                    let (new_n, updated_n) = with_state(|st| upsert_playlists(st, added));
                    if count > 0 {
                        refresh_playlists(&ui);
                    }
                    let had_likes = likes.is_some();
                    let liked_n = likes.map(|l| merge_yt_likes(&ui, l)).unwrap_or(0);
                    if count == 0 && had_likes && liked_n == 0 {
                        toast(&ui, &tr!("YouTube beğenilerin zaten Beğendiklerim'deydi"));
                    } else if count == 0 && liked_n > 0 {
                        toast(&ui, &tr!("YouTube beğenilerinden {} şarkı Beğendiklerim'e eklendi", liked_n));
                    } else if count > 0 && liked_n > 0 {
                        toast_library(&ui, &tr!("{} liste Kitaplık'a eklendi, {} beğeni Beğendiklerim'e katıldı", new_n + updated_n, liked_n));
                    } else if count == 0 {
                        toast(&ui, &tr!("Hiçbir liste aktarılamadı"));
                    } else if updated_n > 0 {
                        toast_library(&ui, &tr!("{} liste Kitaplık'a eklendi, {} liste güncellendi", new_n, updated_n));
                    } else {
                        toast_library(&ui, &tr!("{} YouTube listesi Kitaplık'a eklendi", new_n));
                    }
                });
            });
        }
    });
    ui.on_pl_move({
        let weak = weak.clone();
        move |from, to| {
            if let Some(ui) = weak.upgrade() {
                if from >= 0 && to >= 0 {
                    move_playlist(&ui, from as usize, to as usize);
                }
            }
        }
    });
    ui.on_pl_toggle_hidden({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let changed = with_state(|st| {
                let p = st.playlists.get_mut(i as usize)?;
                p.hidden = !p.hidden;
                let h = p.hidden;
                let _ = library::save(&st.playlists);
                Some(h)
            });
            if changed.is_some() {
                refresh_playlists_ui_only(&ui);
            }
        }
    });
    // Vynz Bulut Hesabı (Discord / Google Login) & Yerel Yedekleme
    if let Some(acc) = sync::load_account() {
        ui.set_sync_logged_in(true);
        ui.set_sync_label(acc.display_label().into());
        let w = weak.clone();
        let tok = acc.token.clone();
        thread::spawn(move || {
            if let Ok(status) = sync::check_me(&tok) {
                let _ = w.upgrade_in_event_loop(move |ui| {
                    with_state(|st| st.sync_status = Some(status.clone()));
                    apply_sync_quota_ui(&ui, &status);
                });
            }
        });
    }
    // Anonim günlük sayım yalnız gerçek kurulumlardan: geliştirme derlemeleri (test kopyaları dahil),
    // depodaki target/ altından çalışan derlemeler ve VYNZ_NO_PING=1 ile açılanlar saymaz.
    let counted = !cfg!(debug_assertions) && !updater::is_dev_build() && std::env::var_os("VYNZ_NO_PING").is_none();
    sync::ping_once_daily(ui.get_anon_ping() && counted);
    ui.on_sync_login({
        let weak = weak.clone();
        move |provider| {
            let nonce = match sync::begin_login() {
                Ok(n) => n,
                Err(e) => {
                    if let Some(ui) = weak.upgrade() {
                        toast(&ui, &e);
                    }
                    return;
                }
            };
            let _ = open::that_detached(sync::login_url(provider.as_str(), &nonce));
            if let Some(ui) = weak.upgrade() {
                toast(&ui, &tr!("Tarayıcıda giriş ekranı açıldı; onaylayınca Vynz'e döneceksin"));
            }
        }
    });
    ui.on_sync_push({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                cloud_sync(&ui, SyncMode::Manual);
            }
        }
    });
    ui.on_sync_pull({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                cloud_sync(&ui, SyncMode::Restore);
            }
        }
    });
    ui.on_sync_logout({
        let weak = weak.clone();
        move || {
            let tok = sync::load_account().map(|a| a.token);
            sync::clear_account();
            with_state(|st| st.sync_status = None);
            if let Some(t) = tok {
                thread::spawn(move || sync::logout(&t));
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_sync_logged_in(false);
                ui.set_sync_label("".into());
                ui.set_sync_quota_note("".into());
                toast(&ui, &tr!("Bulut hesabından çıkıldı (yerel verilerin korundu)"));
            }
        }
    });
    ui.on_sync_delete({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let Some(acc) = sync::load_account() else { return };
            ui.set_sync_busy(true);
            let w = weak.clone();
            thread::spawn(move || {
                let res = sync::delete_account(&acc.token);
                let _ = w.upgrade_in_event_loop(move |ui| {
                    ui.set_sync_busy(false);
                    match res {
                        Ok(()) => {
                            with_state(|st| st.sync_status = None);
                            ui.set_sync_logged_in(false);
                            ui.set_sync_label("".into());
                            ui.set_sync_quota_note("".into());
                            toast(&ui, &tr!("Bulut hesabın ve yedeğin silindi (yerel verilerin korundu)"));
                        }
                        Err(e) => toast(&ui, &e),
                    }
                });
            });
        }
    });
    ui.on_backup_export({
        let weak = weak.clone();
        move || {
            let w = weak.clone();
            thread::spawn(move || {
                let Some(path) = rfd::FileDialog::new()
                    .set_title(tr!("Vynz yedeğini kaydet"))
                    .set_file_name("vynz-yedek.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
                else {
                    return;
                };
                let res = sync::export_to_file(&path);
                let _ = w.upgrade_in_event_loop(move |ui| match res {
                    Ok(bytes) => toast(&ui, &tr!("Yerel yedek kaydedildi ({})", human_bytes(bytes as u64))),
                    Err(e) => toast(&ui, &e),
                });
            });
        }
    });
    ui.on_backup_import({
        let weak = weak.clone();
        move || {
            let w = weak.clone();
            thread::spawn(move || {
                let Some(path) = rfd::FileDialog::new()
                    .set_title(tr!("Vynz yedeğini seç"))
                    .add_filter("JSON", &["json"])
                    .pick_file()
                else {
                    return;
                };
                let res = sync::import_from_file(&path);
                let _ = w.upgrade_in_event_loop(move |ui| match res {
                    Ok(sum) => reload_after_restore_ui(&ui, sum),
                    Err(e) => toast(&ui, &e),
                });
            });
        }
    });
    ui.on_update_runtime({
        let weak = weak.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_runtime_updating(true);
            let w = weak.clone();
            runtime::update_now(move |res| {
                let status = runtime::status_text();
                let _ = w.upgrade_in_event_loop(move |ui| {
                    ui.set_runtime_updating(false);
                    ui.set_runtime_status(status.into());
                    match res {
                        Ok(msg) => toast(&ui, &msg),
                        Err(e) => toast(&ui, &tr!("Güncelleme hatası: {}", e)),
                    }
                });
            });
        }
    });
    ui.on_open_tastes({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                open_tastes(&ui);
            }
        }
    });
    ui.on_reset_recs({
        let weak = weak.clone();
        move |with_history| {
            if let Some(ui) = weak.upgrade() {
                reset_recs(&ui, with_history);
            }
        }
    });
    ui.on_taste_toggle_genre({
        let weak = weak.clone();
        move |gid| {
            if let Some(ui) = weak.upgrade() {
                taste_toggle_genre(&ui, gid.to_string());
            }
        }
    });
    ui.on_taste_block_genre({
        let weak = weak.clone();
        move |gid| {
            if let Some(ui) = weak.upgrade() {
                taste_block_genre(&ui, gid.to_string());
            }
        }
    });
    ui.on_taste_toggle_sample({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                taste_toggle_sample(&ui, i as usize);
            }
        }
    });
    ui.on_taste_preview_sample({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                taste_preview_sample(&ui, i as usize);
            }
        }
    });
    ui.on_taste_save({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                taste_save(&ui);
                maybe_show_welcome_login(&ui);
            }
        }
    });
    // Zevkler/Görünüm hangi düğmeyle kapanırsa kapansın, sıradaki ilk açılış penceresi gelsin.
    ui.on_tastes_closed({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                maybe_show_welcome_login(&ui);
            }
        }
    });
    ui.on_taste_skip({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                taste_skip(&ui);
                maybe_show_welcome_login(&ui);
            }
        }
    });
    ui.on_unhide_artist({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let home_data = with_state(|st| {
                if let Some(a) = st.history.disliked_artists.get(i as usize).cloned() {
                    st.history.undislike_artist(&a);
                }
                (!st.home.personal.is_empty() || !st.home.external.is_empty()).then(|| st.home.clone())
            });
            refresh_hidden(&ui);
            if let Some(d) = home_data {
                show_home(&ui, d);
            }
            toast(&ui, &tr!("Sanatçı engeli kaldırıldı"));
        }
    });
    ui.on_unhide_track({
        let weak = weak.clone();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let home_data = with_state(|st| {
                if let Some(t) = st.history.disliked_tracks.get(i as usize).cloned() {
                    st.history.undislike_track(&t.key());
                }
                (!st.home.personal.is_empty() || !st.home.external.is_empty()).then(|| st.home.clone())
            });
            refresh_hidden(&ui);
            if let Some(d) = home_data {
                show_home(&ui, d);
            }
            toast(&ui, &tr!("Şarkı engeli kaldırıldı"));
        }
    });

    // Test: VYNZ_SCROLL=piksel ile açılıştan birkaç saniye sonra sayfayı kaydır.
    let scroll_timer = Timer::default();
    if let Some(px) = std::env::var("VYNZ_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
        let weak = weak.clone();
        scroll_timer.start(TimerMode::SingleShot, Duration::from_secs(6), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_scroll_request(px);
            }
        });
    }

    with_state(|st| {
        let weak = weak.clone();
        st.watchdog.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(ui) = weak.upgrade() {
                watchdog_check(&ui);
            }
        });
    });

    let force_quit = Arc::new(AtomicBool::new(false));
    // VYNZ_FAKE_WINDOWS=1: Windows başlık çubuğu düzenini Linux'ta görmek için (yalnız test)
    ui.set_is_windows(cfg!(target_os = "windows") || std::env::var_os("VYNZ_FAKE_WINDOWS").is_some());

    let _tray_guard = {
        let weak = weak.clone();
        let fq = force_quit.clone();
        tray::Tray::start(move |act| {
            let weak = weak.clone();
            let fq = fq.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak.upgrade() else { return };
                match act {
                    tray::TrayAct::Show => show_from_tray(&ui),
                    tray::TrayAct::PlayPause => on_mpris(&ui, mpris::Act::PlayPause),
                    tray::TrayAct::Next => on_mpris(&ui, mpris::Act::Next),
                    tray::TrayAct::Quit => {
                        fq.store(true, Ordering::Relaxed);
                        let _ = slint::quit_event_loop();
                    }
                }
            });
        })
    };
    // Tepsi yoksa (Linux'ta tepsi sunmayan panel) çarpı uygulamayı kapatır; yoksa gizli
    // pencereye dönüş yolu kalmaz.
    let tray_ok = _tray_guard.is_some();

    ui.on_win_drag({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                ui.window().with_winit_window(|w| {
                    // Tam ekranda pencere taşınmaz (üst çubuktan tutup sürükleme).
                    if w.fullscreen().is_none() {
                        let _ = w.drag_window();
                    }
                });
            }
        }
    });
    ui.on_win_minimize({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                ui.window().with_winit_window(|w| w.set_minimized(true));
            }
        }
    });
    // Ortam zemini görselleri (bir kez)
    ui.set_fx_disc(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &ambience::disc_rgba(),
        ambience::DISC,
        ambience::DISC,
    )));
    ui.set_fx_grain(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &ambience::grain_rgba(),
        ambience::GRAIN,
        ambience::GRAIN,
    )));
    ui.set_fx_dither(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &ambience::dither_rgba(),
        ambience::GRAIN,
        ambience::GRAIN,
    )));
    ui.set_can_react(cfg!(any(target_os = "linux", target_os = "windows")));
    if std::env::var_os("VYNZ_SLEEP_TEST").is_some() {
        ui.set_sleep_unit(1);
    }
    ui.on_sleep_fire({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                sleep_fire(&ui);
            }
        }
    });
    ui.on_viz_check({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                update_viz(&ui);
            }
        }
    });
    ui.on_amb_check({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                update_amb_timer(&ui);
            }
        }
    });
    ui.on_mini_open({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                mini_open(&ui);
            }
        }
    });
    ui.on_toggle_fullscreen({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::winit::window::Fullscreen;
                use slint::winit_030::WinitWindowAccessor;
                let mut now = false;
                let mut delayed = false;
                ui.window().with_winit_window(|w| {
                    now = w.fullscreen().is_none();
                    if now {
                        // Windows: ekranı kaplamış pencere doğrudan tam ekrana alınınca görev
                        // çubuğunun altında kalıyor. Önce normal boyuta dön, sonra tam ekran.
                        if cfg!(target_os = "windows") && w.is_maximized() {
                            FS_WAS_MAX.with(|c| c.set(true));
                            w.set_maximized(false);
                            delayed = true;
                        } else {
                            w.set_fullscreen(Some(Fullscreen::Borderless(None)));
                        }
                    } else {
                        w.set_fullscreen(None);
                        if FS_WAS_MAX.with(|c| c.replace(false)) {
                            w.set_maximized(true);
                        }
                    }
                });
                if delayed {
                    FS_PENDING.with(|c| c.set(true));
                    let weak = ui.as_weak();
                    Timer::single_shot(Duration::from_millis(80), move || {
                        FS_PENDING.with(|c| c.set(false));
                        if let Some(ui) = weak.upgrade() {
                            ui.window().with_winit_window(|w| w.set_fullscreen(Some(Fullscreen::Borderless(None))));
                        }
                    });
                }
                ui.set_fullscreen(now);
            }
        }
    });
    ui.on_sync_fullscreen({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                if FS_PENDING.with(|c| c.get()) {
                    return;
                }
                let mut fs = ui.get_fullscreen();
                ui.window().with_winit_window(|w| fs = w.fullscreen().is_some());
                if fs != ui.get_fullscreen() {
                    ui.set_fullscreen(fs);
                    // Tam ekrandan başka yoldan çıkıldıysa önceki "ekranı kapla" durumuna dön.
                    if !fs && FS_WAS_MAX.with(|c| c.replace(false)) {
                        ui.window().with_winit_window(|w| w.set_maximized(true));
                    }
                }
            }
        }
    });
    ui.on_win_maximize({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                ui.window().with_winit_window(|w| {
                    if w.fullscreen().is_none() {
                        w.set_maximized(!w.is_maximized());
                    }
                });
            }
        }
    });
    // Çerçevesiz pencere (Windows): kenar/köşe tutamacından sistemin kendi boyutlandırması.
    ui.on_win_resize({
        let weak = weak.clone();
        move |d| {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::winit::window::ResizeDirection as R;
                use slint::winit_030::WinitWindowAccessor;
                let dir = match d {
                    0 => R::North,
                    1 => R::South,
                    2 => R::West,
                    3 => R::East,
                    4 => R::NorthWest,
                    5 => R::NorthEast,
                    6 => R::SouthWest,
                    _ => R::SouthEast,
                };
                ui.window().with_winit_window(|w| {
                    if !w.is_maximized() {
                        let _ = w.drag_resize_window(dir);
                    }
                });
            }
        }
    });
    ui.on_win_close({
        let weak = weak.clone();
        let fq = force_quit.clone();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if tray_ok && ui.get_close_to_tray() {
                hide_to_tray(&ui);
            } else {
                fq.store(true, Ordering::Relaxed);
                let _ = slint::quit_event_loop();
            }
        }
    });
    ui.window().on_close_requested({
        let weak = weak.clone();
        let fq = force_quit.clone();
        move || {
            if tray_ok && !fq.load(Ordering::Relaxed) {
                if let Some(ui) = weak.upgrade() {
                    if ui.get_close_to_tray() {
                        hide_to_tray(&ui);
                        return slint::CloseRequestResponse::KeepWindowShown;
                    }
                }
            }
            // Olay döngüsü pencereler kapanınca kendiliğinden bitmiyor (tepsi/mini için);
            // gerçek kapanışta açıkça bitir.
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        }
    });

    #[cfg(target_os = "windows")]
    let _win_frame_timer = {
        let t = Timer::default();
        let weak = weak.clone();
        t.start(TimerMode::SingleShot, Duration::from_millis(120), move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                use slint::winit_030::WinitWindowAccessor;
                use windows::Win32::Foundation::HWND;
                use windows::Win32::Graphics::Dwm::{
                    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                };
                ui.window().with_winit_window(|w| {
                    w.set_decorations(false);
                    if let Ok(handle) = w.window_handle() {
                        if let RawWindowHandle::Win32(h) = handle.as_raw() {
                            let hwnd = HWND(h.hwnd.get() as *mut std::ffi::c_void);
                            let dark: u32 = 1;
                            let round: i32 = DWMWCP_ROUND.0;
                            unsafe {
                                let _ = DwmSetWindowAttribute(
                                    hwnd,
                                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                                    (&dark as *const u32).cast(),
                                    std::mem::size_of::<u32>() as u32,
                                );
                                let _ = DwmSetWindowAttribute(
                                    hwnd,
                                    DWMWA_WINDOW_CORNER_PREFERENCE,
                                    (&round as *const i32).cast(),
                                    std::mem::size_of::<i32>() as u32,
                                );
                            }
                        }
                    }
                });
            }
        });
        t
    };

    restore_session(&ui);
    // SIGTERM/SIGINT (kapanış, oturum sonu, kill): döngüden düzgün çık ki oturum kaydedilsin.
    let _ = ctrlc::set_handler(|| {
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    });
    refresh_usage(&ui);
    load_home(&ui);
    if std::env::var_os("VYNZ_UPDATED").is_some() {
        toast(&ui, &tr!("Vynz {} sürümüne güncellendi", updater::current()));
        if updater::resume_after_update() && ui.get_has_now() && !ui.get_playing() {
            ui.invoke_toggle_play();
        }
    }
    if ui.get_auto_update() && !updater::is_dev_build() {
        // Açılışı yavaşlatmasın: biraz sonra, arka planda.
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_secs(3), move || {
            if let Some(ui) = weak.upgrade() {
                check_update(&ui, false);
            }
        });
    }
    // Paylaşım bağlantısıyla ilk açılışta zevk seçimi şarkının önünü kapatmasın; sonraki açılışta gelir.
    if shared.is_none() && with_state(|st| !st.settings.tastes_done && st.history.is_empty()) {
        open_welcome(&ui);
    }
    ui.set_news_version(CUR_VERSION.into());
    ui.set_news_rows(ModelRc::new(VecModel::from(parse_news(notes()))));
    if std::env::var("VYNZ_SHOW_NEWS").is_ok_and(|v| v == "1") {
        ui.set_news_open(true);
    } else if std::env::var("VYNZ_SHOW_TOUR").is_ok_and(|v| v == "1") {
        if let Some((title, sub, cards)) = parse_tour(tour_text()) {
            ui.set_tour_title(title.into());
            ui.set_tour_sub(sub.into());
            ui.set_tour_cards(ModelRc::new(VecModel::from(cards)));
            ui.set_tour_open(true);
        }
    } else {
        let show_news = with_state(|st| {
            let last = st.settings.last_seen_version.as_str();
            if last.is_empty() {
                if st.settings.tastes_done || !st.history.is_empty() {
                    true
                } else {
                    st.settings.last_seen_version = CUR_VERSION.into();
                    let _ = st.settings.save();
                    false
                }
            } else {
                last != CUR_VERSION
            }
        });
        if show_news && !ui.get_tastes_open() && !ui.get_welcome_open() {
            let last = with_state(|st| st.settings.last_seen_version.clone());
            match parse_tour(tour_text()).filter(|_| is_feature_update(&last, CUR_VERSION)) {
                Some((title, sub, cards)) => {
                    ui.set_tour_title(title.into());
                    ui.set_tour_sub(sub.into());
                    ui.set_tour_cards(ModelRc::new(VecModel::from(cards)));
                    ui.set_tour_step(0);
                    ui.set_tour_open(true);
                }
                None => ui.set_news_open(true),
            }
        }
    }
    if shared.is_none() {
        maybe_show_welcome_login(&ui);
    }
    update_amb_timer(&ui);
    if let Some((t, n)) = shared {
        // Pencere ve çözücü hazır olsun; oturum geri yüklemesinin üstüne yazılır (geri alınabilir).
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(300), move || {
            if let Some(ui) = weak.upgrade() {
                open_shared(&ui, t);
                if let Some(n) = n {
                    share::confirm_opened(n);
                }
            }
        });
    }
    // Son pencere boyutunu açılışta geri yükle; boyutlandırma sonrası 500 ms bekleyip
    // hemen diske yaz (görev yöneticisinden kapatma / çökme durumunda da korunur).
    let (saved_w, saved_h, saved_max) = with_state(|st| (st.settings.win_w, st.settings.win_h, st.settings.win_maximized));
    if saved_w >= 640 && saved_h >= 480 {
        ui.window().set_size(slint::LogicalSize::new(
            saved_w.clamp(640, 7680) as f32,
            saved_h.clamp(480, 4320) as f32,
        ));
    }
    // Son konum (yalnız konum bildiren platformlarda: Windows, X11). Ekran dışına düşmesin diye
    // açıldıktan sonra monitörlerle karşılaştırılır.
    let saved_pos = with_state(|st| st.settings.win_pos);
    if let Some([x, y]) = saved_pos {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    let _win_save_timer = {
        use slint::winit_030::winit::event::WindowEvent;
        use slint::winit_030::{EventResult, WinitWindowAccessor};
        let timer = std::rc::Rc::new(Timer::default());
        let t_ev = timer.clone();
        let weak = ui.as_weak();
        let started = std::time::Instant::now();
        ui.window().on_winit_window_event(move |_w, ev| {
            // Görev çubuğundan/tepsiden geri gelen pencere kapalı bir monitörde kalmasın
            // (Windows: Win+P ile ikinci ekran kapatılmış ama kablosu takılı).
            if matches!(ev, WindowEvent::Focused(true)) {
                let weak = weak.clone();
                Timer::single_shot(Duration::from_millis(60), move || {
                    if let Some(ui) = weak.upgrade() {
                        ensure_on_screen(&ui);
                    }
                });
            }
            if matches!(ev, WindowEvent::Resized(_) | WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. })
                && started.elapsed() >= Duration::from_millis(450)
            {
                let weak = weak.clone();
                t_ev.start(TimerMode::SingleShot, Duration::from_millis(500), move || {
                    if let Some(ui) = weak.upgrade() {
                        capture_window_geometry(&ui);
                    }
                });
            }
            EventResult::Propagate
        });
        timer
    };
    if saved_max {
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(160), move || {
            if let Some(ui) = weak.upgrade() {
                use slint::winit_030::WinitWindowAccessor;
                ui.window().with_winit_window(|w| w.set_maximized(true));
            }
        });
    }
    // Tepsideyken ya da mini açıkken ana pencere gizli: son pencere kapanınca döngü bitmesin.
    ui.show()?;
    if saved_pos.is_some() {
        ensure_on_screen(&ui);
    }
    let _prefs_timer = {
        let t = Timer::default();
        let weak = weak.clone();
        t.start(TimerMode::Repeated, Duration::from_secs(2), move || {
            if let Some(ui) = weak.upgrade() {
                save_prefs(&ui);
            }
        });
        t
    };
    // Bulut eşitlemesi: açılıştan 15 sn sonra, sonra 20 dakikada bir (giriş yapılmışsa).
    // Telefondaki beğeniler, listeler ve dinlemeler böylece kendiliğinden gelir.
    let _sync_first = {
        let t = Timer::default();
        let weak = weak.clone();
        t.start(TimerMode::SingleShot, Duration::from_secs(15), move || {
            if let Some(ui) = weak.upgrade() {
                cloud_sync(&ui, SyncMode::Auto);
            }
        });
        t
    };
    let _sync_timer = {
        let t = Timer::default();
        let weak = weak.clone();
        t.start(TimerMode::Repeated, Duration::from_secs(20 * 60), move || {
            if let Some(ui) = weak.upgrade() {
                cloud_sync(&ui, SyncMode::Auto);
            }
        });
        t
    };
    // Döngü hatayla bitse bile aşağıdaki kayıtlar yapılsın.
    if let Err(e) = slint::run_event_loop_until_quit() {
        eprintln!("olay döngüsü hatayla bitti: {e}");
    }
    // Mini açıksa kapanışta kapat
    if let Some((w, _t, _m)) = MINI.with(|m| m.borrow_mut().take()) {
        let _ = w.hide();
    }
    winaccent::shutdown(); // bring back the user's own Windows colors
    save_session(&ui);
    // Ses düzeyi bir dahaki açılışta aynı gelsin.
    with_state(|st| {
        st.settings.volume = ui.get_volume();
        if let Err(e) = st.settings.save() {
            eprintln!("ayarlar kaydedilemedi: {e}");
        }
    });
    with_state(|st| st.viz = None);
    start_listen(None); // son dinlemeyi kaydet
    resolver.shutdown();
    if updater::RESTART.load(Ordering::Relaxed) {
        updater::relaunch();
    }
    Ok(())
}

#[cfg(test)]
mod queue_tests {
    use super::moved_index;

    #[test]
    fn moving_keeps_current_track() {
        // kuyruk: a b C d e (çalan 2)
        assert_eq!(moved_index(2, 2, 4), 4); // çalanı sona taşı
        assert_eq!(moved_index(2, 0, 3), 1); // a, C'nin arkasına
        assert_eq!(moved_index(2, 4, 0), 3); // e başa
        assert_eq!(moved_index(2, 3, 4), 2); // çalandan sonrası kendi arasında
        assert_eq!(moved_index(2, 0, 1), 2);
        assert_eq!(moved_index(2, 1, 2), 1);
    }
}

#[cfg(test)]
mod news_tests {
    use super::parse_news;

    #[test]
    fn parses_release_notes() {
        let md = "\
Vynz 0.3.0: yeni `görünüm` ve **hız** iyileştirmeleri.

## Yeni
- **Sıvı kapak:** Arka planda `akışkan` renkler.
- **Beğendiklerim** sabit durur.
- Düz madde metni.

## Düzeltmeler
- Küçük **bir** hata giderildi.
";
        let rows = parse_news(md);
        assert_eq!(rows.len(), 7);

        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].title.as_str(), "");
        assert_eq!(rows[0].text.as_str(), "Vynz 0.3.0: yeni görünüm ve hız iyileştirmeleri.");

        assert_eq!(rows[1].kind, 1);
        assert_eq!(rows[1].title.as_str(), "YENİ");
        assert_eq!(rows[1].text.as_str(), "");

        assert_eq!(rows[2].kind, 2);
        assert_eq!(rows[2].title.as_str(), "Sıvı kapak");
        assert_eq!(rows[2].text.as_str(), "Arka planda akışkan renkler.");

        assert_eq!(rows[3].kind, 2);
        assert_eq!(rows[3].title.as_str(), "");
        assert_eq!(rows[3].text.as_str(), "Beğendiklerim sabit durur.");

        assert_eq!(rows[4].kind, 2);
        assert_eq!(rows[4].title.as_str(), "");
        assert_eq!(rows[4].text.as_str(), "Düz madde metni.");

        assert_eq!(rows[5].kind, 1);
        assert_eq!(rows[5].title.as_str(), "DÜZELTMELER");

        assert_eq!(rows[6].kind, 2);
        assert_eq!(rows[6].title.as_str(), "");
        assert_eq!(rows[6].text.as_str(), "Küçük bir hata giderildi.");
    }
}

#[cfg(test)]
mod home_tests {
    use super::{interleave_shelves, Section};

    fn sec(t: &str, style: i32) -> Section {
        Section { title: t.into(), items: Vec::new(), cards: Vec::new(), style, ..Default::default() }
    }

    #[test]
    fn same_look_shelves_are_split() {
        let mut v = vec![sec("hızlı", 1), sec("özel", 5), sec("ytm", 7), sec("çünkü", 7), sec("listeler", 2), sec("benzer", 0)];
        interleave_shelves(&mut v);
        let t: Vec<&str> = v.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(t, ["hızlı", "özel", "ytm", "listeler", "çünkü", "benzer"]);
    }
}

#[cfg(test)]
mod history_page_tests {
    use super::history_bucket;

    #[test]
    fn day_buckets() {
        let off = 3 * 3600; // TR
        let now = 1_765_000_000; // yerel öğleden sonra
        assert_eq!(history_bucket(now - 60, now, off), 0);
        assert_eq!(history_bucket(now - 86400, now, off), 1);
        assert_eq!(history_bucket(now - 3 * 86400, now, off), 2);
        assert_eq!(history_bucket(now - 10 * 86400, now, off), 3);
        assert_eq!(history_bucket(now - 40 * 86400, now, off), 4);
        assert_eq!(history_bucket(now + 30, now, off), 0); // saat kayması
    }
}

#[cfg(test)]
mod art_window_tests {
    use super::row_window;

    #[test]
    fn window_bounds_and_scroll() {
        assert_eq!(row_window(0.0, 800.0, 240.0, 56.0, 0, 10, 18), 0..0);
        // Başlangıç: 0..10 görünür + 18 alt tampon = 0..28 (1000 şarkıda yalnız ~28 satır)
        let w0 = row_window(0.0, 800.0, 240.0, 56.0, 1000, 10, 18);
        assert_eq!(w0.start, 0);
        assert!(w0.end <= 32 && w0.end >= 25);
        // Ortaya kaydırınca üstteki eski satırlar pencereden çıkar
        let w1 = row_window(5600.0, 800.0, 240.0, 56.0, 1000, 10, 18);
        assert!(w1.start > 70 && w1.end < 140);
        // Sona kaydırınca len'i aşmaz
        let w2 = row_window(99999.0, 800.0, 240.0, 56.0, 100, 10, 18);
        assert_eq!(w2, 100..100);
    }
}

#[cfg(test)]
mod net_error_tests {
    use super::friendly_error;

    #[test]
    fn raw_connection_errors_become_short() {
        let py = "Öneriler alınamadı: YouTube Music: HTTPSConnectionPool(host='music.youtube.com', port=443): Max retries exceeded with url: / (Caused by NewConnectionError)";
        assert_eq!(friendly_error(py, "bağlantı yok"), "Öneriler alınamadı: bağlantı yok");
        assert_eq!(friendly_error("io: Network is unreachable (os error 101)", "bağlantı yok"), "io: bağlantı yok");
        assert_eq!(friendly_error("Network is unreachable", "bağlantı yok"), "bağlantı yok");
        // Bağlantıyla ilgisi olmayan bildirimler aynen kalır
        assert_eq!(friendly_error("Çalınamadı: video özel", "bağlantı yok"), "Çalınamadı: video özel");
    }
}

#[cfg(test)]
mod blur_peak_tests {
    use super::blur_peak;

    #[test]
    fn follows_perceived_brightness() {
        let flat = |c: [u8; 3]| [c[0], c[1], c[2], 255].repeat(400);
        assert_eq!(blur_peak(&[]), 0.0);
        assert!((blur_peak(&flat([128, 128, 128])) - 0.502).abs() < 0.01);
        // Aynı kanal değerinde sarı kırmızıdan çok daha parlak
        assert!(blur_peak(&flat([230, 210, 40])) > 0.75);
        assert!(blur_peak(&flat([200, 0, 20])) < 0.45);
        // Tek tük parlak nokta bütün zemini karartmaz
        let mut dark = flat([20, 20, 20]);
        dark[..40].fill(255);
        assert!(blur_peak(&dark) < 0.1);
    }
}

#[cfg(test)]
mod dl_tests {
    use super::list_dl_state;

    #[test]
    fn liste_indirme_durumu() {
        assert_eq!(list_dl_state([].into_iter()), 0.0);
        assert_eq!(list_dl_state([3.0, 0.0].into_iter()), 0.0, "biri inmemiş, süren yok");
        assert_eq!(list_dl_state([3.0, 3.0].into_iter()), 3.0);
        assert_eq!(list_dl_state([3.0, 1.0, 1.0, 1.0].into_iter()), 1.25);
        assert_eq!(list_dl_state([1.0].into_iter()), 1.0, "sırada");
    }
}

#[cfg(test)]
mod tour_tests {
    use super::*;

    #[test]
    fn only_minor_and_major_updates_get_the_tour() {
        assert!(is_feature_update("0.6.0", "0.7.0"));
        assert!(is_feature_update("0.6.3", "0.7.0"));
        assert!(is_feature_update("0.9.2", "1.0.0"));
        assert!(!is_feature_update("0.7.0", "0.7.1"));
        assert!(!is_feature_update("v0.7.0", "0.7.0"));
        assert!(!is_feature_update("0.7.0-beta.1", "0.7.0"));
        // Kaydı olmayan ya da bozuk eski sürüm: güncelleme sayılır.
        assert!(is_feature_update("", "0.7.0"));
        assert!(is_feature_update("x", "0.7.0"));
    }

    #[test]
    fn tour_file_parses_cards_and_rejects_empty() {
        let md = "# Vynz 0.7\nAlt yazı.\n\n- search | Yeni **arama** | Metin | ayraçlı\n- bozuk satır\n";
        let (title, sub, cards) = parse_tour(md).unwrap();
        assert_eq!((title.as_str(), sub.as_str()), ("Vynz 0.7", "Alt yazı."));
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title.as_str(), "Yeni arama");
        assert_eq!(cards[0].text.as_str(), "Metin | ayraçlı");
        assert!(parse_tour("").is_none());
        assert!(parse_tour("# Başlık\nyalnız alt yazı").is_none());
        // Gömülü dosyalar geçerli olmalı.
        assert!(parse_tour(TOUR_TR).is_some() && parse_tour(TOUR_EN).is_some());
    }
}
