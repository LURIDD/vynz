//! YouTube Music InnerTube istemcisi (WEB_REMIX). resolver.py'deki ytmusicapi çağrılarının
//! Rust karşılığı: aynı uçlar (search, browse, next), aynı alanlar.
//!
//! Ayrıştırma ağdan ayrı tutulur (`parse_*` işlevleri yalnız JSON alır), böylece kaydedilmiş
//! yanıtlarla ağsız test edilebilir.

use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

use crate::model::{Card, Feed, Page, Section, Source, TopResult, TrackInfo};
use crate::source::{MusicSource, Result};

const BASE: &str = "https://music.youtube.com/youtubei/v1/";
const ORIGIN: &str = "https://music.youtube.com";
const CLIENT_NAME: &str = "WEB_REMIX";
/// Masaüstündeki ytweb.rs ile aynı sürüm; ikisi birlikte güncellenir.
const CLIENT_VERSION: &str = "1.20261118.01.00";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
/// ytmusicapi `filter="songs"` arama parametresi.
const PARAMS_SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
/// ytmusicapi `filter="albums"`, `"artists"`, `"community_playlists"` arama parametreleri.
const PARAMS_ALBUMS: &str = "EgWKAQIYAWoMEA4QChADEAQQCRAF";
const PARAMS_ARTISTS: &str = "EgWKAQIgAWoMEA4QChADEAQQCRAF";
const PARAMS_PLAYLISTS: &str = "EgeKAQQoAEABagwQDhAKEAMQBBAJEAU%3D";
/// ytmusicapi `get_watch_playlist(radio=True)` parametresi.
const PARAMS_RADIO: &str = "wAEB";
/// Kapak boyu (piksel); arama sonucu 60/120 px gelir, büyütülmüş adres istenir.
const THUMB_SIZE: u32 = 544;
/// Çalma listesinden en çok bu kadar parça alınır (devam istekleriyle).
const PLAYLIST_LIMIT: usize = 300;
/// YouTube Music beğenileri Beğendiklerim'e katılırken okunacak en çok şarkı.
const LIKED_LIMIT: usize = 5000;
/// Sanatçı sayfasındaki "en çok dinlenenler" listesinden alınan parça sayısı.
const ARTIST_TRACKS: usize = 50;

pub struct Client {
    agent: ureq::Agent,
    hl: String,
    gl: String,
    /// İlk yanıttaki visitorData. Devam belirteçleri ziyaretçiye bağlı: aynı kimlik
    /// gönderilmezse sunucu devam yerine ilk sayfayı yeniden verir.
    visitor: Mutex<Option<String>>,
    /// Kullanıcının YouTube Music oturum çerezi (`Cookie` başlığı); yoksa istekler anonim.
    cookie: Mutex<Option<String>>,
}

/// Çerezdeki `__Secure-3PAPISID` (yoksa `SAPISID`) değeri.
fn sapisid(cookie: &str) -> Option<&str> {
    let pairs = || cookie.split(';').filter_map(|p| p.trim().split_once('='));
    pairs().find(|(k, _)| *k == "__Secure-3PAPISID").or_else(|| pairs().find(|(k, _)| *k == "SAPISID")).map(|(_, v)| v)
}

/// `Authorization: SAPISIDHASH <ts>_<sha1("<ts> <sapisid> <origin>")>` (ytmusicapi get_authorization).
fn sapisid_hash(sapisid: &str, now: u64) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(format!("{now} {sapisid} {ORIGIN}"));
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("SAPISIDHASH {now}_{hex}")
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Client {
    /// `hl` arayüz dili (ör. "tr"), `gl` ülke (ör. "TR").
    pub fn new(hl: &str, gl: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .build()
            .into();
        Self { agent, hl: hl.to_string(), gl: gl.to_string(), visitor: Mutex::new(None), cookie: Mutex::new(None) }
    }

    /// Oturum çerezini bağlar ya da (`None`) çıkarır. Ana sayfa ve öneriler hesaba göre gelir.
    /// Çerezde `__Secure-3PAPISID`/`SAPISID` yoksa reddedilir.
    pub fn set_cookie(&self, cookie: Option<String>) -> Result<()> {
        let cookie = cookie.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        if let Some(c) = &cookie {
            if sapisid(c).is_none() {
                return Err("çerezde oturum yok (SAPISID bulunamadı)".into());
            }
        }
        *self.cookie.lock().unwrap() = cookie;
        // Ziyaretçi kimliği oturuma bağlı: değişince yenisi alınır.
        *self.visitor.lock().unwrap() = None;
        Ok(())
    }

    pub fn signed_in(&self) -> bool {
        self.cookie.lock().unwrap().is_some()
    }

    fn with_auth<B>(&self, mut req: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        if let Some(c) = self.cookie.lock().unwrap().as_deref() {
            if let Some(sid) = sapisid(c) {
                req = req
                    .header("Cookie", c)
                    .header("Authorization", &sapisid_hash(sid, unix_now()))
                    .header("X-Goog-AuthUser", "0")
                    .header("X-Origin", ORIGIN);
            }
        }
        req
    }

    /// Oturumdaki hesabın adı (ytmusicapi get_account_info).
    pub fn account_name(&self) -> Result<String> {
        let v = self.post("account/account_menu", "", json!({}))?;
        let h = &v["actions"][0]["openPopupAction"]["popup"]["multiPageMenuRenderer"]["header"]["activeAccountHeaderRenderer"];
        h["accountName"]["runs"][0]["text"]
            .as_str()
            .or_else(|| h["channelHandle"]["runs"][0]["text"].as_str())
            .map(str::to_string)
            .ok_or_else(|| "oturum geçersiz: hesap bilgisi gelmedi".into())
    }

    /// Dinlemeyi hesabın YouTube Music geçmişine yazar (ytmusicapi get_song + add_history_item).
    pub fn add_history(&self, video_id: &str) -> Result<()> {
        if !self.signed_in() {
            return Err("oturum yok".into());
        }
        let days = unix_now() / 86400;
        let v = self.post(
            "player",
            "",
            json!({
                "playbackContext": { "contentPlaybackContext": { "signatureTimestamp": days - 1 } },
                "video_id": video_id,
            }),
        )?;
        let base = v["playbackTracking"]["videostatsPlaybackUrl"]["baseUrl"]
            .as_str()
            .ok_or("dinleme adresi gelmedi")?;
        const CPNA: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
        // Rastgele 16 karakterlik oynatma kimliği; zaman ve kimlikten türetilir.
        let mut seed = unix_now() ^ (std::process::id() as u64) << 32 ^ video_id.bytes().fold(0u64, |a, b| a.rotate_left(5) ^ b as u64);
        let cpn: String = (0..16)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                CPNA[(seed & 63) as usize] as char
            })
            .collect();
        let url = format!("{base}&ver=2&c={CLIENT_NAME}&cpn={cpn}");
        let req = self.agent.get(&url).header("User-Agent", UA).header("Origin", ORIGIN);
        let resp = self.with_auth(req).call().map_err(|e| format!("ağ: {e}"))?;
        let status = resp.status().as_u16();
        if (200..300).contains(&status) { Ok(()) } else { Err(format!("HTTP {status}")) }
    }

    /// Hesapta şarkıyı beğenir ya da beğeniyi kaldırır.
    pub fn rate(&self, video_id: &str, like: bool) -> Result<()> {
        let ep = if like { "like/like" } else { "like/removelike" };
        self.post(ep, "", json!({ "target": { "videoId": video_id } })).map(|_| ())
    }

    /// `query` adrese eklenir (ör. "&ctoken=..."), boş olabilir.
    fn post(&self, endpoint: &str, query: &str, mut body: Value) -> Result<Value> {
        body["context"] = json!({
            "client": {
                "clientName": CLIENT_NAME,
                "clientVersion": CLIENT_VERSION,
                "hl": self.hl,
                "gl": self.gl,
            }
        });
        let url = format!("{BASE}{endpoint}?prettyPrint=false{query}");
        let mut req = self
            .agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("User-Agent", UA)
            .header("Origin", ORIGIN)
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", CLIENT_VERSION);
        req = self.with_auth(req);
        let visitor = self.visitor.lock().unwrap().clone();
        if let Some(v) = &visitor {
            req = req.header("X-Goog-Visitor-Id", v);
        }
        let mut resp = req.send(body.to_string()).map_err(|e| format!("ağ: {e}"))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .with_config()
            .limit(16 << 20)
            .read_to_string()
            .map_err(|e| format!("okuma: {e}"))?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("json: {e}"))?;
        if visitor.is_none() {
            if let Some(vd) = v["responseContext"]["visitorData"].as_str() {
                *self.visitor.lock().unwrap() = Some(vd.to_string());
            }
        }
        Ok(v)
    }

    fn browse(&self, id: &str) -> Result<Value> {
        self.post("browse", "", json!({ "browseId": id }))
    }

    /// Ana sayfanın ilk rafları.
    pub fn home(&self) -> Result<Feed> {
        Ok(parse_home(&self.browse("FEmusic_home")?))
    }

    /// Listeler sayfasındaki sıralı raflar (ülke `gl`, ör. "TR"): popüler sanatçılar gibi.
    pub fn charts(&self, country: &str) -> Result<Vec<Section>> {
        let v = self.post("browse", "", json!({ "browseId": "FEmusic_charts", "formData": { "selectedValues": [country] } }))?;
        Ok(parse_charts(&v))
    }

    /// Ana sayfanın devamı; `cont` önceki `Feed::cont`.
    pub fn home_more(&self, cont: &str) -> Result<Feed> {
        let q = format!("&ctoken={cont}&continuation={cont}&type=next");
        Ok(parse_home(&self.post("browse", &q, json!({ "browseId": "FEmusic_home" }))?))
    }

    /// Albüm (`MPRE...`).
    pub fn album(&self, id: &str) -> Result<Page> {
        Ok(parse_collection(&self.browse(id)?).0)
    }

    /// Çalma listesi (`VL` önekli ya da öneksiz kimlik).
    pub fn playlist(&self, id: &str) -> Result<Page> {
        self.playlist_upto(id, PLAYLIST_LIMIT)
    }

    /// Hesabın YouTube Music beğenileri (LM), tamamı. Çerez oturumu ister.
    pub fn liked_music(&self) -> Result<Vec<TrackInfo>> {
        Ok(self.playlist_upto("LM", LIKED_LIMIT)?.tracks)
    }

    fn playlist_upto(&self, id: &str, limit: usize) -> Result<Page> {
        let bid = if id.starts_with("VL") { id.to_string() } else { format!("VL{id}") };
        let (mut page, mut cont) = parse_collection(&self.browse(&bid)?);
        while let Some(tok) = cont.take() {
            if page.tracks.len() >= limit {
                break;
            }
            let (more, next) = parse_continuation_items(&self.post("browse", "", json!({ "continuation": tok }))?);
            if more.is_empty() {
                break;
            }
            page.tracks.extend(more);
            cont = next;
        }
        page.tracks.truncate(limit);
        Ok(page)
    }

    /// Sanatçı (`UC...`). Parçalar "en çok dinlenenler" listesinden gelir; liste açılamazsa
    /// sayfadaki ilk beş şarkı kalır.
    pub fn artist(&self, id: &str) -> Result<Page> {
        let (mut page, songs) = parse_artist(&self.browse(id)?);
        if let Some(pid) = songs {
            if let Ok(p) = self.playlist_upto(&pid, ARTIST_TRACKS) {
                if !p.tracks.is_empty() {
                    page.tracks = p.tracks;
                }
            }
        }
        for t in &mut page.tracks {
            if t.artist.is_empty() {
                t.artist = page.title.clone();
            }
        }
        Ok(page)
    }

    /// Parçadan başlayan radyo sırası; parçanın kendisi dahil edilmez.
    pub fn radio(&self, video_id: &str) -> Result<Vec<TrackInfo>> {
        let v = self.post(
            "next",
            "",
            json!({
                "enablePersistentPlaylistPanel": true,
                "isAudioOnly": true,
                "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
                "videoId": video_id,
                "playlistId": format!("RDAMVM{video_id}"),
                "params": PARAMS_RADIO,
            }),
        )?;
        Ok(parse_radio(&v).into_iter().filter(|t| t.id != video_id).collect())
    }

    /// Parçanın kendi kaydındaki sanatçı ve albüm kimlikleri (browseId). Adla aramanın aksine
    /// aynı adlı başka sanatçıya gitmez. `artist`: istenen sanatçı adı (birden çok sanatçıda seçim için).
    pub fn track_links(&self, video_id: &str, artist: &str) -> Result<(Option<String>, Option<String>)> {
        let v = self.post("next", "", json!({ "videoId": video_id, "isAudioOnly": true }))?;
        Ok(parse_track_links(&v, video_id, artist))
    }
}

/// `next` yanıtında `video_id` satırının sanatçı (istenen ada uyan, yoksa tek/ilk) ve albüm kimliği.
pub fn parse_track_links(v: &Value, video_id: &str, artist: &str) -> (Option<String>, Option<String>) {
    let panel = &v["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]["watchNextTabbedResultsRenderer"]["tabs"][0]
        ["tabRenderer"]["content"]["musicQueueRenderer"]["content"]["playlistPanelRenderer"];
    let want = crate::model::norm_artist(artist);
    for it in arr(&panel["contents"]) {
        let r = &it["playlistPanelVideoRenderer"];
        let r = if r.is_object() { r } else { &it["playlistPanelVideoWrapperRenderer"]["primaryRenderer"]["playlistPanelVideoRenderer"] };
        if r["videoId"].as_str() != Some(video_id) {
            continue;
        }
        let mut artists: Vec<(String, String)> = Vec::new();
        let mut album = None;
        for run in arr(&r["longBylineText"]["runs"]) {
            let b = &run["navigationEndpoint"]["browseEndpoint"];
            let Some(id) = b["browseId"].as_str() else { continue };
            match page_type_of(b) {
                "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => artists.push((run["text"].as_str().unwrap_or("").to_string(), id.to_string())),
                "MUSIC_PAGE_TYPE_ALBUM" => album = Some(id.to_string()),
                _ => {}
            }
        }
        let pick = artists
            .iter()
            .find(|(n, _)| crate::model::norm_artist(n) == want)
            .or_else(|| artists.iter().find(|(n, _)| { let n = crate::model::norm_artist(n); !want.is_empty() && (want.contains(&n) || n.contains(&want)) }))
            .or(artists.first())
            .map(|(_, id)| id.clone());
        return (pick, album);
    }
    (None, None)
}

impl Client {
    /// Aramadaki sanatçı, albüm ve çalma listesi kartları (en iyi sonuç önce).
    pub fn search_cards(&self, query: &str) -> Result<Vec<Card>> {
        Ok(parse_search_cards(&self.post("search", "", json!({ "query": query }))?))
    }

    /// Türe göre süzülmüş arama: "album", "artist" ya da "playlist" kartları.
    pub fn search_kind(&self, query: &str, kind: &str) -> Result<Vec<Card>> {
        let params = match kind {
            "album" => PARAMS_ALBUMS,
            "artist" => PARAMS_ARTISTS,
            "playlist" => PARAMS_PLAYLISTS,
            _ => return self.search_cards(query),
        };
        let v = self.post("search", "", json!({ "query": query, "params": params }))?;
        Ok(parse_search_cards(&v).into_iter().filter(|c| c.kind == kind).collect())
    }

    /// Yazarken arama önerileri (YouTube Music'in kendi tamamlaması).
    pub fn search_suggestions(&self, input: &str) -> Result<Vec<String>> {
        let v = self.post("music/get_search_suggestions", "", json!({ "input": input }))?;
        Ok(parse_suggestions(&v))
    }

    /// Tek istekte en iyi sonuç ve kartlar.
    pub fn search_top(&self, query: &str) -> Result<(Option<TopResult>, Vec<Card>)> {
        let v = self.post("search", "", json!({ "query": query }))?;
        Ok((parse_search_top(&v), parse_search_cards(&v)))
    }
}

impl MusicSource for Client {
    fn search_songs(&self, query: &str) -> Result<Vec<TrackInfo>> {
        let v = self.post("search", "", json!({ "query": query, "params": PARAMS_SONGS }))?;
        Ok(parse_search_songs(&v))
    }
}

// ---------------------------------------------------------------- ayrıştırma

/// `search` yanıtındaki şarkı rafından parçalar.
pub fn parse_search_songs(v: &Value) -> Vec<TrackInfo> {
    let mut out = Vec::new();
    for tab in arr(&v["contents"]["tabbedSearchResultsRenderer"]["tabs"]) {
        for sec in arr(&tab["tabRenderer"]["content"]["sectionListRenderer"]["contents"]) {
            out.extend(arr(&sec["musicShelfRenderer"]["contents"]).iter().filter_map(|it| list_item_track(&it["musicResponsiveListItemRenderer"])));
        }
    }
    out
}

/// `get_search_suggestions` yanıtındaki metin önerileri (ilk bölüm; sonraki bölümler hazır sonuç kartları).
pub fn parse_suggestions(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for sec in arr(&v["contents"]) {
        for it in arr(&sec["searchSuggestionsSectionRenderer"]["contents"]) {
            let r = if it["searchSuggestionRenderer"].is_object() { &it["searchSuggestionRenderer"] } else { &it["historySuggestionRenderer"] };
            let t = text(&r["suggestion"]);
            if !t.is_empty() && !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

/// Süzgeçsiz aramadan kartlar. Yeni düzende her sonuç kendi bölümünde (itemSectionRenderer),
/// eskisinde türlere göre raflarda (musicShelfRenderer); ikisi de taranır.
pub fn parse_search_cards(v: &Value) -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    let mut push = |c: Card| {
        if !out.iter().any(|x| x.kind == c.kind && x.key == c.key) {
            out.push(c);
        }
    };
    for tab in arr(&v["contents"]["tabbedSearchResultsRenderer"]["tabs"]) {
        for sec in arr(&tab["tabRenderer"]["content"]["sectionListRenderer"]["contents"]) {
            let top = &sec["musicCardShelfRenderer"];
            if top.is_object() {
                let run = &top["title"]["runs"][0];
                let thumb = best_thumb(&top["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
                if let Some(c) = browse_card(&run["navigationEndpoint"]["browseEndpoint"], text(&top["title"]), text(&top["subtitle"]), thumb) {
                    push(c);
                }
            }
            let items = if sec["itemSectionRenderer"].is_object() { &sec["itemSectionRenderer"]["contents"] } else { &sec["musicShelfRenderer"]["contents"] };
            for it in arr(items) {
                let r = &it["musicResponsiveListItemRenderer"];
                let Some(cols) = r["flexColumns"].as_array() else { continue };
                let col = |i: usize| cols.get(i).map(|c| join_text(&runs(c).iter().collect::<Vec<_>>())).unwrap_or_default();
                let thumb = best_thumb(&r["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
                if let Some(c) = browse_card(&r["navigationEndpoint"]["browseEndpoint"], col(0), col(1), thumb) {
                    push(c);
                }
            }
        }
    }
    out
}

/// Aramanın en iyi sonuç kartı (musicCardShelfRenderer): sanatçı/albüm/liste ya da şarkı/video.
pub fn parse_search_top(v: &Value) -> Option<TopResult> {
    for tab in arr(&v["contents"]["tabbedSearchResultsRenderer"]["tabs"]) {
        for sec in arr(&tab["tabRenderer"]["content"]["sectionListRenderer"]["contents"]) {
            let top = &sec["musicCardShelfRenderer"];
            if !top.is_object() {
                continue;
            }
            let run = &top["title"]["runs"][0];
            let thumb = best_thumb(&top["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
            let sub = groups(arr(&top["subtitle"]["runs"]));
            let label = sub.first().map(|g| join_text(g)).unwrap_or_default();
            if let Some(id) = run["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str() {
                let mut artist = String::new();
                let mut album = String::new();
                let mut duration = 0.0;
                for (i, g) in sub.iter().enumerate().skip(1) {
                    let t = join_text(g);
                    if g.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ALBUM") {
                        album = t;
                    } else if let Some(s) = clock_seconds(&t) {
                        duration = s as f32;
                    } else if artist.is_empty() && (i == 1 || g.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ARTIST")) {
                        artist = t;
                    }
                }
                let track = TrackInfo { source: Source::Ytm, id: id.into(), title: text(&top["title"]), artist, album, duration, thumb, url: None };
                return Some(TopResult { label, card: None, track: Some(track) });
            }
            let rest: Vec<String> = sub.iter().skip(1).map(|g| join_text(g)).collect();
            let card = browse_card(&run["navigationEndpoint"]["browseEndpoint"], text(&top["title"]), rest.join(" • "), thumb)?;
            return Some(TopResult { label, card: Some(card), track: None });
        }
    }
    None
}

/// Gezinme hedefinden kart; albüm, liste ya da sanatçı değilse `None`.
fn browse_card(b: &Value, title: String, sub: String, thumb: String) -> Option<Card> {
    let id = b["browseId"].as_str()?;
    let (kind, key) = match page_type_of(b) {
        "MUSIC_PAGE_TYPE_ALBUM" => ("album", id),
        "MUSIC_PAGE_TYPE_PLAYLIST" => ("playlist", id.strip_prefix("VL").unwrap_or(id)),
        "MUSIC_PAGE_TYPE_ARTIST" => ("artist", id),
        _ => return None,
    };
    Some(Card { kind: kind.into(), key: key.into(), title, sub, thumb })
}

/// Ana sayfa ya da devamı (`continuationContents.sectionListContinuation`).
pub fn parse_home(v: &Value) -> Feed {
    let first = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"];
    let list = if first.is_object() { first } else { &v["continuationContents"]["sectionListContinuation"] };
    Feed {
        sections: arr(&list["contents"])
            .iter()
            .filter_map(|s| carousel(&s["musicCarouselShelfRenderer"]))
            .filter_map(without_liked_music)
            .collect(),
        cont: list["continuations"][0]["nextContinuationData"]["continuation"].as_str().map(str::to_string),
    }
}

/// Listeler sayfasından yalnız sıralı raflar.
pub fn parse_charts(v: &Value) -> Vec<Section> {
    let list = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"];
    arr(&list["contents"]).iter().filter_map(|s| carousel(&s["musicCarouselShelfRenderer"])).filter(|s| s.ranked).collect()
}

/// Ana sayfada YouTube Music'in kendi beğeni listesi (LM, browseId VLLM) gösterilmez: Vynz'in
/// Beğendiklerim'i onun yerini tutar. Ada değil kimliğe bakılır (ad dile göre değişir).
/// Raf boşalırsa düşer.
fn without_liked_music(mut s: Section) -> Option<Section> {
    s.cards.retain(|c| !(c.kind == "playlist" && c.key == "LM"));
    if s.items.is_empty() && s.cards.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Albüm ya da çalma listesi sayfası; ikincisi sonraki parçaların devam belirteci.
pub fn parse_collection(v: &Value) -> (Page, Option<String>) {
    let two = &v["contents"]["twoColumnBrowseResultsRenderer"];
    let first = &two["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"][0];
    // Hesabın kendi listelerinde başlık düzenleme sarmalayıcısının içinde gelir.
    let h = match &first["musicEditablePlaylistDetailHeaderRenderer"]["header"]["musicResponsiveHeaderRenderer"] {
        Value::Null => &first["musicResponsiveHeaderRenderer"],
        x => x,
    };
    let title = text(&h["title"]);
    let mut owner = text(&h["straplineTextOne"]);
    if owner.is_empty() {
        // Topluluk listelerinde sahip, avatar yığınında yazar.
        owner = h["facepile"]["avatarStackViewModel"]["text"]["content"].as_str().unwrap_or("").to_string();
    }
    let thumb = best_thumb(&h["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
    let is_album = is_album_header(h);
    let sub = [owner.as_str(), &text(&h["subtitle"]), &text(&h["secondSubtitle"])]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" • ");

    let mut tracks = Vec::new();
    let mut sections = Vec::new();
    let mut cont = None;
    for sec in arr(&two["secondaryContents"]["sectionListRenderer"]["contents"]) {
        let shelf = if sec["musicShelfRenderer"].is_object() { &sec["musicShelfRenderer"] } else { &sec["musicPlaylistShelfRenderer"] };
        if shelf.is_object() {
            let (t, c) = list_items(arr(&shelf["contents"]));
            tracks.extend(t);
            cont = cont.or(c);
        } else if let Some(s) = carousel(&sec["musicCarouselShelfRenderer"]) {
            sections.push(s);
        }
    }
    for t in &mut tracks {
        if t.thumb.is_empty() {
            t.thumb = thumb.clone();
        }
        if is_album {
            if t.album.is_empty() {
                t.album = title.clone();
            }
            if t.artist.is_empty() {
                t.artist = owner.clone();
            }
        }
    }
    (Page { title, sub, thumb, tracks, sections }, cont)
}

/// Alt satır dile göre değişir ("Albüm • 1990", "Oynatma listesi • 2026"); bu yüzden albüm,
/// üst satırdaki sanatçı bağlantısından anlaşılır (listelerde yok ya da kullanıcı kanalı).
fn is_album_header(h: &Value) -> bool {
    arr(&h["straplineTextOne"]["runs"]).iter().any(|r| page_type(r) == "MUSIC_PAGE_TYPE_ARTIST")
}

/// Çalma listesi devamı (`onResponseReceivedActions[0].appendContinuationItemsAction`).
pub fn parse_continuation_items(v: &Value) -> (Vec<TrackInfo>, Option<String>) {
    list_items(arr(&v["onResponseReceivedActions"][0]["appendContinuationItemsAction"]["continuationItems"]))
}

/// Sanatçı sayfası; ikincisi "en çok dinlenenler" listesinin kimliği (`VL...`).
pub fn parse_artist(v: &Value) -> (Page, Option<String>) {
    let h = if v["header"]["musicImmersiveHeaderRenderer"].is_object() {
        &v["header"]["musicImmersiveHeaderRenderer"]
    } else {
        &v["header"]["musicVisualHeaderRenderer"]
    };
    let title = text(&h["title"]);
    let mut sub = text(&h["monthlyListenerCount"]);
    if sub.is_empty() {
        sub = text(&h["subscriptionButton"]["subscribeButtonRenderer"]["subscriberCountText"]);
    }
    // Afiş geniş (ör. 540x225): boyut eki değiştirilmez, en büyüğü alınır.
    let thumb = last_url(&h["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]).to_string();

    let mut tracks = Vec::new();
    let mut songs = None;
    let mut sections = Vec::new();
    for sec in arr(&v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"]) {
        let shelf = &sec["musicShelfRenderer"];
        if shelf.is_object() && tracks.is_empty() {
            tracks = list_items(arr(&shelf["contents"])).0;
            songs = shelf["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"]
                .as_str()
                .filter(|id| id.starts_with("VL"))
                .map(str::to_string);
        } else if let Some(s) = carousel(&sec["musicCarouselShelfRenderer"]) {
            sections.push(s);
        }
    }
    (Page { title, sub, thumb, tracks, sections }, songs)
}

/// `next` yanıtındaki sıra (radyo).
pub fn parse_radio(v: &Value) -> Vec<TrackInfo> {
    let panel = &v["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]["watchNextTabbedResultsRenderer"]["tabs"][0]
        ["tabRenderer"]["content"]["musicQueueRenderer"]["content"]["playlistPanelRenderer"];
    arr(&panel["contents"])
        .iter()
        .filter_map(|it| {
            let r = &it["playlistPanelVideoRenderer"];
            let r = if r.is_object() { r } else { &it["playlistPanelVideoWrapperRenderer"]["primaryRenderer"]["playlistPanelVideoRenderer"] };
            panel_track(r)
        })
        .collect()
}

fn panel_track(r: &Value) -> Option<TrackInfo> {
    let id = r["videoId"].as_str()?.to_string();
    let mut artist = String::new();
    let mut album = String::new();
    for (i, g) in groups(arr(&r["longBylineText"]["runs"])).iter().enumerate() {
        if g.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ALBUM") {
            album = join_text(g);
        } else if i == 0 {
            artist = join_text(g);
        }
    }
    Some(TrackInfo {
        source: Source::Ytm,
        id,
        title: text(&r["title"]),
        artist,
        album,
        duration: clock_seconds(&text(&r["lengthText"])).unwrap_or(0) as f32,
        thumb: best_thumb(&r["thumbnail"]["thumbnails"]),
        url: None,
    })
}

/// Yatay raf (musicCarouselShelfRenderer): şarkılar ya da kartlar. Boşsa `None`.
fn carousel(r: &Value) -> Option<Section> {
    if !r.is_object() {
        return None;
    }
    let title = text(&r["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"]);
    let mut items = Vec::new();
    let mut cards = Vec::new();
    let mut ranked = false;
    for it in arr(&r["contents"]) {
        let li = &it["musicResponsiveListItemRenderer"];
        ranked |= li["customIndexColumn"].is_object();
        if let Some(t) = list_item_track(li) {
            items.push(t);
        } else if li.is_object() {
            // Liste satırı biçiminde sanatçı/albüm/liste (ör. listelerdeki "Popüler sanatçılar").
            if let Some(cols) = li["flexColumns"].as_array() {
                let col = |i: usize| cols.get(i).map(|c| join_text(&runs(c).iter().collect::<Vec<_>>())).unwrap_or_default();
                let thumb = best_thumb(&li["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
                if let Some(c) = browse_card(&li["navigationEndpoint"]["browseEndpoint"], col(0), col(1), thumb) {
                    cards.push(c);
                }
            }
        } else {
            match two_row(&it["musicTwoRowItemRenderer"]) {
                Some(Item::Track(t)) => items.push(t),
                Some(Item::Card(c)) => cards.push(c),
                None => {}
            }
        }
    }
    if items.is_empty() && cards.is_empty() {
        return None;
    }
    // Karışık raflarda (nadir) kartlar öne alınır; arayüz ikisini de gösterir.
    let style = match () {
        _ if cards.is_empty() => 0,
        _ if cards.iter().all(|c| c.kind == "artist") => 3,
        _ => 2,
    };
    let rows = r["numItemsPerColumn"].as_str().and_then(|s| s.parse().ok()).or_else(|| r["numItemsPerColumn"].as_u64().map(|n| n as u32)).unwrap_or(0);
    Some(Section { title, items, cards, style, rows, ranked, fresh: Vec::new() })
}

enum Item {
    Track(TrackInfo),
    Card(Card),
}

/// Kare kart (musicTwoRowItemRenderer): şarkı/video ya da albüm/liste/sanatçı.
fn two_row(r: &Value) -> Option<Item> {
    if !r.is_object() {
        return None;
    }
    let title = text(&r["title"]);
    let sub_runs = arr(&r["subtitle"]["runs"]);
    let sub = join_text(&sub_runs.iter().collect::<Vec<_>>());
    let thumb = best_thumb(&r["thumbnailRenderer"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
    let ne = &r["navigationEndpoint"];
    if let Some(id) = ne["watchEndpoint"]["videoId"].as_str() {
        let artists: Vec<&str> = sub_runs.iter().filter(|x| page_type(x) == "MUSIC_PAGE_TYPE_ARTIST").filter_map(|x| x["text"].as_str()).collect();
        let artist = if artists.is_empty() {
            groups(sub_runs).first().map(|g| join_text(g)).unwrap_or_default()
        } else {
            artists.join(", ")
        };
        return Some(Item::Track(TrackInfo {
            source: Source::Ytm,
            id: id.to_string(),
            title,
            artist,
            album: String::new(),
            duration: 0.0,
            thumb,
            url: None,
        }));
    }
    browse_card(&ne["browseEndpoint"], title, sub, thumb).map(Item::Card)
}

/// Liste satırları ve (varsa) sondaki devam belirteci.
fn list_items(items: &[Value]) -> (Vec<TrackInfo>, Option<String>) {
    let mut out = Vec::new();
    let mut cont = None;
    for it in items {
        if let Some(t) = list_item_track(&it["musicResponsiveListItemRenderer"]) {
            out.push(t);
        } else if let Some(tok) = it["continuationItemRenderer"]["continuationEndpoint"]["continuationCommand"]["token"].as_str() {
            cont = Some(tok.to_string());
        }
    }
    (out, cont)
}

/// Liste satırı (musicResponsiveListItemRenderer) → parça. Şarkı değilse `None`.
///
/// Sütunlar sayfaya göre değişir: aramada ikinci sütun "Sanatçı • Albüm • 5:55"; çalma
/// listesinde sanatçı, albüm ayrı sütunlarda, süre sabit sütunda; albümde sanatçı boş.
fn list_item_track(r: &Value) -> Option<TrackInfo> {
    let cols = r["flexColumns"].as_array()?;
    let title_runs = runs(cols.first()?);
    let id = r["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| title_runs.first()?["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())?
        .to_string();
    let title: String = title_runs.iter().filter_map(|x| x["text"].as_str()).collect();

    let mut artist = String::new();
    let mut album = String::new();
    let mut duration = 0.0;
    for (c, col) in cols.iter().enumerate().skip(1) {
        for (i, g) in groups(runs(col)).iter().enumerate() {
            let text = join_text(g);
            if g.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ALBUM") {
                album = text;
            } else if let Some(s) = clock_seconds(&text) {
                duration = s as f32;
            } else if artist.is_empty() && c == 1 && (i == 0 || g.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ARTIST")) {
                artist = text;
            }
        }
    }
    for col in arr(&r["fixedColumns"]) {
        if let Some(s) = clock_seconds(&text(&col["musicResponsiveListItemFixedColumnRenderer"]["text"])) {
            duration = s as f32;
        }
    }
    Some(TrackInfo {
        source: Source::Ytm,
        id,
        title,
        artist,
        album,
        duration,
        thumb: best_thumb(&r["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]),
        url: None,
    })
}

// ---------------------------------------------------------------- yardımcılar

fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn runs(col: &Value) -> &[Value] {
    arr(&col["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"])
}

/// `{"runs": [...]}` metni.
fn text(v: &Value) -> String {
    arr(&v["runs"]).iter().filter_map(|x| x["text"].as_str()).collect()
}

fn join_text(g: &[&Value]) -> String {
    g.iter().filter_map(|x| x["text"].as_str()).collect()
}

/// " • " ayracıyla bölünmüş run grupları.
fn groups(runs: &[Value]) -> Vec<Vec<&Value>> {
    let mut out: Vec<Vec<&Value>> = vec![Vec::new()];
    for run in runs {
        if run["text"].as_str() == Some(" • ") {
            out.push(Vec::new());
        } else {
            out.last_mut().unwrap().push(run);
        }
    }
    out.retain(|g| !g.is_empty());
    out
}

fn page_type(run: &Value) -> &str {
    page_type_of(&run["navigationEndpoint"]["browseEndpoint"])
}

fn page_type_of(browse: &Value) -> &str {
    browse["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"].as_str().unwrap_or("")
}

/// "3:45" / "1:02:03" → saniye.
fn clock_seconds(text: &str) -> Option<u32> {
    if !text.contains(':') {
        return None;
    }
    let mut s = 0u32;
    for p in text.split(':') {
        s = s.checked_mul(60)? + p.trim().parse::<u32>().ok()?;
    }
    Some(s)
}

fn last_url(thumbs: &Value) -> &str {
    thumbs.as_array().and_then(|a| a.last()).and_then(|t| t["url"].as_str()).unwrap_or("")
}

/// En büyük kapak; googleusercontent adreslerinde boyut eki büyütülür.
fn best_thumb(thumbs: &Value) -> String {
    let url = last_url(thumbs);
    match url.rfind("=w") {
        Some(i) if url.contains("googleusercontent.com") => {
            // "=w120-h120-l90-rj" → "=w544-h544-l90-rj"
            let rest = &url[i + 2..];
            let tail = rest.find('-').and_then(|j| rest[j + 1..].find('-').map(|k| &rest[j + 1 + k..])).unwrap_or("");
            format!("{}=w{THUMB_SIZE}-h{THUMB_SIZE}{tail}", &url[..i])
        }
        _ => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn live_search_kind_and_suggestions() {
        let c = super::Client::new("tr", "TR");
        let s = c.search_suggestions("sezen ak").unwrap();
        eprintln!("öneriler: {s:?}");
        assert!(!s.is_empty());
        for k in ["album", "artist", "playlist"] {
            let cards = c.search_kind("sezen aksu", k).unwrap();
            eprintln!("{k}: {}", cards.iter().take(4).map(|c| c.title.as_str()).collect::<Vec<_>>().join(" | "));
            assert!(cards.len() >= 3, "{k}");
        }
    }

    use super::*;

    #[test]
    fn clock() {
        assert_eq!(clock_seconds("5:55"), Some(355));
        assert_eq!(clock_seconds("1:02:03"), Some(3723));
        assert_eq!(clock_seconds("2.7B plays"), None);
    }

    #[test]
    fn thumb_resize() {
        let v = json!([{ "url": "https://yt3.googleusercontent.com/abc=w120-h120-l90-rj" }]);
        assert_eq!(best_thumb(&v), "https://yt3.googleusercontent.com/abc=w544-h544-l90-rj");
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;

    #[test]
    fn sapisid_prefers_secure_3p() {
        assert_eq!(sapisid("a=1; SAPISID=x; __Secure-3PAPISID=y"), Some("y"));
        assert_eq!(sapisid("SAPISID=x; b=2"), Some("x"));
        assert_eq!(sapisid("b=2"), None);
    }

    #[test]
    fn sapisid_hash_matches_ytmusicapi() {
        // Python: "SAPISIDHASH 1700000000_" + sha1(b"1700000000 abc https://music.youtube.com").hexdigest()
        assert_eq!(sapisid_hash("abc", 1_700_000_000), "SAPISIDHASH 1700000000_2f3ec011e870f3fbd0238c090c2062c208cead32");
    }

    #[test]
    fn home_hides_liked_music() {
        let card = |bid: &str, title: &str| json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": title }] },
            "navigationEndpoint": { "browseEndpoint": { "browseId": bid,
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_PLAYLIST" } } } }
        }});
        let shelf = |items: Vec<Value>| json!({ "musicCarouselShelfRenderer": {
            "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Raf" }] } } },
            "contents": items
        }});
        let v = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": {
            "contents": [shelf(vec![card("VLLM", "Liked Music"), card("VLPL123", "Mix")]), shelf(vec![card("VLLM", "Beğendiğim müzikler")])]
        } } } }] } } });
        let f = parse_home(&v);
        assert_eq!(f.sections.len(), 1);
        assert_eq!(f.sections[0].cards.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["PL123"]);
    }
}

#[cfg(test)]
mod live_links {
    /// Ağ ister: `cargo test -p vynz-core live_track_links -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_track_links() {
        use crate::source::MusicSource;
        let c = super::Client::new("tr", "TR");
        let t = c.search_songs("Gül Pembe Barış Manço").unwrap().into_iter().next().unwrap();
        let (a, al) = c.track_links(&t.id, &t.artist).unwrap();
        println!("{} | {} | artist={a:?} album={al:?}", t.title, t.artist);
        assert!(a.as_deref().is_some_and(|x| x.starts_with("UC")));
    }
}
