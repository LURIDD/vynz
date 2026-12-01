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
}
local = threading.local()
seq = 0
oauth_gen = 0
oauth_lock = threading.Lock()
OAUTH_PROXY = os.environ.get("VYNZ_OAUTH_PROXY") or "https://vynz.lurid.workers.dev/yt-oauth"


def send(obj):
    with out_lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()


def ydl(fast, cookies):
    # Her iş parçacığı kendi örneğini tutar: çerezler ve oynatıcı önbelleği bir kez yüklenir.
    key = (fast, cookies)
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
        }
        if cookies:
            opts["cookiesfrombrowser"] = (cookies,)
        if fast:
            opts["extractor_args"] = FAST_ARGS
        if DENO_PATH:
            opts["js_runtimes"] = {"deno": {"path": DENO_PATH}}
        cache[key] = yt_dlp.YoutubeDL(opts)
    return cache[key]


def expire_of(url):
    q = urllib.parse.parse_qs(urllib.parse.urlparse(url).query)
    try:
        return int(q["expire"][0])
    except (KeyError, ValueError, IndexError):
        return int(time.time()) + 3 * 3600


def resolve(url, cookies):
    is_yt = "youtube.com" in url or "youtu.be" in url
    attempts = [(True, cookies), (False, cookies)] if is_yt else [(False, None)]
    if is_yt and cookies:
        attempts.append((False, None))  # çerez sorunluysa girişsiz dene
    last = None
    for fast, ck in attempts:
        try:
            info = ydl(fast, ck).extract_info(url, download=False)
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
        tp = _oauth_token_path()
        if os.path.isfile(tp):
            cur = getattr(local, "ytm_auth", None)
            cur_gen = getattr(local, "ytm_auth_gen", -1)
            if cur is not None and cur_gen == oauth_gen:
                return cur
            creds = _oauth_credentials()
            try:
                y = YTMusic(tp, oauth_credentials=creds, language=hl, location=gl)
            except Exception:  # noqa: BLE001
                y = YTMusic(tp, oauth_credentials=creds, language=hl if hl in ("tr", "en", "pt") else "en")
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
    _write_secret_json(_oauth_token_path(), tok)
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
    tp = _oauth_token_path()
    if not os.path.isfile(tp):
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
    tp = _oauth_token_path()
    try:
        if os.path.isfile(tp):
            os.remove(tp)
    except OSError:
        pass
    with oauth_lock:
        oauth_gen += 1
    return {"ok": True}


def yt_library_playlists():
    if not os.path.isfile(_oauth_token_path()):
        raise RuntimeError("YouTube hesabı bağlı değil")
    y = ytmusic(auth=True)
    out = []
    seen = set()
    try:
        liked = y.get_liked_songs(limit=1)
        lcount = int(liked.get("trackCount") or len(liked.get("tracks") or []))
        if lcount > 0:
            out.append({"id": "LM", "title": "Beğendiğim şarkılar (YouTube)", "count": lcount, "thumb": ""})
            seen.add("LM")
    except Exception:  # noqa: BLE001
        pass
    for pl in y.get_library_playlists(limit=50) or []:
        pid = pl.get("playlistId") or ""
        if not pid or pid in seen:
            continue
        seen.add(pid)
        cnt_raw = str(pl.get("count") or "0")
        m = re.search(r"\d+", cnt_raw)
        cnt = int(m.group(0)) if m else 0
        out.append({
            "id": pid,
            "title": pl.get("title") or "Liste",
            "count": cnt,
            "thumb": thumb_of(pl),
        })
    return out


def yt_playlist_tracks(pid):
    if not os.path.isfile(_oauth_token_path()):
        raise RuntimeError("YouTube hesabı bağlı değil")
    y = ytmusic(auth=True)
    data = y.get_liked_songs(limit=500) if pid == "LM" else y.get_playlist(pid, limit=500)
    title = data.get("title") or ("Beğendiğim şarkılar" if pid == "LM" else "YouTube listesi")
    thumb = thumb_of(data)
    tracks = []
    for it in data.get("tracks") or []:
        t = track_of(it)
        if t:
            tracks.append(t)
    return {"title": title, "thumb": thumb, "tracks": tracks}


def yt_seed_profile():
    """İlk bağlamada YTM geçmişi + beğenilenler + kişisel ana sayfadan tohum şarkılar çeker."""
    if not os.path.isfile(_oauth_token_path()):
        raise RuntimeError("YouTube hesabı bağlı değil")
    y = ytmusic(auth=True)
    out = []
    seen = set()

    def add_item(it):
        if not isinstance(it, dict) or not it.get("videoId"):
            return
        t = track_of(it)
        if t and t["id"] not in seen:
            seen.add(t["id"])
            out.append(t)

    try:
        for it in (y.get_history() or [])[:15]:
            add_item(it)
    except Exception:  # noqa: BLE001
        pass
    try:
        liked = y.get_liked_songs(limit=15) or {}
        for it in (liked.get("tracks") or [])[:15]:
            add_item(it)
    except Exception:  # noqa: BLE001
        pass
    try:
        for sec in (y.get_home(limit=3) or []):
            for it in (sec.get("contents") or [])[:6]:
                add_item(it)
    except Exception:  # noqa: BLE001
        pass
    return {"tracks": out[:30]}


def yt_scrobble(video_id):
    if not video_id or not os.path.isfile(_oauth_token_path()):
        return {"ok": False}
    y = ytmusic(auth=True)
    song = y.get_song(video_id)
    if isinstance(song, dict) and song.get("playbackTracking"):
        y.add_history_item(song)
        return {"ok": True}
    return {"ok": False}


def yt_rate(video_id, rating):
    if not video_id or not os.path.isfile(_oauth_token_path()):
        return {"ok": False}
    if rating not in ("LIKE", "DISLIKE", "INDIFFERENT"):
        return {"ok": False}
    ytmusic(auth=True).rate_song(video_id, rating)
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
            send({"rid": req["rid"], "ok": True, "data": yt_playlist_tracks(req.get("id") or "")})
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
            send({"rid": req["rid"], "ok": True, "data": yt_scrobble(req.get("id") or "")})
        except Exception as e:  # noqa: BLE001
            send({"rid": req["rid"], "ok": False, "error": str(e).splitlines()[0][:300] if str(e) else "hata"})
        return
    if op == "yt_rate":
        try:
            send({"rid": req["rid"], "ok": True, "data": yt_rate(req.get("id") or "", req.get("rating") or "")})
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
        res = resolve(req["url"], req.get("cookies"))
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
    global seq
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
        seq += 1
        if req.get("op") in META_OPS:
            meta.put((int(req.get("prio", 1)), seq, req))
        elif int(req.get("prio", 1)) == 0:
            urgent.put(req)
        else:
            jobs.put((int(req.get("prio", 1)), seq, req))


if __name__ == "__main__":
    main()
