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

import { legalPage } from "./legal.js";
const DOWNLOAD = "https://github.com/LURIDD/vynz/releases/latest";
const REPO = "https://github.com/LURIDD/vynz";

const FULL_BACKUP_BYTES = 2 * 1024 * 1024;
const LIMITED_BACKUP_BYTES = 256 * 1024;
const DISCORD_MIN_AGE_DAYS = 60;
const BACKUP_COOLDOWN_SEC = 5 * 60;
const MAX_DAILY_NEW_BACKUPS = 500;
const SESSION_TTL = 90 * 86400;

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
    opened: "Vynz'de açıldı. Bu sekme kapanıyor…",
    canClose: "Vynz'de açıldı. Bu sekmeyi kapatabilirsin.",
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
    tagline: "YouTube Music, SoundCloud ve Spotify listeleri için hafif ve hızlı masaüstü oynatıcı.",
    free: "Ücretsiz ve açık kaynak",
    notFound: "Bu bağlantı geçersiz.",
    home: "Vynz ana sayfası",
  },
  en: {
    listen: "Listen on Vynz",
    open: "Open in Vynz",
    opening: "Opening Vynz…",
    opened: "Opened in Vynz. Closing this tab…",
    canClose: "Opened in Vynz. You can close this tab.",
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
    tagline: "A light and fast desktop player for YouTube Music, SoundCloud and Spotify playlists.",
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
.legal{max-width:560px;margin-left:auto;margin-right:auto;line-height:1.5;font-size:11px}
@media (prefers-reduced-motion:reduce){.btn{transition:none}}
`;

// Her sayfanın altında: bağımsız proje notu (hak sahipleriyle bağlantı yok, müzik barındırılmaz).
function disclaimer(l) {
  return l === "tr"
    ? `<p class="foot legal">Vynz bağımsız, ücretsiz ve açık kaynak bir projedir; Google, YouTube, SoundCloud, Spotify ya da Discord ile bağlantılı değildir ve onlar tarafından onaylanmamıştır. Hiçbir müziği barındırmaz. Adı geçen markalar sahiplerine aittir. Hak sahipleri <a href="/terms">Koşullar</a> sayfasındaki adresten ulaşabilir.</p>`
    : `<p class="foot legal">Vynz is an independent, free and open-source project. It is not affiliated with or endorsed by Google, YouTube, SoundCloud, Spotify or Discord, and it does not host any music. All trademarks belong to their owners. Rights holders can reach us via the address on the <a href="/terms">Terms</a> page.</p>`;
}

function page({ l, kind, id, m, color, origin }) {
  const t = T[l];
  const k = KINDS[kind];
  const uri = `vynz://${k.scheme}/${id}`;
  const kindLabel = kind === "t" ? t.track : kind === "p" ? t.playlist : t.album;
  const fallbackTitle = kind === "t" ? t.sharedTrack : kind === "p" ? t.sharedPlaylist : t.sharedAlbum;
  const title = m.title || fallbackTitle;
  const artist = m.artist || "";
  const thumb = m.thumb || (kind === "t" ? `https://i.ytimg.com/vi/${id}/hqdefault.jpg` : "");
  const pageTitle = artist ? `${title} · ${artist}` : title;
  const ogDesc = artist ? `${artist} · ${kindLabel}` : `${kindLabel} · ${t.listen}`;
  const accent = color && /^[0-9a-fA-F]{6}$/.test(color) ? `#${color.toUpperCase()}` : "#7C6CFF";
  const oembedUrl = `${origin}/oembed?kind=${encodeURIComponent(kind)}&id=${encodeURIComponent(id)}&title=${encodeURIComponent(title)}&artist=${encodeURIComponent(artist)}`;
  const ytm = ytmUrl(kind, id);
  return `<!doctype html>
<html lang="${l}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>${esc(pageTitle)} — Vynz</title>
<meta name="description" content="${esc(ogDesc)}">
<meta property="og:site_name" content="Vynz">
<meta property="og:type" content="${kind === "t" ? "music.song" : kind === "p" ? "music.playlist" : "music.album"}">
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(ogDesc)}">
${thumb ? `<meta property="og:image" content="${esc(thumb)}">` : ""}
<meta name="twitter:card" content="summary">
<meta name="theme-color" content="${accent}">
<link rel="alternate" type="application/json+oembed" href="${esc(oembedUrl)}" title="${esc(title)}">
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
  ${disclaimer(l)}
</main>
<script>
(() => {
  const uri = ${JSON.stringify(uri)};
  const note = document.getElementById("note");
  const msg = { opening: ${JSON.stringify(t.opening)}, missing: ${JSON.stringify(t.notOpened)}, soft: ${JSON.stringify(t.ifMissing)}, mobile: ${JSON.stringify(t.mobile)}, opened: ${JSON.stringify(t.opened)}, canClose: ${JSON.stringify(t.canClose)} };
  const mobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
  const gecko = /Gecko\\/\\d/.test(navigator.userAgent) && !/like Gecko/.test(navigator.userAgent);
  if (mobile) { note.textContent = msg.mobile; return; }
  let left = false, timer = 0, poll = 0, done = false;
  // Tek kullanımlık açılış kodu: Vynz şarkıyı açınca sunucuya bildirir, sayfa onu görünce
  // kendini kapatır. Odağa bakılmaz (Alt+Tab ya da "uygulama seç" penceresi yanlış kapatmasın).
  const rnd = new Uint8Array(16); crypto.getRandomValues(rnd);
  const nonce = btoa(String.fromCharCode(...rnd)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  const link = uri + "?n=" + nonce;
  const watch = () => {
    clearInterval(poll);
    let tries = 0;
    poll = setInterval(async () => {
      if (done || ++tries > 40) { clearInterval(poll); return; }
      try {
        const r = await fetch("/api/opened/" + nonce, { cache: "no-store" });
        if (r.status !== 200) return;
      } catch { return; }
      done = true; clearInterval(poll); clearTimeout(timer);
      document.body.classList.remove("missing", "soft");
      note.textContent = msg.opened;
      setTimeout(() => {
        window.close();
        // Tarayıcı kapatmaya izin vermediyse (dışarıdan açılmış sekme) kullanıcıya söyle.
        setTimeout(() => { note.textContent = msg.canClose; }, 400);
      }, 1500);
    }, 1000);
  };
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
    location.href = link;
    watch();
    timer = setTimeout(() => {
      if (done) return;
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
  <p class="foot"><a href="/privacy">${l === "tr" ? "Gizlilik" : "Privacy"}</a> · <a href="/terms">${l === "tr" ? "Koşullar" : "Terms"}</a></p>
  ${disclaimer(l)}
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

async function handleYtOAuth(req, env, sub) {
  if (!env.YT_CLIENT_ID || !env.YT_CLIENT_SECRET) {
    return Response.json({ error: "oauth_not_configured" }, { status: 503 });
  }
  const body = await req.json().catch(() => ({}));
  let target = "";
  let params = new URLSearchParams();
  if (sub === "code") {
    target = "https://oauth2.googleapis.com/device/code";
    params.set("client_id", env.YT_CLIENT_ID);
    params.set("scope", "https://www.googleapis.com/auth/youtube");
  } else if (sub === "token") {
    if (!body.device_code || typeof body.device_code !== "string") {
      return Response.json({ error: "invalid_request" }, { status: 400 });
    }
    target = "https://oauth2.googleapis.com/token";
    params.set("client_id", env.YT_CLIENT_ID);
    params.set("client_secret", env.YT_CLIENT_SECRET);
    params.set("device_code", body.device_code);
    params.set("grant_type", "urn:ietf:params:oauth:grant-type:device_code");
  } else if (sub === "refresh") {
    if (!body.refresh_token || typeof body.refresh_token !== "string") {
      return Response.json({ error: "invalid_request" }, { status: 400 });
    }
    target = "https://oauth2.googleapis.com/token";
    params.set("client_id", env.YT_CLIENT_ID);
    params.set("client_secret", env.YT_CLIENT_SECRET);
    params.set("refresh_token", body.refresh_token);
    params.set("grant_type", "refresh_token");
  } else {
    return new Response(null, { status: 404 });
  }
  const res = await fetch(target, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: params.toString(),
  });
  const text = await res.text();
  return new Response(text, {
    status: res.status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" },
  });
}

async function sha256Hex(text) {
  const buf = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function genHex(len) {
  const bytes = new Uint8Array(len);
  crypto.getRandomValues(bytes);
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function genSessionToken() {
  return "vynz_" + genHex(24);
}

function timingSafeEqual(a, b) {
  const ea = new TextEncoder().encode(String(a || ""));
  const eb = new TextEncoder().encode(String(b || ""));
  if (ea.length !== eb.length || ea.length === 0) return false;
  let diff = 0;
  for (let i = 0; i < ea.length; i++) diff |= ea[i] ^ eb[i];
  return diff === 0;
}

function getCookie(req, name) {
  const raw = req.headers.get("cookie") || "";
  for (const part of raw.split(";")) {
    const [k, ...rest] = part.trim().split("=");
    if (k === name) return rest.join("=");
  }
  return "";
}

function bearerToken(req) {
  const h = req.headers.get("authorization") || "";
  const m = h.match(/^Bearer\s+(.+)$/i);
  return m ? m[1].trim() : "";
}

function authDonePage(deepLink, provider, name, l) {
  const label = provider === "discord" ? "Discord" : "Google";
  const heading = l === "tr" ? `${label} ile giriş tamamlandı` : `Signed in with ${label}`;
  const sub =
    l === "tr"
      ? name
        ? `${name} olarak Vynz'e dönülüyor…`
        : "Vynz'e dönülüyor…"
      : name
        ? `Returning to Vynz as ${name}…`
        : "Returning to Vynz…";
  const btn = l === "tr" ? "Vynz'e dön" : "Return to Vynz";
  return html(
    `<!doctype html><meta charset="utf-8"><title>Vynz</title><style>${CSS}</style>
<main>
  <a class="brand" href="/">${LOGO}Vynz</a>
  <h1>${esc(heading)}</h1>
  <p style="color:#9CA3AF;margin-bottom:20px">${esc(sub)}</p>
  <div class="actions">
    <a class="btn primary" href="${esc(deepLink)}">${esc(btn)}</a>
  </div>
  <script>location.href=${JSON.stringify(deepLink)};</script>
</main>`,
    200,
    0
  );
}

function discordCreatedAtSec(discordId) {
  try {
    const ms = (BigInt(discordId) >> 22n) + 1420070400000n;
    return Math.floor(Number(ms) / 1000);
  } catch {
    return 0;
  }
}

function accountQuota(acc, nowSec) {
  if (acc.provider !== "discord") {
    return { max_bytes: FULL_BACKUP_BYTES, allow_covers: true, reason: "full", days_left: 0 };
  }
  // 2FA bilerek muaf tutulmaz: yeni hesapta saniyeler içinde açılabildiği için yaş sınırını boşa çıkarır.
  let createdAt = Number(acc.account_created_at || 0);
  if (!createdAt && typeof acc.user_key === "string" && acc.user_key.startsWith("discord:")) {
    createdAt = discordCreatedAtSec(acc.user_key.slice(8));
  }
  if (!createdAt) {
    return { max_bytes: FULL_BACKUP_BYTES, allow_covers: true, reason: "full", days_left: 0 };
  }
  const minAgeSec = DISCORD_MIN_AGE_DAYS * 86400;
  const ageSec = Math.max(0, nowSec - createdAt);
  if (ageSec >= minAgeSec) {
    return { max_bytes: FULL_BACKUP_BYTES, allow_covers: true, reason: "full", days_left: 0 };
  }
  const daysLeft = Math.max(1, Math.ceil((minAgeSec - ageSec) / 86400));
  return {
    max_bytes: LIMITED_BACKUP_BYTES,
    allow_covers: false,
    reason: "discord_new_account",
    days_left: daysLeft,
  };
}

async function createSessionForUser(env, userKey, provider, name, accountCreatedAt = 0, mfaEnabled = 0) {
  const now = Math.floor(Date.now() / 1000);
  await env.DB.prepare(
    "INSERT INTO accounts (user_key, provider, name, account_created_at, mfa_enabled, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(user_key) DO UPDATE SET name = excluded.name, account_created_at = CASE WHEN excluded.account_created_at > 0 THEN excluded.account_created_at ELSE accounts.account_created_at END, mfa_enabled = excluded.mfa_enabled, updated_at = excluded.updated_at"
  )
    .bind(userKey, provider, name, accountCreatedAt, mfaEnabled, now, now)
    .run();
  const token = genSessionToken();
  const hash = await sha256Hex(token);
  await env.DB.prepare("INSERT INTO sessions (token_hash, user_key, created_at) VALUES (?, ?, ?)")
    .bind(hash, userKey, now)
    .run();
  return token;
}

const STATE_COOKIE = "__Host-vynz_state";

function redirectWithState(targetUrl, state) {
  return new Response(null, {
    status: 302,
    headers: {
      location: targetUrl,
      "set-cookie": `${STATE_COOKIE}=${state}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=600`,
      "cache-control": "no-store",
    },
  });
}

/// Uygulamanın tek kullanımlık giriş kodu (`?app=`): çerezde taşınır, `vynz://auth` dönüşünde geri verilir.
/// Böylece uygulama yalnız kendi başlattığı girişi kabul eder. Eski sürümler göndermez.
function appNonce(url) {
  const v = url.searchParams.get("app") || "";
  return /^[0-9a-f]{32}$/.test(v) ? v : "";
}

function splitState(cookie) {
  const [state = "", app = ""] = String(cookie || "").split(".");
  return { cookieState: state, back: app ? `&state=${app}` : "" };
}

function clearStateCookie(res) {
  const headers = new Headers(res.headers);
  headers.append("set-cookie", `${STATE_COOKIE}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0`);
  return new Response(res.body, { status: res.status, headers });
}

async function handleAuth(req, env, url) {
  if (!env.DB) return new Response("DB not bound", { status: 503 });
  const origin = url.origin;
  const l = lang(req);

  if (url.pathname === "/auth/google") {
    if (!env.GOOGLE_CLIENT_ID) return new Response("Google login not configured", { status: 503 });
    const state = genHex(16);
    const p = new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID,
      redirect_uri: `${origin}/auth/google/callback`,
      response_type: "code",
      scope: "openid profile",
      prompt: "select_account",
      state,
    });
    return redirectWithState(`https://accounts.google.com/o/oauth2/v2/auth?${p}`, `${state}.${appNonce(url)}`);
  }

  if (url.pathname === "/auth/google/callback") {
    const code = url.searchParams.get("code");
    const state = url.searchParams.get("state") || "";
    const { cookieState, back } = splitState(getCookie(req, STATE_COOKIE));
    if (!code || !state || !timingSafeEqual(state, cookieState)) {
      return clearStateCookie(new Response("Invalid or expired OAuth state", { status: 400 }));
    }
    const tokRes = await fetch("https://oauth2.googleapis.com/token", {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        code,
        client_id: env.GOOGLE_CLIENT_ID,
        client_secret: env.GOOGLE_CLIENT_SECRET,
        redirect_uri: `${origin}/auth/google/callback`,
        grant_type: "authorization_code",
      }).toString(),
    });
    const tok = await tokRes.json().catch(() => ({}));
    if (!tok.access_token) return clearStateCookie(new Response("Google token exchange failed", { status: 400 }));
    const uRes = await fetch("https://www.googleapis.com/oauth2/v3/userinfo", {
      headers: { authorization: `Bearer ${tok.access_token}` },
    });
    const u = await uRes.json().catch(() => ({}));
    if (!u.sub) return clearStateCookie(new Response("Google userinfo failed", { status: 400 }));
    const name = String(u.name || "Google").slice(0, 64);
    const sessionToken = await createSessionForUser(env, `google:${u.sub}`, "google", name);
    const deep = `vynz://auth?token=${encodeURIComponent(sessionToken)}&provider=google&name=${encodeURIComponent(name)}${back}`;
    return clearStateCookie(authDonePage(deep, "google", name, l));
  }

  if (url.pathname === "/auth/discord") {
    if (!env.DISCORD_CLIENT_ID) return new Response("Discord login not configured", { status: 503 });
    const state = genHex(16);
    const p = new URLSearchParams({
      client_id: env.DISCORD_CLIENT_ID,
      redirect_uri: `${origin}/auth/discord/callback`,
      response_type: "code",
      scope: "identify",
      state,
    });
    return redirectWithState(`https://discord.com/oauth2/authorize?${p}`, `${state}.${appNonce(url)}`);
  }

  if (url.pathname === "/auth/discord/callback") {
    const code = url.searchParams.get("code");
    const state = url.searchParams.get("state") || "";
    const { cookieState, back } = splitState(getCookie(req, STATE_COOKIE));
    if (!code || !state || !timingSafeEqual(state, cookieState)) {
      return clearStateCookie(new Response("Invalid or expired OAuth state", { status: 400 }));
    }
    const tokRes = await fetch("https://discord.com/api/oauth2/token", {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        code,
        client_id: env.DISCORD_CLIENT_ID,
        client_secret: env.DISCORD_CLIENT_SECRET,
        redirect_uri: `${origin}/auth/discord/callback`,
        grant_type: "authorization_code",
      }).toString(),
    });
    const tok = await tokRes.json().catch(() => ({}));
    if (!tok.access_token) return clearStateCookie(new Response("Discord token exchange failed", { status: 400 }));
    const uRes = await fetch("https://discord.com/api/users/@me", {
      headers: { authorization: `Bearer ${tok.access_token}` },
    });
    const u = await uRes.json().catch(() => ({}));
    if (!u.id) return clearStateCookie(new Response("Discord userinfo failed", { status: 400 }));
    const name = String(u.global_name || u.username || "Discord").slice(0, 64);
    const accountCreatedAt = discordCreatedAtSec(u.id);
    const mfaEnabled = 0; // 2FA durumu kota için kullanılmaz, saklanmaz.
    const sessionToken = await createSessionForUser(env, `discord:${u.id}`, "discord", name, accountCreatedAt, mfaEnabled);
    const deep = `vynz://auth?token=${encodeURIComponent(sessionToken)}&provider=discord&name=${encodeURIComponent(name)}${back}`;
    return clearStateCookie(authDonePage(deep, "discord", name, l));
  }

  return new Response(null, { status: 404 });
}

async function resolveSession(req, env) {
  const token = bearerToken(req);
  if (!token || token.length < 16) return null;
  const hash = await sha256Hex(token);
  const cutoff = Math.floor(Date.now() / 1000) - SESSION_TTL;
  return env.DB.prepare(
    "SELECT s.token_hash, a.user_key, a.provider, a.name, a.account_created_at, a.mfa_enabled FROM sessions s JOIN accounts a ON a.user_key = s.user_key WHERE s.token_hash = ? AND s.created_at >= ?"
  )
    .bind(hash, cutoff)
    .first();
}

async function handleSyncApi(req, env, path) {
  if (!env.DB) return Response.json({ error: "db_not_bound" }, { status: 503 });
  const now = Math.floor(Date.now() / 1000);

  if (path === "/api/account/me" && req.method === "GET") {
    const acc = await resolveSession(req, env);
    if (!acc) return Response.json({ error: "unauthorized" }, { status: 401 });
    const b = await env.DB.prepare("SELECT updated_at, bytes FROM backups WHERE user_key = ?").bind(acc.user_key).first();
    const quota = accountQuota(acc, now);
    return Response.json(
      {
        provider: acc.provider,
        name: acc.name,
        has_backup: !!b,
        updated_at: b?.updated_at || 0,
        bytes: b?.bytes || 0,
        max_bytes: quota.max_bytes,
        allow_covers: quota.allow_covers,
        quota_reason: quota.reason,
        days_left: quota.days_left,
      },
      { headers: { "cache-control": "no-store" } }
    );
  }

  if (path === "/api/account/logout" && req.method === "POST") {
    const acc = await resolveSession(req, env);
    if (acc) {
      await env.DB.prepare("DELETE FROM sessions WHERE token_hash = ?").bind(acc.token_hash).run();
    }
    return Response.json({ ok: true }, { headers: { "cache-control": "no-store" } });
  }

  if (path === "/api/account" && req.method === "DELETE") {
    const acc = await resolveSession(req, env);
    if (!acc) return Response.json({ error: "unauthorized" }, { status: 401 });
    await env.DB.batch([
      env.DB.prepare("DELETE FROM backups WHERE user_key = ?").bind(acc.user_key),
      env.DB.prepare("DELETE FROM sessions WHERE user_key = ?").bind(acc.user_key),
      env.DB.prepare("DELETE FROM accounts WHERE user_key = ?").bind(acc.user_key),
    ]);
    return Response.json({ ok: true }, { headers: { "cache-control": "no-store" } });
  }

  if (path === "/api/account/backup") {
    const acc = await resolveSession(req, env);
    if (!acc) return Response.json({ error: "unauthorized" }, { status: 401 });

    if (req.method === "PUT") {
      const existing = await env.DB.prepare("SELECT created_at, updated_at FROM backups WHERE user_key = ?")
        .bind(acc.user_key)
        .first();
      if (existing && now - existing.updated_at < BACKUP_COOLDOWN_SEC) {
        const retryAfter = Math.max(1, BACKUP_COOLDOWN_SEC - (now - existing.updated_at));
        return Response.json(
          { error: "rate_limited", retry_after: retryAfter },
          { status: 429, headers: { "retry-after": String(retryAfter), "cache-control": "no-store" } }
        );
      }
      if (!existing) {
        const dayStart = now - (now % 86400);
        const daily = await env.DB.prepare("SELECT COUNT(*) AS n FROM backups WHERE created_at >= ?")
          .bind(dayStart)
          .first();
        if ((daily?.n || 0) >= MAX_DAILY_NEW_BACKUPS) {
          return Response.json(
            {
              error: "daily_limit_reached",
              message: "Günlük yeni bulut yedeği sınırına ulaşıldı; yarın tekrar deneyebilir veya yerel yedek alabilirsin.",
            },
            { status: 503, headers: { "cache-control": "no-store" } }
          );
        }
      }
      const raw = await req.text();
      const rawLen = new TextEncoder().encode(raw).byteLength;
      if (rawLen > FULL_BACKUP_BYTES + 262144) {
        return Response.json({ error: "payload_too_large" }, { status: 413, headers: { "cache-control": "no-store" } });
      }
      let parsed;
      try {
        parsed = JSON.parse(raw);
      } catch {
        return Response.json({ error: "invalid_json" }, { status: 400, headers: { "cache-control": "no-store" } });
      }
      const quota = accountQuota(acc, now);
      let finalRaw = raw;
      let strippedCovers = false;
      if (!quota.allow_covers && parsed && typeof parsed === "object" && parsed.playlist_covers && Object.keys(parsed.playlist_covers).length > 0) {
        delete parsed.playlist_covers;
        finalRaw = JSON.stringify(parsed);
        strippedCovers = true;
      }
      const byteLen = new TextEncoder().encode(finalRaw).byteLength;
      if (byteLen > quota.max_bytes) {
        return Response.json(
          { error: "payload_too_large", max_bytes: quota.max_bytes, allow_covers: quota.allow_covers },
          { status: 413, headers: { "cache-control": "no-store" } }
        );
      }
      await env.DB.prepare(
        "INSERT INTO backups (user_key, payload, bytes, created_at, updated_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT(user_key) DO UPDATE SET payload = excluded.payload, bytes = excluded.bytes, updated_at = excluded.updated_at"
      )
        .bind(acc.user_key, finalRaw, byteLen, now, now)
        .run();
      await env.DB.prepare("UPDATE accounts SET updated_at = ? WHERE user_key = ?").bind(now, acc.user_key).run();
      return Response.json(
        { ok: true, updated_at: now, bytes: byteLen, covers_stripped: strippedCovers },
        { headers: { "cache-control": "no-store" } }
      );
    }

    if (req.method === "GET") {
      const row = await env.DB.prepare("SELECT payload, updated_at FROM backups WHERE user_key = ?").bind(acc.user_key).first();
      if (!row) return Response.json({ error: "no_backup" }, { status: 404 });
      return Response.json(
        { provider: acc.provider, name: acc.name || "", updated_at: row.updated_at, payload: JSON.parse(row.payload) },
        { headers: { "cache-control": "no-store" } }
      );
    }
    return new Response(null, { status: 405 });
  }

  // Paylaşım sayfası sekmesinin kapanması için: Vynz bağlantıyı açınca kodu bildirir.
  const opened = path.match(/^\/api\/opened\/([A-Za-z0-9_-]{16,64})$/);
  if (opened && env.DB) {
    if (req.method === "POST") {
      await env.DB.prepare("INSERT OR IGNORE INTO opened (n, at) VALUES (?, ?)").bind(opened[1], Math.floor(Date.now() / 1000)).run();
      return new Response(null, { status: 204 });
    }
    if (req.method === "GET") {
      const row = await env.DB.prepare("SELECT 1 FROM opened WHERE n = ?").bind(opened[1]).first();
      return new Response(row ? "1" : "", { status: row ? 200 : 404, headers: { "cache-control": "no-store" } });
    }
  }
  if (path === "/api/ping" && req.method === "POST") {
    const body = await req.json().catch(() => ({}));
    const id = String(body.id || "").trim();
    const version = String(body.version || "").trim().slice(0, 24);
    const os = String(body.os || "").trim().slice(0, 16);
    if (!/^[a-f0-9]{64}$/i.test(id) || !version || !os) {
      return Response.json({ error: "invalid_ping" }, { status: 400 });
    }
    await env.DB.prepare(
      "INSERT INTO installs (id_hash, version, os, first_seen, last_seen) VALUES (?, ?, ?, ?, ?) ON CONFLICT(id_hash) DO UPDATE SET version = excluded.version, os = excluded.os, last_seen = excluded.last_seen"
    )
      .bind(id.toLowerCase(), version, os, now, now)
      .run();
    return Response.json({ ok: true }, { headers: { "cache-control": "no-store" } });
  }

  if (path === "/api/admin/stats" && req.method === "GET") {
    if (!env.ADMIN_SECRET || !timingSafeEqual(bearerToken(req), env.ADMIN_SECRET)) {
      return Response.json({ error: "forbidden" }, { status: 403 });
    }
    const [tot, dau, wau, mau, accs, byOs, byVer] = await Promise.all([
      env.DB.prepare("SELECT COUNT(*) AS n FROM installs").first(),
      env.DB.prepare("SELECT COUNT(*) AS n FROM installs WHERE last_seen >= ?").bind(now - 86400).first(),
      env.DB.prepare("SELECT COUNT(*) AS n FROM installs WHERE last_seen >= ?").bind(now - 7 * 86400).first(),
      env.DB.prepare("SELECT COUNT(*) AS n FROM installs WHERE last_seen >= ?").bind(now - 30 * 86400).first(),
      env.DB.prepare("SELECT COUNT(*) AS n FROM accounts").first(),
      env.DB.prepare("SELECT os, COUNT(*) AS n FROM installs WHERE last_seen >= ? GROUP BY os").bind(now - 30 * 86400).all(),
      env.DB.prepare("SELECT version, COUNT(*) AS n FROM installs WHERE last_seen >= ? GROUP BY version ORDER BY n DESC").bind(now - 30 * 86400).all(),
    ]);
    return Response.json(
      {
        total_installs: tot?.n || 0,
        dau_24h: dau?.n || 0,
        wau_7d: wau?.n || 0,
        mau_30d: mau?.n || 0,
        cloud_accounts: accs?.n || 0,
        by_os_30d: byOs?.results || [],
        by_version_30d: byVer?.results || [],
      },
      { headers: { "cache-control": "no-store" } }
    );
  }

  return new Response(null, { status: 404 });
}

export default {
  async fetch(req, env, ctx) {
    const url = new URL(req.url);
    if (url.pathname.startsWith("/auth/")) {
      return handleAuth(req, env, url);
    }
    if (url.pathname.startsWith("/api/")) {
      return handleSyncApi(req, env, url.pathname);
    }
    const ytMatch = url.pathname.match(/^\/yt-oauth\/(code|token|refresh)$/);
    if (ytMatch && req.method === "POST") {
      return handleYtOAuth(req, env, ytMatch[1]);
    }
    if (req.method !== "GET" && req.method !== "HEAD") return new Response(null, { status: 405 });
    const l = lang(req);
    if (url.pathname === "/") return html(home(l));
    if (url.pathname === "/privacy" || url.pathname === "/terms") {
      const ql = url.searchParams.get("lang");
      const ll = ql === "tr" || ql === "en" ? ql : l;
      return html(legalPage(url.pathname.slice(1), ll, CSS, LOGO));
    }
    if (url.pathname === "/robots.txt") return new Response("User-agent: *\nDisallow: /\n", { headers: { "content-type": "text/plain" } });
    if (url.pathname === "/oembed") {
      const title = (url.searchParams.get("title") || "Vynz").slice(0, 140);
      const artist = (url.searchParams.get("artist") || "").slice(0, 100);
      return Response.json(
        {
          version: "1.0",
          type: "link",
          provider_name: "Vynz",
          provider_url: url.origin,
          author_name: artist || "Vynz",
          title,
        },
        { headers: { "cache-control": "public, max-age=86400" } }
      );
    }
    const m = url.pathname.match(/^\/([tpa])\/([^/]+)\/?$/);
    if (!m || !KINDS[m[1]].ok(m[2])) return html(`<!doctype html><meta charset="utf-8"><title>Vynz</title><style>${CSS}</style><main><a class="brand" href="/">${LOGO}Vynz</a><h1>${esc(T[l].notFound)}</h1></main>`, 404, 300);
    // YouTube yavaşsa sayfa beklemez: süre dolunca başlıksız sayfa döner.
    const meta_ = await Promise.race([
      meta(m[1], m[2], ctx).catch(() => ({})),
      new Promise((r) => setTimeout(() => r({}), 3500)),
    ]);
    return html(page({ l, kind: m[1], id: m[2], m: meta_, color: url.searchParams.get("c") || "", origin: url.origin }));
  },

  async scheduled(event, env, ctx) {
    if (!env.DB) return;
    const cutoff = Math.floor(Date.now() / 1000) - SESSION_TTL;
    await env.DB.prepare("DELETE FROM sessions WHERE created_at < ?").bind(cutoff).run();
    await env.DB.prepare("DELETE FROM opened WHERE at < ?").bind(Math.floor(Date.now() / 1000) - 3600).run();
  },
};
