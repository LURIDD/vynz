# vynz çözücü yardımcısı: sayfa adresinden doğrudan ses akışı adresi.
# Rust tarafı başlatır, stdin/stdout üzerinden JSON satırlarıyla konuşur ve
# boşta kalınca kapatır. Kullanıcının ~/.config/yt-dlp/config dosyası okunmaz
# (YoutubeDL API'si ayar dosyası okumaz).
#
# İstek : {"rid": 1, "url": "...", "prio": 0, "cookies": "firefox"|null}
#         {"rid": 2, "op": "radio", "id": "<videoId>", "prio": 1}   benzer şarkılar (ytmusicapi)
# Yanıt : {"rid": 1, "ok": true, "stream": "...", "expire": 1700000000, "abr": 272.4, "ext": "webm"}
#         {"rid": 1, "ok": false, "error": "..."}

import json
import os
import re
import queue
import sys
import threading
import time
import urllib.parse

# Windows'ta boru kodlaması yerel kod sayfasıdır (cp1252, cp1254...); Arapça/Türkçe sorgular bozulmasın.
for _s in (sys.stdin, sys.stdout):
    try:
        _s.reconfigure(encoding="utf-8")
    except (AttributeError, ValueError):
        pass

# Gömülü Python'da güncel yt-dlp veri klasöründeki katmandan gelir (kurulumdakini gölgeler).
_overlay = os.environ.get("VYNZ_PYOVERLAY")
if _overlay and os.path.isdir(_overlay):
    sys.path.insert(0, _overlay)

import yt_dlp  # noqa: E402

FAST_ARGS = {"youtube": {"player_client": ["web_music"], "player_skip": ["webpage", "configs"]}}
DENO_PATH = os.environ.get("VYNZ_DENO") or None

# Rust tarafı çerez tarayıcısını ilk argüman olarak verir ("-" = yok).
WARM_COOKIES = sys.argv[1] if len(sys.argv) > 1 and sys.argv[1] != "-" else None

out_lock = threading.Lock()
jobs = queue.PriorityQueue()   # ön-çözme işleri (öncelik sıralı)
urgent = queue.Queue()         # "şimdi çal": ayrılmış iş parçacığı, ön-çözme yüzünden beklemez
meta = queue.PriorityQueue()   # hafif ytmusicapi istekleri: yt-dlp çözmelerini beklemez
META_OPS = {
    "search",
    "collection",
    "radio",
    "lyrics",
    "home",
    "explore",
    "playlists",
    "yt_oauth_start",
    "yt_oauth_poll",
    "yt_oauth_status",
    "yt_oauth_disconnect",
    "yt_library_playlists",
    "yt_playlist_tracks",
    "yt_seed_profile",
    "yt_scrobble",
    "yt_rate",
    "yt_cookie_set",
    "yt_cookie_status",
    "yt_cookie_clear",
}
local = threading.local()
seq = 0
oauth_gen = 0
oauth_lock = threading.Lock()
OAUTH_PROXY = os.environ.get("VYNZ_OAUTH_PROXY") or "https://vynz.space/yt-oauth"


def send(obj):
    with out_lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()


def _jar_add(jar, header):
    """Yapıştırılmış "a=b; c=d" çerez başlığını yt-dlp çerez kavanozuna youtube.com için ekle."""
    import http.cookiejar

    for part in (header or "").split(";"):
        name, _, value = part.strip().partition("=")
        if not name:
            continue
        jar.set_cookie(http.cookiejar.Cookie(
            0, name, value, None, False, ".youtube.com", True, True, "/", True,
            True, 2147483647, False, None, None, {}))


def ydl(fast, cookies, auth=None):
    # Her iş parçacığı kendi örneğini tutar: çerezler ve oynatıcı önbelleği bir kez yüklenir.
    # auth (Y7): yaş kısıtlı içerik için YTM çerez oturumu, {"browser": ad} ya da {"cookie": başlık}.
    key = (fast, cookies, json.dumps(auth, sort_keys=True) if auth else None)
    cache = getattr(local, "cache", None)
    if cache is None:
        cache = local.cache = {}
    if key not in cache:
        opts = {
            "quiet": True,
            "no_warnings": True,
            "noprogress": True,
            "format": "bestaudio/best",
            "skip_download": True,
            "noplaylist": True,
            # YouTube'un n/imza bulmacası için yt-dlp'nin EJS çözücüsü (deno ile çalışır); yoksa
            # bazı biçimler eksik kalıyor ve yaş kısıtlı videoda hiç biçim gelmiyor.
            "remote_components": ["ejs:github"],
        }
        if auth and auth.get("browser"):
            b = auth["browser"]
            opts["cookiesfrombrowser"] = ("firefox", _zen_profile()) if b == "zen" else (b,)
        elif cookies:
            opts["cookiesfrombrowser"] = (cookies,)
        if fast:
            opts["extractor_args"] = FAST_ARGS
        if DENO_PATH:
            opts["js_runtimes"] = {"deno": {"path": DENO_PATH}}
        y = yt_dlp.YoutubeDL(opts)
        if auth and auth.get("cookie"):
            _jar_add(y.cookiejar, auth["cookie"])
        cache[key] = y
    return cache[key]


def expire_of(url):
    q = urllib.parse.parse_qs(urllib.parse.urlparse(url).query)
    try:
        return int(q["expire"][0])
    except (KeyError, ValueError, IndexError):
        return int(time.time()) + 3 * 3600


def resolve(url, cookies, auth=None):
    is_yt = "youtube.com" in url or "youtu.be" in url
    attempts = [(True, cookies), (False, cookies)] if is_yt else [(False, None)]
    if is_yt and cookies:
        attempts.append((False, None))  # çerez sorunluysa girişsiz dene
    if is_yt and auth:
        # Yaş kısıtlı (Y7): girişsiz yollar zaten denendi, yalnız oturumla tam istemci listesi.
        attempts = [(False, None)]
    last = None
    for fast, ck in attempts:
        try:
            info = ydl(fast, ck, auth if is_yt else None).extract_info(url, download=False)
            stream = info.get("url")
            if not stream and info.get("requested_formats"):
                stream = info["requested_formats"][0].get("url")
            if not stream:
                raise RuntimeError("akış adresi yok")
            return {
                "stream": stream,
                "expire": expire_of(stream),
                "abr": info.get("abr"),
                "ext": info.get("audio_ext") or info.get("ext"),
                "protocol": info.get("protocol"),
            }
        except Exception as e:  # noqa: BLE001 - bir sonraki yolu dene
            last = e
    raise RuntimeError(str(last).splitlines()[0][:300] if last else "çözülemedi")


# Arayüz Türkçe değilse kart alt yazıları (raf başlıkları Rust'ta çevrilir)
LABELS = {
    "en": {"Şarkı": "Song", "Sanatçı": "Artist", "Albüm": "Album", "Liste": "Playlist", "Single": "Single",
           "listeners": "{} monthly listeners", "subs": "{} subscribers"},
    "pt": {"Şarkı": "Música", "Sanatçı": "Artista", "Albüm": "Álbum", "Liste": "Playlist", "Single": "Single",
           "listeners": "{} ouvintes mensais", "subs": "{} inscritos"},
    "tr": {"listeners": "Aylık {} dinleyici", "subs": "{} abone"},
}


def L(s):
    return LABELS.get(os.environ.get("VYNZ_HL") or "tr", LABELS["en"]).get(s, s)


def _oauth_token_path():
    base = os.environ.get("VYNZ_DATA_DIR") or os.getcwd()
    return os.path.join(base, "yt-oauth.json")


# Kasa kipi (Y14): Vynz işletim sistemi kasasını kullanabiliyorsa VYNZ_VAULT=1 verir. Token o zaman
# diske yazılmaz: açılışta stdin'den {"op": "secrets"} satırıyla gelir, yenilenince
# {"event": "secret"} ile Rust'a geri verilir. Kasa yoksa eski 0600 dosya yolu sürer.
VAULT = os.environ.get("VYNZ_VAULT") == "1"
oauth_mem = None  # kasa kipinde token sözlüğü


def _oauth_load():
    """Token sözlüğü ya da None."""
    if oauth_mem is not None:
        return dict(oauth_mem)
    tp = _oauth_token_path()
    if os.path.isfile(tp):
        with open(tp, "r", encoding="utf-8") as f:
            return json.load(f)
    return None


def _oauth_present():
    return oauth_mem is not None or os.path.isfile(_oauth_token_path())


def _oauth_save(tok):
    global oauth_mem
    if VAULT:
        oauth_mem = dict(tok)
        # Önce eski dosyayı sil, sonra bildir: kasa yazılamazsa Rust yedek dosyayı yazar, silinmemeli.
        try:
            os.remove(_oauth_token_path())
        except OSError:
            pass
        send({"event": "secret", "name": "yt-oauth", "value": json.dumps(tok)})
    else:
        _write_secret_json(_oauth_token_path(), tok)


def _oauth_forget():
    global oauth_mem
    oauth_mem = None
    if VAULT:
        send({"event": "secret", "name": "yt-oauth", "value": None})
    try:
        os.remove(_oauth_token_path())
    except OSError:
        pass


def _oauth_client_path():
    cfg = os.environ.get("VYNZ_CONFIG_DIR") or os.path.expanduser("~/.config/vynz")
    return os.path.join(cfg, "yt-oauth-client.json")


def _oauth_credentials():
    from ytmusicapi.auth.oauth import OAuthCredentials
    p = _oauth_client_path()
    if os.path.isfile(p):
        with open(p, "r", encoding="utf-8") as f:
            raw = json.load(f)
        node = raw.get("installed") or raw.get("web") or raw
        cid = node.get("client_id") or ""
        csec = node.get("client_secret") or ""
        if cid and csec:
            return OAuthCredentials(client_id=cid, client_secret=csec)

    # Yerel istemci dosyası yoksa Cloudflare Worker vekili üzerinden OAuth akışı
    import urllib.request

    class ProxyOAuthCredentials(OAuthCredentials):
        def __init__(self, base_url):
            super().__init__(client_id="vynz-proxy", client_secret="vynz-proxy")
            self._base = base_url.rstrip("/")

        def _post(self, ep, payload):
            data = json.dumps(payload).encode("utf-8")
            req = urllib.request.Request(
                f"{self._base}/{ep}",
                data=data,
                headers={"Content-Type": "application/json", "User-Agent": "Vynz-OAuth"},
            )
            with urllib.request.urlopen(req, timeout=15) as r:
                return json.loads(r.read().decode("utf-8"))

        def get_code(self):
            return self._post("code", {})

        def token_from_code(self, device_code):
            return self._post("token", {"device_code": device_code})

        def refresh_token(self, refresh_token):
            return self._post("refresh", {"refresh_token": refresh_token})

    return ProxyOAuthCredentials(OAUTH_PROXY)


def _write_secret_json(path, obj):
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(obj, f, indent=2)
    try:
        os.chmod(tmp, 0o600)
    except OSError:
        pass
    os.replace(tmp, path)


def ytmusic(auth=False):
    global oauth_gen
    from ytmusicapi import YTMusic
    hl = os.environ.get("VYNZ_HL") or "tr"
    gl = os.environ.get("VYNZ_GL") or "TR"
    if auth:
        tok = _oauth_load()
        if tok:
            cur = getattr(local, "ytm_auth", None)
            cur_gen = getattr(local, "ytm_auth_gen", -1)
            if cur is not None and cur_gen == oauth_gen:
                return cur
            creds = _oauth_credentials()
            # Dosya yolu verilirse ytmusicapi yenilenen token'ı diske yazar; JSON metni verilince yazmaz.
            src = json.dumps(tok)
            try:
                y = YTMusic(src, oauth_credentials=creds, language=hl, location=gl)
            except Exception:  # noqa: BLE001
                y = YTMusic(src, oauth_credentials=creds, language=hl if hl in ("tr", "en", "pt") else "en")
            local.ytm_auth = y
            local.ytm_auth_gen = oauth_gen
            return y
    y = getattr(local, "ytm", None)
    if y is None:
        try:
            y = YTMusic(language=hl, location=gl)
        except Exception:  # noqa: BLE001 - desteklenmeyen bölge
            y = YTMusic(language=hl if hl in ("tr", "en", "pt") else "en", location="US" if hl != "tr" else "TR")
        local.ytm = y
    return y


def yt_oauth_start():
    creds = _oauth_credentials()
    code = creds.get_code()
    return {
        "device_code": code.get("device_code") or "",
        "user_code": code.get("user_code") or "",
        "verification_url": code.get("verification_url") or "https://www.google.com/device",
        "expires_in": int(code.get("expires_in") or 1800),
        "interval": int(code.get("interval") or 5),
    }


def yt_oauth_poll(device_code):
    global oauth_gen
    creds = _oauth_credentials()
    tok = creds.token_from_code(device_code)
    if not isinstance(tok, dict):
        return {"status": "error", "error": "geçersiz yanıt"}
    err = tok.get("error")
    if err in ("authorization_pending", "slow_down"):
        return {"status": "pending"}
    if err:
        return {"status": "error", "error": tok.get("error_description") or str(err)}
    if not tok.get("access_token"):
        return {"status": "pending"}
    tok.setdefault("expires_at", int(time.time()) + int(tok.get("expires_in") or 3600))
    _oauth_save(tok)
    with oauth_lock:
        oauth_gen += 1
    account = ""
    try:
        info = ytmusic(auth=True).get_account_info()
        if isinstance(info, dict):
            account = info.get("accountName") or info.get("channelHandle") or ""
    except Exception:  # noqa: BLE001
        pass
    return {"status": "ok", "account": account}


def yt_oauth_status():
    if not _oauth_present():
        return {"connected": False, "account": ""}
    account = ""
    try:
        info = ytmusic(auth=True).get_account_info()
        if isinstance(info, dict):
            account = info.get("accountName") or info.get("channelHandle") or ""
    except Exception:  # noqa: BLE001
        pass
    return {"connected": True, "account": account}


def yt_oauth_disconnect():
    global oauth_gen
    _oauth_forget()
    with oauth_lock:
        oauth_gen += 1
    return {"ok": True}


# ---------- YouTube Music: TV istemcisi ----------
# YTM web istemcisi (WEB_REMIX) üçüncü taraf OAuth token'larını 400 ile reddediyor; aynı
# token YouTube'un TV istemcisiyle (TVHTML5) kitaplık, listeler, beğeni ve dinleme
# geçmişinde çalışıyor. Yanıt biçimi farklı olduğu için ayrıştırma burada.
TV_CLIENT = {"clientName": "TVHTML5", "clientVersion": os.environ.get("VYNZ_TV_CVER") or "7.20251201.00.00"}
tv_lock = threading.Lock()


def _tv_token():
    with tv_lock:
        tok = _oauth_load()
        if not tok:
            raise RuntimeError("YouTube hesabı bağlı değil")
        if int(tok.get("expires_at") or 0) < time.time() + 120 and tok.get("refresh_token"):
            fresh = _oauth_credentials().refresh_token(tok["refresh_token"])
            if isinstance(fresh, dict) and fresh.get("access_token"):
                tok.update({k: v for k, v in fresh.items() if v})
                tok["expires_at"] = int(time.time()) + int(fresh.get("expires_in") or 3600)
                _oauth_save(tok)
        return tok.get("access_token") or ""


def _tv(endpoint, body, retry=True):
    import urllib.error
    import urllib.request

    hl = os.environ.get("VYNZ_HL") or "tr"
    gl = os.environ.get("VYNZ_GL") or "TR"
    payload = {"context": {"client": {**TV_CLIENT, "hl": hl, "gl": gl}}, **body}
    req = urllib.request.Request(
        f"https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Authorization": "Bearer " + _tv_token(), "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            raw = r.read()
            return json.loads(raw.decode("utf-8")) if raw else {}
    except urllib.error.HTTPError as e:
        if e.code == 401 and retry:
            # Token sunucu tarafında erken düşmüş olabilir: zorla yenile, bir kez dene.
            with tv_lock:
                tok = _oauth_load() or {}
                tok["expires_at"] = 0
                if tok.get("refresh_token"):
                    _oauth_save(tok)
            return _tv(endpoint, body, retry=False)
        raise RuntimeError(f"YouTube HTTP {e.code}") from e


def _find(o, key):
    if isinstance(o, dict):
        for k, v in o.items():
            if k == key:
                yield v
            yield from _find(v, key)
    elif isinstance(o, list):
        for v in o:
            yield from _find(v, key)


def _txt(x):
    if not isinstance(x, dict):
        return ""
    return x.get("simpleText") or "".join(r.get("text", "") for r in x.get("runs") or [])


def _tv_artists(text):
    # TV istemcisi çoklu sanatçıyı dile göre "A ve B" / "A and B" / "A e B" diye birleştiriyor.
    sep = {"tr": " ve ", "en": " and ", "pt": " e "}.get((os.environ.get("VYNZ_HL") or "tr")[:2])
    return text.replace(sep, ", ") if sep else text


def _tv_tile_track(t):
    m = (t.get("metadata") or {}).get("tileMetadataRenderer") or {}
    ep = None
    for r in (m.get("title") or {}).get("runs") or []:
        ep = (r.get("navigationEndpoint") or {}).get("watchEndpoint") or ep
    ep = ep or ((t.get("onSelectCommand") or {}).get("watchEndpoint"))
    vid = (ep or {}).get("videoId")
    if not vid:
        return None
    lines = []
    for ln in m.get("lines") or []:
        parts = [_txt((i.get("lineItemRenderer") or {}).get("text")) for i in (ln.get("lineRenderer") or {}).get("items") or []]
        lines.append(" ".join(p for p in parts if p and p != "•"))
    hdr = (t.get("header") or {}).get("tileHeaderRenderer") or {}
    dur = ""
    for o in hdr.get("thumbnailOverlays") or []:
        dur = _txt((o.get("thumbnailOverlayTimeStatusRenderer") or {}).get("text")) or dur
    thumbs = (hdr.get("thumbnail") or {}).get("thumbnails") or []
    return {
        "id": vid,
        "title": _txt(m.get("title")),
        "artist": _tv_artists(lines[0]) if lines else "",
        "album": "",
        "duration": seconds(dur),
        "thumb": thumbs[-1]["url"] if thumbs else "",
    }


def _tv_count(text):
    m = re.search(r"(\d[\d.,\s]*)\s*(?:parça|şarkı|song|track|vídeo|video|música|faixa)", text or "", re.I)
    return int(re.sub(r"\D", "", m.group(1))) if m else 0


def yt_library_playlists():
    d = _tv("browse", {"browseId": "FEmusic_liked_playlists"})
    out, seen = [], set()
    for t in _find(d, "tileRenderer"):
        sel = t.get("onSelectCommand") or {}
        bid = (sel.get("browseEndpoint") or {}).get("browseId") or ""
        # Özet (Recap) listeleri doğrudan çalma komutuyla gelir: liste kimliği watchEndpoint'te.
        pid = bid[2:] if bid.startswith("VL") else (sel.get("watchEndpoint") or {}).get("playlistId") or ""
        if t.get("contentType") != "TILE_CONTENT_TYPE_PLAYLIST" or not pid:
            continue
        if pid in seen:
            continue
        seen.add(pid)
        m = (t.get("metadata") or {}).get("tileMetadataRenderer") or {}
        lines = " ".join(
            _txt((i.get("lineItemRenderer") or {}).get("text"))
            for ln in m.get("lines") or [] for i in (ln.get("lineRenderer") or {}).get("items") or []
        )
        thumbs = (((t.get("header") or {}).get("tileHeaderRenderer") or {}).get("thumbnail") or {}).get("thumbnails") or []
        title = _txt(m.get("title")) or "Liste"
        if pid == "LM":
            title = "Beğendiğim şarkılar (YouTube)"
        out.append({"id": pid, "title": title, "count": _tv_count(lines), "thumb": thumbs[-1]["url"] if thumbs else ""})
    out.sort(key=lambda x: x["id"] != "LM")
    return out


def _tv_playlist(pid, limit=5000):
    d = _tv("browse", {"browseId": "VL" + pid})
    title, thumb = "", ""
    for e in _find(d, "entityMetadataRenderer"):
        title = _txt(e.get("title")) or title
        th = (e.get("thumbnail") or {}).get("thumbnails") or []
        thumb = th[-1]["url"] if th else thumb
        break
    tracks, seen = [], set()
    pages = 0
    while True:
        for t in _find(d, "tileRenderer"):
            tr = _tv_tile_track(t)
            if tr and tr["id"] not in seen:
                seen.add(tr["id"])
                tracks.append(tr)
        nxt = next((c.get("continuation") for c in _find(d, "nextContinuationData") if c.get("continuation")), None)
        pages += 1
        if not nxt or len(tracks) >= limit or pages > 200:
            break
        d = _tv("browse", {"continuation": nxt})
    return title, thumb, tracks[:limit]


def _tv_page_tracks(d):
    out = []
    for t in _find(d, "tileRenderer"):
        tr = _tv_tile_track(t)
        if tr:
            out.append(tr)
    nxt = next((c.get("continuation") for c in _find(d, "nextContinuationData") if c.get("continuation")), None)
    return out, nxt


def yt_playlist_page(pid, cont=None):
    """Listeyi sayfa sayfa çek (uygulama ilerlemeyi gösterebilsin): ilk çağrıda başlık ve kapak da gelir."""
    if cont:
        tracks, nxt = _tv_page_tracks(_tv("browse", {"continuation": cont}))
        return {"tracks": tracks, "next": nxt}
    d = _tv("browse", {"browseId": "VL" + pid})
    title, thumb = "", ""
    for e in _find(d, "entityMetadataRenderer"):
        title = _txt(e.get("title")) or title
        th = (e.get("thumbnail") or {}).get("thumbnails") or []
        thumb = th[-1]["url"] if th else thumb
        break
    if pid == "LM":
        title = "Beğendiğim şarkılar"
    tracks, nxt = _tv_page_tracks(d)
    return {"title": title or "YouTube listesi", "thumb": thumb, "tracks": tracks, "next": nxt}


def yt_playlist_tracks(pid):
    title, thumb, tracks = _tv_playlist(pid)
    if pid == "LM":
        title = "Beğendiğim şarkılar"
    return {"title": title or "YouTube listesi", "thumb": thumb, "tracks": tracks}


def yt_seed_profile():
    """İlk bağlamada YTM zevk tohumları: son beğenilenler ve en son listelerden birkaç şarkı."""
    out, seen = [], set()

    def add(ts, n):
        for t in ts[:n]:
            if t["id"] not in seen:
                seen.add(t["id"])
                out.append(t)

    try:
        add(_tv_playlist("LM", limit=40)[2], 20)
    except Exception:  # noqa: BLE001
        pass
    try:
        pls = [p for p in yt_library_playlists() if p["id"] != "LM" and p["count"] > 0][:3]
        for p in pls:
            add(_tv_playlist(p["id"], limit=20)[2], 5)
    except Exception:  # noqa: BLE001
        pass
    return {"tracks": out[:30]}


# ---------- YouTube Music: isteğe bağlı çerez oturumu ----------
# OAuth token'ı yalnız TV istemcisinde çalışıyor; TV'nin dinleme bildirimi YouTube geçmişine
# düşüyor, YTM geçmişine değil. Kullanıcı tarayıcısındaki YTM oturumunu (çerez) bağlarsa
# dinlemeler WEB_REMIX üzerinden YTM geçmişine yazılır. OAuth'un yerine geçmez, yanında durur.
COOKIE_TTL = 30 * 60  # tarayıcı modunda çerezler dönüşür: yarım saatte bir yeniden okunur
cookie_lock = threading.Lock()
cookie_cache = {"y": None, "at": 0.0, "gen": 0}
cookie_gen = 0


class CookieError(RuntimeError):
    """Arayüzün çevireceği hata kodu taşır (no_session, invalid, empty, zen, browser)."""

    def __init__(self, code, detail=""):
        super().__init__(detail or code)
        self.code = code


def _cookie_cfg_path():
    base = os.environ.get("VYNZ_DATA_DIR") or os.getcwd()
    return os.path.join(base, "yt-cookies.json")


def _zen_profile():
    """Zen, Firefox tabanlı ama yt-dlp onu tanımıyor: en son kullanılan Zen profil klasörü."""
    import glob
    home = os.path.expanduser("~")
    roots = [
        os.path.join(home, ".zen"),
        os.path.join(home, ".config", "zen"),
        os.path.join(home, ".var", "app", "app.zen_browser.zen", ".zen"),
        os.path.join(os.environ.get("APPDATA") or "", "zen", "Profiles"),
        os.path.join(home, "Library", "Application Support", "zen", "Profiles"),
    ]
    found = []
    for r in roots:
        if r and os.path.isdir(r):
            for f in glob.glob(os.path.join(glob.escape(r), "*", "cookies.sqlite")):
                found.append((os.path.getmtime(f), os.path.dirname(f)))
    if not found:
        raise CookieError("zen")
    return max(found)[1]


def _cookie_from_browser(browser):
    from yt_dlp.cookies import extract_cookies_from_browser

    class _Quiet:
        def debug(self, *a, **k): pass
        def info(self, *a, **k): pass
        def warning(self, *a, **k): pass
        def error(self, *a, **k): pass

    if browser == "zen":
        jar = extract_cookies_from_browser("firefox", _zen_profile(), logger=_Quiet())
    else:
        jar = extract_cookies_from_browser(browser, logger=_Quiet())
    ck = {}
    for c in jar:
        if (c.domain or "").lstrip(".").endswith("youtube.com") and c.value is not None:
            ck[c.name] = c.value
    return "; ".join(f"{k}={v}" for k, v in ck.items())


def _cookie_from_text(text):
    """Yapıştırılan çerez: "Cookie:" başlığı, a=b; c=d dizisi, Netscape cookies.txt ya da JSON dışa aktarım."""
    t = (text or "").strip()
    if not t:
        return ""
    if t[:1] in "[{":
        try:
            arr = json.loads(t)
            if isinstance(arr, dict):
                arr = arr.get("cookies") or []
            pairs = [(c.get("name"), c.get("value")) for c in arr
                     if isinstance(c, dict) and "youtube.com" in (c.get("domain") or "youtube.com")]
            return "; ".join(f"{k}={v}" for k, v in pairs if k)
        except ValueError:
            pass
    lines = [ln for ln in t.splitlines() if ln.strip()]
    if any(ln.count("\t") >= 6 for ln in lines):
        pairs = []
        for ln in lines:
            if ln.startswith("#") and not ln.startswith("#HttpOnly_"):
                continue
            f = ln.split("\t")
            if len(f) >= 7 and "youtube.com" in f[0]:
                pairs.append((f[5], f[6]))
        return "; ".join(f"{k}={v}" for k, v in pairs)
    t = " ".join(lines)
    if t.lower().startswith("cookie:"):
        t = t[7:]
    return t.strip().strip("'\"")


def _cookie_ytm(header):
    from ytmusicapi import YTMusic
    if "__Secure-3PAPISID=" not in header:
        raise CookieError("no_session")
    auth = {
        "cookie": header,
        "x-goog-authuser": "0",
        "origin": "https://music.youtube.com",
        # ytmusicapi tarayıcı oturumunu bu başlıktan tanır; değeri her istekte yeniden hesaplanır.
        "authorization": "SAPISIDHASH 0_0",
    }
    hl = os.environ.get("VYNZ_HL") or "tr"
    try:
        return YTMusic(json.dumps(auth), language=hl, location=os.environ.get("VYNZ_GL") or "TR")
    except Exception:  # noqa: BLE001
        return YTMusic(json.dumps(auth), language=hl if hl in ("tr", "en", "pt") else "en")


def _cookie_account(y):
    info = y.get_account_info()
    if not isinstance(info, dict) or not (info.get("accountName") or info.get("channelHandle")):
        raise CookieError("invalid")
    return info.get("accountName") or info.get("channelHandle") or ""


def _cookie_client(external=None):
    """Kayıtlı çerez oturumu (yoksa None). Tarayıcı modunda çerezler belli aralıkla tazelenir.
    Yapıştırılan çerez işletim sistemi kasasındaysa (cfg "external") dosyada değildir;
    Rust her istekte `external` olarak verir."""
    p = _cookie_cfg_path()
    if not os.path.isfile(p):
        return None
    with cookie_lock:
        with open(p, encoding="utf-8") as f:
            cfg = json.load(f)
        if cfg.get("mode") == "browser":
            key = "browser:" + (cfg.get("browser") or "firefox")
        elif cfg.get("external"):
            if not external:
                return None
            key = "ext:" + external
        else:
            key = "file"
        fresh = cookie_cache["y"] is not None and cookie_cache["gen"] == cookie_gen and cookie_cache.get("key") == key
        if fresh and (cfg.get("mode") != "browser" or time.time() - cookie_cache["at"] < COOKIE_TTL):
            return cookie_cache["y"]
        if cfg.get("mode") == "browser":
            header = _cookie_from_browser(cfg.get("browser") or "firefox")
        elif cfg.get("external"):
            header = external
        else:
            header = cfg.get("cookie") or ""
        y = _cookie_ytm(header)
        cookie_cache.update(y=y, at=time.time(), gen=cookie_gen, key=key)
        return y


def yt_cookie_set(mode, browser, text, external=False, via=""):
    global cookie_gen
    def fail(e, code):
        detail = str(e).splitlines()[0][:200] if str(e) else ""
        return {"ok": False, "code": getattr(e, "code", code), "error": detail}

    if mode == "browser":
        try:
            header = _cookie_from_browser(browser)
        except Exception as e:  # noqa: BLE001
            return fail(e, "browser")
        cfg = {"mode": "browser", "browser": browser}
    else:
        header = _cookie_from_text(text)
        # Kasaya yazılacaksa (Rust) dosyada yalnız işaret kalır.
        cfg = {"mode": "text", "external": True} if external else {"mode": "text", "cookie": header}
    if not header:
        return {"ok": False, "code": "empty", "error": ""}
    try:
        account = _cookie_account(_cookie_ytm(header))
    except Exception as e:  # noqa: BLE001
        return fail(e, "invalid")
    cfg["account"] = account
    if via:
        cfg["via"] = via  # "login": Vynz içindeki giriş penceresi (Y15)
    _write_secret_json(_cookie_cfg_path(), cfg)
    with cookie_lock:
        cookie_gen += 1
    out = {"ok": True, "account": account}
    if external and mode != "browser":
        out["cookie"] = header
    return out


def yt_cookie_status():
    p = _cookie_cfg_path()
    if not os.path.isfile(p):
        return {"connected": False}
    try:
        with open(p, encoding="utf-8") as f:
            cfg = json.load(f)
    except (OSError, ValueError):
        return {"connected": False}
    return {"connected": True, "account": cfg.get("account") or "", "mode": cfg.get("mode") or "",
            "browser": cfg.get("browser") or "", "external": bool(cfg.get("external")), "via": cfg.get("via") or ""}


def yt_cookie_clear():
    global cookie_gen
    try:
        os.remove(_cookie_cfg_path())
    except OSError:
        pass
    with cookie_lock:
        cookie_gen += 1
        cookie_cache.update(y=None, at=0.0)
    return {"ok": True}


def _cookie_scrobble(video_id, external=None):
    y = _cookie_client(external)
    if y is None:
        return None
    song = y.get_song(video_id)
    r = y.add_history_item(song)
    return 200 <= r.status_code < 300


def yt_scrobble(video_id, cookie=None):
    import random
    import string
    import urllib.parse
    import urllib.request

    if not video_id:
        return {"ok": False}
    # Çerez oturumu varsa dinleme YTM geçmişine gider; olmazsa TV yoluna (YouTube geçmişi) düşülür.
    try:
        ok = _cookie_scrobble(video_id, cookie)
        if ok:
            return {"ok": True, "via": "ytm"}
    except Exception as e:  # noqa: BLE001
        print(f"çerezle dinleme bildirilemedi: {e}", file=sys.stderr, flush=True)
    if not _oauth_present():
        return {"ok": False}
    p = _tv("player", {"videoId": video_id})
    base = (((p or {}).get("playbackTracking") or {}).get("videostatsPlaybackUrl") or {}).get("baseUrl")
    if not base:
        return {"ok": False}
    cpn = "".join(random.choice(string.ascii_letters + string.digits + "-_") for _ in range(16))
    url = base + "&" + urllib.parse.urlencode({"ver": 2, "c": TV_CLIENT["clientName"], "cver": TV_CLIENT["clientVersion"], "cpn": cpn})
    req = urllib.request.Request(url, headers={"Authorization": "Bearer " + _tv_token()})
    with urllib.request.urlopen(req, timeout=15) as r:
        return {"ok": 200 <= r.status < 300}


def yt_rate(video_id, rating, cookie=None):
    ep = {"LIKE": "like/like", "DISLIKE": "like/dislike", "INDIFFERENT": "like/removelike"}.get(rating)
    if not video_id or not ep:
        return {"ok": False}
    if _oauth_present():
        _tv(ep, {"target": {"videoId": video_id}})
        return {"ok": True}
    # Yalnız çerez oturumu varsa beğeni de onunla gider.
    y = _cookie_client(cookie)
    if y is None:
        return {"ok": False}
    y._send_request(ep, {"target": {"videoId": video_id}})
    return {"ok": True}


def seconds(text):
    try:
        parts = [int(p) for p in str(text).split(":")]
    except ValueError:
        return 0
    s = 0
    for p in parts:
        s = s * 60 + p
    return s


def radio(video_id):
    w = ytmusic().get_watch_playlist(videoId=video_id, radio=True, limit=50)
    out = []
    for t in w.get("tracks") or []:
        vid = t.get("videoId")
        if not vid:
            continue
        thumbs = t.get("thumbnail") or t.get("thumbnails") or []
        thumb = thumbs[-1]["url"] if thumbs else ""
        out.append({
            "id": vid,
            "title": t.get("title") or "",
            "artist": ", ".join(a.get("name", "") for a in (t.get("artists") or [])),
            "album": (t.get("album") or {}).get("name") or "",
            "duration": seconds(t.get("length") or 0),
            "thumb": thumb,
        })
    return out


def thumb_of(x):
    th = x.get("thumbnails") or x.get("thumbnail") or []
    if isinstance(th, dict):
        th = th.get("thumbnails") or []
    return th[-1]["url"] if th else ""


def names(x):
    return ", ".join(a.get("name", "") for a in (x.get("artists") or []) if a.get("name"))


def track_of(t, album_thumb=""):
    vid = t.get("videoId")
    if not vid:
        return None
    return {
        "id": vid,
        "title": t.get("title") or "",
        "artist": names(t),
        "album": (t.get("album") or {}).get("name") if isinstance(t.get("album"), dict) else (t.get("album") or ""),
        "duration": t.get("duration_seconds") or seconds(t.get("duration") or t.get("length") or 0),
        "thumb": thumb_of(t) or album_thumb,
    }


def items(v):
    if isinstance(v, dict):
        return v.get("items") or v.get("results") or []
    return v or []


def explore():
    y = ytmusic()
    e = y.get_explore()
    out = {"trending": [], "releases": [], "moods": [], "artists": []}
    for t in items(e.get("trending")):
        tr = track_of(t)
        if tr:
            out["trending"].append(tr)
    for a in items(e.get("new_releases")):
        if a.get("browseId"):
            out["releases"].append({"kind": "album", "key": a["browseId"], "title": a.get("title") or "", "sub": names(a), "thumb": thumb_of(a)})
    for m in items(e.get("moods_and_genres")):
        if m.get("params"):
            out["moods"].append({"kind": "mood", "key": m["params"], "title": m.get("title") or "", "sub": "", "thumb": ""})
    try:
        c = y.get_charts(country=os.environ.get("VYNZ_GL") or "TR")
        for a in items(c.get("artists"))[:30]:
            if a.get("browseId"):
                out["artists"].append({"kind": "artist", "key": a["browseId"], "title": a.get("title") or "", "sub": a.get("subscribers") or "", "thumb": thumb_of(a)})
    except Exception:  # noqa: BLE001 - listeler isteğe bağlı
        pass
    return out


def collection(kind, key):
    y = ytmusic()
    if kind == "album":
        a = y.get_album(key)
        th = thumb_of(a)
        tracks = [x for x in (track_of(t, th) for t in a.get("tracks") or []) if x]
        for t in tracks:
            t["album"] = t["album"] or a.get("title") or ""
        return {"title": a.get("title") or "", "sub": names(a), "tracks": tracks}
    if kind == "artist":
        return artist_page(y, key)
    if kind == "mood":
        pls = y.get_mood_playlists(key)
        cards = [{"kind": "playlist", "key": p["playlistId"], "title": p.get("title") or "", "sub": p.get("description") or "", "thumb": thumb_of(p)} for p in pls if p.get("playlistId")]
        return {"title": "", "sub": "", "cards": cards}
    p = y.get_playlist(key, limit=200)
    return {"title": p.get("title") or "", "sub": (p.get("author") or {}).get("name") if isinstance(p.get("author"), dict) else "", "tracks": [x for x in (track_of(t) for t in p.get("tracks") or []) if x]}


def _norm(s):
    return "".join(ch for ch in (s or "").casefold() if ch.isalnum())


def find_artist(y, name, vid):
    """Sanatçı adından (ve varsa şarkının videoId'sinden) YTM kanal kimliği."""
    want = _norm(name)
    if vid:
        try:
            wp = y.get_watch_playlist(videoId=vid, limit=1)
            for t in (wp.get("tracks") or [])[:1]:
                arts = [a for a in (t.get("artists") or []) if a.get("id")]
                for a in arts:
                    if _norm(a.get("name")) == want:
                        return a["id"]
                if len(arts) == 1 and (want in _norm(arts[0].get("name")) or _norm(arts[0].get("name")) in want):
                    return arts[0]["id"]
        except Exception:  # noqa: BLE001
            pass
    res = y.search(name, filter="artists", limit=5) or []
    for r in res:
        if r.get("browseId") and _norm(r.get("artist")) == want:
            return r["browseId"]
    for r in res:
        if r.get("browseId"):
            return r["browseId"]
    raise ValueError("sanatçı bulunamadı")


def get_artist_any(y, key):
    """get_artist; plak şirketi/kanal sayfalarında da (NCS gibi) çalışır.

    Bu sayfalar musicImmersiveHeaderRenderer yerine musicVisualHeaderRenderer döner ve
    ytmusicapi (1.12.4) KeyError ile düşer. Başlığı yeniden adlandırıp bir kez daha dene.
    YTMusic örneği iş parçacığına özel, geçici değişiklik başka isteği etkilemez.
    """
    try:
        return y.get_artist(key)
    except KeyError:
        orig = y._send_request

        def patched(endpoint, body, *a, **k):
            r = orig(endpoint, body, *a, **k)
            h = r.get("header") or {}
            if "musicVisualHeaderRenderer" in h and "musicImmersiveHeaderRenderer" not in h:
                h["musicImmersiveHeaderRenderer"] = h.pop("musicVisualHeaderRenderer")
            return r

        y._send_request = patched
        try:
            return y.get_artist(key)
        finally:
            del y._send_request


def artist_page(y, key):
    if key.startswith("find:"):
        name, _, vid = key[5:].partition("\t")
        key = find_artist(y, name, vid)
    a = get_artist_any(y, key)
    songs = a.get("songs") or {}
    res = []
    if songs.get("browseId"):
        try:
            res = y.get_playlist(songs["browseId"], limit=50).get("tracks") or []
        except Exception:  # noqa: BLE001
            res = []
    if not res:
        res = songs.get("results") or []
    if not res:
        # Kanal/plak şirketi sayfalarında (NCS) şarkı bölümü yok, yalnız videolar var.
        res = (a.get("videos") or {}).get("results") or []
    name = a.get("name") or ""
    tracks = [x for x in (track_of(t) for t in res) if x][:50]
    for t in tracks:
        t["artist"] = t["artist"] or name

    def releases(v, default):
        out = []
        for r in items(v):
            if not r.get("browseId"):
                continue
            sub = " · ".join(x for x in [r.get("type") or default, str(r.get("year") or "")] if x)
            out.append({"kind": "album", "key": r["browseId"], "title": r.get("title") or "", "sub": sub, "thumb": thumb_of(r)})
        return out

    related = []
    for r in items(a.get("related")):
        if r.get("browseId"):
            related.append({"kind": "artist", "key": r["browseId"], "title": r.get("title") or "", "sub": r.get("subscribers") or "", "thumb": thumb_of(r)})
    shelves = []
    for title, style, cards in (
        ("Albümler", 2, releases(a.get("albums"), L("Albüm"))),
        ("Single ve EP'ler", 2, releases(a.get("singles"), L("Single"))),
        ("Benzer sanatçılar", 3, related),
    ):
        if cards:
            shelves.append({"title": title, "style": style, "cards": cards})
    listeners = (a.get("monthlyListeners") or "").replace("Aylık kitle:", "").strip()
    listeners = re.sub(r"(?i)\s*(monthly (audience|listeners)|ouvintes mensais|público mensal)\s*", "", listeners)
    sub = L("listeners").format(listeners) if listeners else (L("subs").format(a["subscribers"]) if a.get("subscribers") else "")
    desc = " ".join((a.get("description") or "").split())
    if len(desc) > 420:
        desc = desc[:420].rsplit(" ", 1)[0] + "…"
    return {
        "title": name,
        "sub": sub,
        "desc": desc,
        "banner": re.sub(r"=w\d+-h\d+", "=w1440-h600", thumb_of(a)),
        "tracks": tracks,
        "shelves": shelves,
    }


def community_playlists(queries, per=4):
    # Kullanıcının sanatçıları ve türleri için topluluk çalma listeleri (TR trend vitrini yerine).
    y = ytmusic()
    out, seen = [], set()
    for q in queries[:6]:
        try:
            res = y.search(q, filter="community_playlists", limit=10)
        except Exception:  # noqa: BLE001 - tek sorgu düşerse diğerleri sürsün
            continue
        n = 0
        for r in res:
            bid = r.get("browseId") or ""
            key = bid[2:] if bid.startswith("VL") else bid
            if not key or key in seen:
                continue
            seen.add(key)
            sub = " · ".join(x for x in [r.get("author") or "", str(r.get("itemCount") or "")] if x)
            out.append({"kind": "playlist", "key": key, "title": r.get("title") or "", "sub": sub, "thumb": thumb_of(r)})
            n += 1
            if n >= per:
                break
    return {"cards": out}


def search(q, limit=20):
    y = ytmusic()
    res = y.search(q, limit=limit)
    out = {"top": None, "songs": [], "albums": [], "artists": [], "playlists": []}
    for r in res:
        rt = r.get("resultType")
        top = r.get("category") in ("Top result", "En iyi sonuç") and out["top"] is None
        if rt in ("song", "video"):
            t = track_of(r)
            if not t:
                continue
            if top:
                out["top"] = {"kind": "song", "track": t, "title": t["title"], "sub": L("Şarkı") + " · " + t["artist"]}
            # videolar (klipler) de çalınabilir ama şarkılardan sonra gelsin
            out["songs"].append(t) if rt == "song" else out.setdefault("videos", []).append(t)
        elif rt == "album" and r.get("browseId"):
            c = {"kind": "album", "key": r["browseId"], "title": r.get("title") or "", "sub": " · ".join(x for x in [r.get("type") or L("Albüm"), names(r), str(r.get("year") or "")] if x), "thumb": thumb_of(r)}
            out["albums"].append(c)
            if top:
                out["top"] = {**c, "card": c}
        elif rt == "artist":
            a = (r.get("artists") or [{}])[0]
            key = r.get("browseId") or a.get("id")
            if not key:
                continue
            c = {"kind": "artist", "key": key, "title": r.get("artist") or a.get("name") or "", "sub": L("Sanatçı"), "thumb": thumb_of(r)}
            out["artists"].append(c)
            if top:
                out["top"] = {**c, "card": c}
        elif rt == "playlist" and r.get("browseId"):
            key = r["browseId"][2:] if r["browseId"].startswith("VL") else r["browseId"]
            c = {"kind": "playlist", "key": key, "title": r.get("title") or "", "sub": L("Liste") + " · " + (r.get("author") or ""), "thumb": thumb_of(r)}
            out["playlists"].append(c)
            if top:
                out["top"] = {**c, "card": c}
    out["songs"] += out.pop("videos", [])
    # En iyi sonuç sanatçıysa altındaki ilk şarkılarda sanatçı alanı boş gelir: onunla doldur.
    if out["top"] and out["top"].get("kind") == "artist":
        for t in out["songs"]:
            if not t["artist"]:
                t["artist"] = out["top"]["title"]
    return out


def home(use_auth=False):
    y = ytmusic(auth=use_auth)
    secs = []
    for sec in y.get_home(limit=8):
        sec_items = []
        for it in sec.get("contents") or []:
            if not it:
                continue
            th = thumb_of(it)
            if it.get("videoId"):
                t = track_of(it)
                if t:
                    t["kind"] = "track"
                    sec_items.append(t)
            elif it.get("playlistId"):
                sec_items.append({
                    "kind": "playlist",
                    "key": it["playlistId"],
                    "title": it.get("title") or "",
                    "sub": it.get("description") or "",
                    "thumb": th,
                })
            elif (it.get("browseId") or "").startswith("MPRE"):
                who = names(it)
                sec_items.append({
                    "kind": "album",
                    "key": it["browseId"],
                    "title": it.get("title") or "",
                    "sub": " · ".join(x for x in (who, str(it.get("year") or "")) if x),
                    "thumb": th,
                })
        if sec_items:
            secs.append({"title": sec.get("title") or "", "items": sec_items})
    return secs


def lyrics(video_id):
    y = ytmusic()
    wp = y.get_watch_playlist(videoId=video_id, limit=1)
    bid = (wp or {}).get("lyrics")
    if not bid:
        return {"source": "youtube", "synced": False, "lines": []}
    data = y.get_lyrics(bid, timestamps=True)
    if not data or not data.get("lyrics"):
        return {"source": "youtube", "synced": False, "lines": []}
    raw = data["lyrics"]
    if isinstance(raw, list):
        lines = []
        for ln in raw:
            if isinstance(ln, dict):
                st = ln.get("start_time") or 0
                en = ln.get("end_time") or 0
                tx = ln.get("text") or ""
            else:
                st = getattr(ln, "start_time", None) or 0
                en = getattr(ln, "end_time", None) or 0
                tx = getattr(ln, "text", None) or ""
            lines.append({"t": st / 1000.0, "end": en / 1000.0, "text": tx})
        return {"source": "youtube", "synced": True, "lines": lines}
    lines = [{"t": None, "end": None, "text": t} for t in str(raw).split("\n")]
    return {"source": "youtube", "synced": False, "lines": lines}


def flat_extract(url):
    opts = {
        "quiet": True,
        "no_warnings": True,
        "noprogress": True,
        "extract_flat": "in_playlist",
        "skip_download": True,
    }
    if DENO_PATH:
        opts["js_runtimes"] = {"deno": {"path": DENO_PATH}}
    with yt_dlp.YoutubeDL(opts) as y:
        info = y.extract_info(url, download=False)
    if not isinstance(info, dict):
        raise RuntimeError("liste okunamadı")
    entries = info.get("entries")
    if entries is not None and not isinstance(entries, list):
        entries = list(entries)
    thumb = info.get("thumbnail") or ""
    thumbs = info.get("thumbnails") or []
    if isinstance(thumbs, list) and thumbs:
        best = max(
            (t for t in thumbs if isinstance(t, dict) and t.get("url")),
            key=lambda t: (int(t.get("width") or 0) * int(t.get("height") or 0), int(t.get("preference") or 0)),
            default=None,
        )
        if best:
            thumb = best["url"]
    return {"title": info.get("title"), "thumbnail": thumb, "entries": entries or []}


def handle(req):
    op = req.get("op")
    if op == "flat":
        try:
            send({"rid": req["rid"], "ok": True, "data": flat_extract(req.get("url") or "")})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "search":
        try:
            limit = int(req.get("limit") or 20)
            send({"rid": req["rid"], "ok": True, "data": search(req.get("q") or "", limit=limit)})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op in ("home", "lyrics"):
        try:
            data = home(bool(req.get("auth"))) if op == "home" else lyrics(req.get("id") or "")
            send({"rid": req["rid"], "ok": True, "data": data})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_oauth_start":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_oauth_start()})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_oauth_poll":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_oauth_poll(req.get("device_code") or "")})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_oauth_status":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_oauth_status()})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_oauth_disconnect":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_oauth_disconnect()})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_library_playlists":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_library_playlists()})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_playlist_tracks":
        try:
            if req.get("paged"):
                data = yt_playlist_page(req.get("id") or "", req.get("cont"))
            else:
                data = yt_playlist_tracks(req.get("id") or "")
            send({"rid": req["rid"], "ok": True, "data": data})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_seed_profile":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_seed_profile()})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_scrobble":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_scrobble(req.get("id") or "", req.get("cookie"))})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op in ("yt_cookie_set", "yt_cookie_status", "yt_cookie_clear"):
        try:
            if op == "yt_cookie_set":
                data = yt_cookie_set(req.get("mode") or "", req.get("browser") or "", req.get("text") or "", bool(req.get("external")), req.get("via") or "")
            elif op == "yt_cookie_status":
                data = yt_cookie_status()
            else:
                data = yt_cookie_clear()
            send({"rid": req["rid"], "ok": True, "data": data})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_rate":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_rate(req.get("id") or "", req.get("rating") or "", req.get("cookie"))})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "playlists":
        try:
            data = community_playlists([str(q) for q in (req.get("queries") or [])], int(req.get("per") or 4))
            send({"rid": req["rid"], "ok": True, "data": data})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op in ("explore", "collection"):
        try:
            data = explore() if op == "explore" else collection(req.get("kind"), req.get("key"))
            send({"rid": req["rid"], "ok": True, "data": data})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if req.get("op") == "radio":
        try:
            send({"rid": req["rid"], "ok": True, "tracks": radio(req["id"])})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e)[:300]})
        return
    try:
        res = resolve(req["url"], req.get("cookies"), req.get("auth"))
        res.update({"rid": req["rid"], "ok": True})
        send(res)
    except Exception as e:  # noqa: BLE001
        send({"rid": req["rid"], "ok": False, "error": str(e)})


def warm():
    # İlk "şimdi çal" isteği soğuk başlamasın: örneği (çerezlerle) önceden kur.
    try:
        y = ydl(True, WARM_COOKIES)
        _ = y.cookiejar  # çerezleri şimdi yükle (yt-dlp tembel yükler)
    except Exception:  # noqa: BLE001
        pass


def worker():
    warm()
    while True:
        _prio, _n, req = jobs.get()
        handle(req)


def urgent_worker():
    warm()
    while True:
        handle(urgent.get())


def meta_worker():
    # Yalnız ytmusicapi HTTP çağrıları: yt-dlp örneği kurmaz, çerez yüklemez.
    while True:
        _prio, _n, req = meta.get()
        handle(req)


def main():
    global seq, oauth_mem, oauth_gen
    threading.Thread(target=urgent_worker, daemon=True).start()
    for _ in range(2):
        threading.Thread(target=worker, daemon=True).start()
    for _ in range(3):
        threading.Thread(target=meta_worker, daemon=True).start()
    send({"ready": True})
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except ValueError:
            continue
        if req.get("op") == "secrets":
            # Kasadaki sırlar (Y14): yalnız Vynz açılışta, ilk satır olarak gönderir.
            raw = req.get("yt_oauth")
            if raw:
                try:
                    oauth_mem = json.loads(raw)
                except ValueError:
                    oauth_mem = None
                with oauth_lock:
                    oauth_gen += 1
            continue
        seq += 1
        if req.get("op") in META_OPS:
            meta.put((int(req.get("prio", 1)), seq, req))
        elif int(req.get("prio", 1)) == 0:
            urgent.put(req)
        else:
            jobs.put((int(req.get("prio", 1)), seq, req))


if __name__ == "__main__":
    main()
