// Vynz paylaşım sayfası (Cloudflare Worker).
//
//   /t/<videoId>    şarkı
//   /p/<listId>     YouTube Music listesi
//   /a/<browseId>   YouTube Music albümü
//
// Discord ve diğer önizleyiciler JavaScript çalıştırmaz: başlık ve kapak sunucuda OpenGraph
// etiketlerine yazılır (YouTube oEmbed, bir gün önbellekte). Tarayıcıda sayfa `vynz://…` ile
// Vynz'i açmayı dener; açılmazsa indirme ve YouTube Music bağlantısı öne çıkar.
// Kişisel veri tutulmaz, çerez yok; yalnız tarayıcının kendi localStorage'ında "Vynz açıldı" izi.

const DOWNLOAD = "https://github.com/LURIDD/vynz/releases/latest";
const REPO = "https://github.com/LURIDD/vynz";

const ID = /^[A-Za-z0-9_-]+$/;
const KINDS = {
  t: { scheme: "track", ok: (s) => s.length === 11 && ID.test(s) },
  p: { scheme: "playlist", ok: (s) => s.length >= 10 && s.length <= 80 && ID.test(s) },
  a: { scheme: "album", ok: (s) => s.startsWith("MPREb_") && s.length >= 12 && s.length <= 64 && ID.test(s) },
};

const T = {
  tr: {
    listen: "Vynz'de dinle",
    open: "Vynz'de aç",
    opening: "Vynz açılıyor…",
    notOpened: "Vynz açılmadı. Yüklü değil ya da eski bir sürüm olabilir.",
    ifMissing: "Vynz açılmadıysa yüklü değil ya da eski bir sürüm olabilir. En yenisini aşağıdan indirebilirsin.",
    get: "Vynz'i indir",
    ytm: "YouTube Music'te dinle",
    mobile: "Vynz şimdilik Windows ve Linux için. Telefonda YouTube Music'te dinleyebilirsin.",
    track: "Şarkı",
    playlist: "Liste",
    album: "Albüm",
    sharedTrack: "Paylaşılan şarkı",
    sharedPlaylist: "Paylaşılan liste",
    sharedAlbum: "Paylaşılan albüm",
    tagline: "YouTube Music, SoundCloud ve Spotify listeleri için hafif, reklamsız masaüstü oynatıcı.",
    free: "Ücretsiz ve açık kaynak",
    notFound: "Bu bağlantı geçersiz.",
    home: "Vynz ana sayfası",
  },
  en: {
    listen: "Listen on Vynz",
    open: "Open in Vynz",
    opening: "Opening Vynz…",
    notOpened: "Vynz didn't open. It may not be installed, or it may be an older version.",
    ifMissing: "If Vynz didn't open, it may not be installed or may be an older version. You can get the latest below.",
    get: "Get Vynz",
    ytm: "Listen on YouTube Music",
    mobile: "Vynz is for Windows and Linux for now. On your phone you can listen on YouTube Music.",
    track: "Song",
    playlist: "Playlist",
    album: "Album",
    sharedTrack: "Shared song",
    sharedPlaylist: "Shared playlist",
    sharedAlbum: "Shared album",
    tagline: "A light, ad-free desktop player for YouTube Music, SoundCloud and Spotify playlists.",
    free: "Free and open source",
    notFound: "This link isn't valid.",
    home: "Vynz home",
  },
};

function lang(req) {
  const al = (req.headers.get("accept-language") || "").toLowerCase();
  return al.startsWith("tr") ? "tr" : "en";
}

function esc(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
}

/// YouTube oEmbed: başlık, kanal, kapak. Hata olursa boş döner (sayfa yine çalışır).
async function meta(kind, id, ctx) {
  const target =
    kind === "t" ? `https://www.youtube.com/watch?v=${id}` :
    kind === "p" ? `https://www.youtube.com/playlist?list=${id}` : null;
  if (!target) return {};
  const url = `https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(target)}`;
  const cache = caches.default;
  const key = new Request(url);
  let res = await cache.match(key);
  if (!res) {
    try {
      res = await fetch(url, { cf: { cacheTtl: 86400 }, signal: AbortSignal.timeout(2500) });
    } catch {
      return {};
    }
    if (!res.ok) return {};
    res = new Response(res.body, res);
    res.headers.set("cache-control", "public, max-age=86400");
    ctx.waitUntil(cache.put(key, res.clone()));
  }
  try {
    const j = await res.json();
    let title = j.title || "";
    let artist = (j.author_name || "").replace(/ - Topic$/, "");
    let thumb = j.thumbnail_url || "";
    // hqdefault 4:3 ve üstü altı siyah şeritli; varsa 16:9 büyük kapak (kare kırpınca şeritsiz).
    const vid = kind === "t" ? id : (thumb.match(/\/vi\/([A-Za-z0-9_-]{11})\//) || [])[1];
    if (vid) {
      const big = `https://i.ytimg.com/vi/${vid}/maxresdefault.jpg`;
      try {
        const h = await fetch(big, { method: "HEAD", cf: { cacheTtl: 86400, cacheEverything: true }, signal: AbortSignal.timeout(1200) });
        if (h.ok) thumb = big;
      } catch {}
    }
    return { title, artist, thumb };
  } catch {
    return {};
  }
}

function ytmUrl(kind, id) {
  if (kind === "t") return `https://music.youtube.com/watch?v=${id}`;
  if (kind === "p") return `https://music.youtube.com/playlist?list=${id}`;
  return `https://music.youtube.com/browse/${id}`;
}

const LOGO = `<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="url(#vm)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><defs><linearGradient id="vm" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#B8C4FF"/><stop offset="1" stop-color="#7C6CFF"/></linearGradient></defs><path d="M3.8 6.5L8.8 18.2L11.8 11.2M12.2 7.2A5 5 0 0 1 14.8 16.5M12.2 3.5A8.7 8.7 0 0 1 11.5 20.5"/></svg>`;

const CSS = `
:root{color-scheme:dark}
*{box-sizing:border-box}
html,body{margin:0;height:100%}
body{background:#090A0D;color:#F5F6F8;font:15px/1.5 "Plus Jakarta Sans",system-ui,-apple-system,"Segoe UI",sans-serif;display:grid;place-items:center;padding:24px;overflow-x:hidden}
.bg{position:fixed;inset:-20%;background:var(--art) center/cover;filter:blur(80px) saturate(1.3);opacity:.35;z-index:-2}
.bg::after{content:"";position:fixed;inset:0;background:radial-gradient(ellipse at 50% 30%,transparent,#090A0D 70%)}
main{width:min(420px,100%);text-align:center}
.brand{display:inline-flex;gap:8px;align-items:center;font-weight:800;letter-spacing:-.3px;color:#F5F6F8;text-decoration:none;margin-bottom:28px;opacity:.9}
.cover{width:240px;max-width:70vw;aspect-ratio:1;border-radius:18px;object-fit:cover;box-shadow:0 28px 56px #000a;background:#14161D;display:block;margin:0 auto}
.kind{margin:26px 0 4px;font-size:12px;font-weight:700;letter-spacing:.08em;text-transform:uppercase;color:#B8C4FF}
h1{margin:0;font-size:28px;line-height:1.15;letter-spacing:-.8px;font-weight:800;overflow-wrap:anywhere}
.artist{margin:6px 0 0;color:#F5F6F8a8}
.actions{display:grid;gap:10px;margin-top:28px}
.btn{display:block;padding:13px 18px;border-radius:999px;font-weight:700;text-decoration:none;transition:background .15s,transform .15s}
.btn:active{transform:scale(.98)}
.primary{background:#E4E6EB;color:#090A0D}.primary:hover{background:#fff}
.ghost{background:#ffffff12;color:#F5F6F8}.ghost:hover{background:#ffffff1f}
.note{min-height:22px;margin:16px 0 0;color:#F5F6F8a8;font-size:13.5px}
.fallback{display:none}
body.missing .fallback,body.soft .fallback{display:block}
body.missing .note{color:#FBBF24}
body.missing #open{background:#ffffff12;color:#F5F6F8}
body.missing .fallback{background:#E4E6EB;color:#090A0D}
.foot{margin-top:28px;font-size:12px;color:#F5F6F866}
.foot a{color:inherit}
@media (prefers-reduced-motion:reduce){.btn{transition:none}}
`;

function page({ l, kind, id, m }) {
  const t = T[l];
  const k = KINDS[kind];
  const uri = `vynz://${k.scheme}/${id}`;
  const kindLabel = kind === "t" ? t.track : kind === "p" ? t.playlist : t.album;
  const fallbackTitle = kind === "t" ? t.sharedTrack : kind === "p" ? t.sharedPlaylist : t.sharedAlbum;
  const title = m.title || fallbackTitle;
  const artist = m.artist || "";
  const thumb = m.thumb || (kind === "t" ? `https://i.ytimg.com/vi/${id}/hqdefault.jpg` : "");
  const ogTitle = artist ? `${title} · ${artist}` : title;
  const ytm = ytmUrl(kind, id);
  return `<!doctype html>
<html lang="${l}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>${esc(ogTitle)} — Vynz</title>
<meta name="description" content="${esc(t.listen)}">
<meta property="og:site_name" content="Vynz">
<meta property="og:type" content="${kind === "t" ? "music.song" : kind === "p" ? "music.playlist" : "music.album"}">
<meta property="og:title" content="${esc(ogTitle)}">
<meta property="og:description" content="${esc(t.listen)} · ${esc(t.tagline)}">
${thumb ? `<meta property="og:image" content="${esc(thumb)}">` : ""}
<meta name="twitter:card" content="${thumb ? "summary_large_image" : "summary"}">
<meta name="theme-color" content="#7C6CFF">
<meta name="robots" content="noindex">
<style>${CSS}</style>
</head>
<body>
${thumb ? `<div class="bg" style="--art:url('${esc(thumb)}')"></div>` : ""}
<main>
  <a class="brand" href="/" aria-label="${esc(t.home)}">${LOGO}Vynz</a>
  ${thumb ? `<img class="cover" src="${esc(thumb)}" alt="" width="240" height="240">` : ""}
  <p class="kind">${esc(kindLabel)}</p>
  <h1>${esc(title)}</h1>
  ${artist ? `<p class="artist">${esc(artist)}</p>` : ""}
  <div class="actions">
    <a class="btn primary" id="open" href="${uri}">${esc(t.open)}</a>
    <a class="btn ghost fallback" href="${DOWNLOAD}">${esc(t.get)}</a>
    <a class="btn ghost" href="${esc(ytm)}" rel="noopener">${esc(t.ytm)}</a>
  </div>
  <p class="note" id="note" aria-live="polite"></p>
  <p class="foot">${esc(t.free)} · <a href="${REPO}">GitHub</a></p>
</main>
<script>
(() => {
  const uri = ${JSON.stringify(uri)};
  const note = document.getElementById("note");
  const msg = { opening: ${JSON.stringify(t.opening)}, missing: ${JSON.stringify(t.notOpened)}, soft: ${JSON.stringify(t.ifMissing)}, mobile: ${JSON.stringify(t.mobile)} };
  const mobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
  const gecko = /Gecko\\/\\d/.test(navigator.userAgent) && !/like Gecko/.test(navigator.userAgent);
  if (mobile) { note.textContent = msg.mobile; return; }
  let left = false, timer = 0;
  const gone = () => { if (document.hidden || !document.hasFocus()) { left = true; try { localStorage.setItem("vynz-ok", "1"); } catch {} } };
  window.addEventListener("blur", gone);
  document.addEventListener("visibilitychange", gone);
  // Uygulama açılırsa tarayıcı odağı kaybeder. 2.5 sn içinde odak gitmediyse Vynz büyük ihtimalle yok;
  // "Bu bağlantı açılsın mı?" sorusu da odağı alır, o zaman uyarı çıkmaz.
  const tryOpen = () => {
    left = false;
    document.body.classList.remove("missing", "soft");
    note.textContent = msg.opening;
    clearTimeout(timer);
    location.href = uri;
    timer = setTimeout(() => {
      // Firefox/Zen "açılsın mı?" sorusunu sayfanın içinde gösterir, odak gitmez: orada kesin
      // konuşma, yalnız indirme düğmesini de göster.
      if (!left && gecko) { document.body.classList.add("soft"); note.textContent = msg.soft; }
      else if (!left) { document.body.classList.add("missing"); note.textContent = msg.missing; }
      // Odak gitse bile (ör. Windows'un "bu bağlantı için uygulama bul" penceresi) indirme yolu açık kalır.
      else { document.body.classList.add("soft"); note.textContent = msg.soft; }
    }, 2500);
  };
  document.getElementById("open").addEventListener("click", (e) => { e.preventDefault(); tryOpen(); });
  tryOpen();
})();
</script>
</body>
</html>`;
}

function home(l) {
  const t = T[l];
  return `<!doctype html>
<html lang="${l}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Vynz</title>
<meta property="og:site_name" content="Vynz">
<meta property="og:title" content="Vynz">
<meta property="og:description" content="${esc(t.tagline)}">
<meta name="theme-color" content="#7C6CFF">
<style>${CSS}</style>
</head>
<body>
<main>
  <a class="brand" href="/">${LOGO}Vynz</a>
  <h1>${esc(t.tagline)}</h1>
  <div class="actions">
    <a class="btn primary" href="${DOWNLOAD}">${esc(t.get)}</a>
    <a class="btn ghost" href="${REPO}">GitHub</a>
  </div>
  <p class="foot">${esc(t.free)}</p>
</main>
</body>
</html>`;
}

function html(body, status = 200, maxAge = 3600) {
  return new Response(body, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": `public, max-age=${maxAge}`,
      "content-security-policy": "default-src 'none'; img-src https://i.ytimg.com https://*.ggpht.com https://*.googleusercontent.com; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
      "referrer-policy": "no-referrer",
      "x-content-type-options": "nosniff",
      vary: "accept-language",
    },
  });
}

export default {
  async fetch(req, env, ctx) {
    const url = new URL(req.url);
    if (req.method !== "GET" && req.method !== "HEAD") return new Response(null, { status: 405 });
    const l = lang(req);
    if (url.pathname === "/") return html(home(l));
    if (url.pathname === "/robots.txt") return new Response("User-agent: *\nDisallow: /\n", { headers: { "content-type": "text/plain" } });
    const m = url.pathname.match(/^\/([tpa])\/([^/]+)\/?$/);
    if (!m || !KINDS[m[1]].ok(m[2])) return html(`<!doctype html><meta charset="utf-8"><title>Vynz</title><style>${CSS}</style><main><a class="brand" href="/">${LOGO}Vynz</a><h1>${esc(T[l].notFound)}</h1></main>`, 404, 300);
    // YouTube yavaşsa sayfa beklemez: süre dolunca başlıksız sayfa döner.
    const meta_ = await Promise.race([
      meta(m[1], m[2], ctx).catch(() => ({})),
      new Promise((r) => setTimeout(() => r({}), 3500)),
    ]);
    return html(page({ l, kind: m[1], id: m[2], m: meta_ }));
  },
};
