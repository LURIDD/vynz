# Vynz paylaşım sayfası

Cloudflare Worker. `/t/<videoId>`, `/p/<listId>`, `/a/<browseId>` adreslerinde Discord önizlemesi
(OpenGraph) üretir ve tarayıcıda `vynz://` ile Vynz'i açmayı dener; açılmazsa indirme ve
YouTube Music bağlantısı gösterir. Vynz'deki adres kökü `src/share.rs` içindeki `SHARE_BASE`.

    npx wrangler dev       # yerelde http://127.0.0.1:8787
    npx wrangler deploy    # yayınla
