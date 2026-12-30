// Kapak indirme, önbellek ve kapaktan vurgu rengi.

use std::path::{Path, PathBuf};

pub struct Art {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Okunabilirliği ayarlanmış vurgu rengi (r, g, b).
    pub accent: (u8, u8, u8),
    /// Söz ekranı ve arka plan için önceden bulanıklaştırılmış kapak (BLUR x BLUR, opak RGBA).
    pub blur: Vec<u8>,
    /// Sıvı katman ve hale için 180° döndürülmüş, yüksek kontrastlı, kenarları radyal eriyen kapak (BLUR x BLUR).
    pub blur2: Vec<u8>,
    /// Ortam zemini için kapaktan üç renk (yalnız `load`; diğerlerinde boş anlamında siyah)
    pub palette: [(u8, u8, u8); 3],
}

pub const BLUR: u32 = 128;

fn cache_dir() -> PathBuf {
    crate::paths::cache_dir().join("covers")
}

/// Liste ve raflardaki kapak boyutu; çalan şarkı için BIG.
pub const SMALL: u32 = 160;
/// Söz ekranında kapak 440 px'e kadar çizilir; kaynak 544 px gelir, küçültülürse bulanık görünür.
pub const BIG: u32 = 544;

/// `key` önbellek dosya adı, `size` çözülecek kare boyutu (bulanık sürümler hesaplanmaz).
pub fn load(key: &str, url: &str, size: u32) -> Result<Art, String> {
    load_inner(key, url, size, false)
}

/// Çalan ve sıradaki şarkı için kapak + bulanık zemin/hale sürümleri ve ortam paleti.
pub fn load_with_blur(key: &str, url: &str, size: u32) -> Result<Art, String> {
    load_inner(key, url, size, true)
}

fn load_inner(key: &str, url: &str, size: u32, with_blur: bool) -> Result<Art, String> {
    if url.is_empty() {
        return Err("kapak yok".into());
    }
    let bytes = fetch(key, url)?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8();
    // YouTube video küçük resimlerindeki siyah bantları (letterbox) kes.
    let (x, y, w, h) = content_box(&img);
    let img = image::DynamicImage::ImageRgba8(image::imageops::crop_imm(&img, x, y, w, h).to_image());
    let img = img.resize_to_fill(size, size, image::imageops::FilterType::Triangle).to_rgba8();
    let accent = accent_of(&img);
    let (width, height) = img.dimensions();
    if !with_blur {
        return Ok(Art { rgba: img.into_raw(), width, height, accent, blur: Vec::new(), blur2: Vec::new(), palette: [(0, 0, 0); 3] });
    }
    // Bulanık kapaklar: 128x128 küçült, doygunluğu artır, açıklığı 0.18–0.72'ye sıkıştır, bulanıklaştır + titreşim.
    let mut small = image::imageops::resize(&img, BLUR, BLUR, image::imageops::FilterType::Triangle);
    let palette = crate::ambience::palette(&small, accent);
    for p in small.pixels_mut() {
        let (h, s, l) = rgb_to_hsl(p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
        let s = (s * 1.4).min(0.9);
        let l = 0.18 + l * (0.72 - 0.18);
        let (r, g, b) = hsl_to_rgb(h, s, l);
        p[0] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
        p[1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
        p[2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
        p[3] = 255;
    }
    let blurred = image::imageops::blur(&small, 10.0);
    let mut rng = crate::ambience::Rng(0xA5A5_1357);
    let mut blur = blurred.as_raw().clone();
    for p in blur.chunks_exact_mut(4) {
        for c in 0..3 {
            let d = rng.unit() - rng.unit();
            p[c] = (p[c] as f32 + d).round().clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
    // blur2: 180° döndürülmüş, aydınlatılmış, merkez 1 → kenar 0 yumuşak radyal alfa.
    // Siyah/gri ağırlıklı kapakta ortalama renk soluk kalıp zeminde kayboluyordu: soluk
    // pikseller kapağın en canlı renginin tonuna doğru boyanır (Y4).
    let vivid = halo_vivid(&palette, accent);
    // Hale işlenmemiş (doygunluğu şişirilmemiş) bulanık kapaktan: koyu/açık piksellerin
    // sahte doygunluğu ışıkta gökkuşağı lekeleri yapıyordu.
    let raw = image::imageops::blur(&image::imageops::resize(&img, BLUR, BLUR, image::imageops::FilterType::Triangle), 10.0);
    let blur2 = halo_layer(&raw, vivid, &mut rng);
    Ok(Art { rgba: img.into_raw(), width, height, accent, blur, blur2, palette })
}

/// Görseli önbellekten ya da ağdan getir (ham bayt).
fn fetch(key: &str, url: &str) -> Result<Vec<u8>, String> {
    let dir = cache_dir();
    let path = dir.join(format!("{key}.img"));
    let bytes = match std::fs::read(&path) {
        Ok(b) => {
            // Kullanıldı: süre temizliğinde silinmesin.
            if let Ok(f) = std::fs::File::options().append(true).open(&path) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
            b
        }
        Err(_) if std::fs::metadata(crate::downloads::cover_path(key)).is_ok() => {
            // İndirilmiş şarkının yanına kaydedilen kapak (çevrimdışı da görünsün)
            std::fs::read(crate::downloads::cover_path(key)).map_err(|e| e.to_string())?
        }
        Err(_) => {
            let mut resp = vynz_core::net::files().get(url).call().map_err(|e| e.to_string())?;
            let b = resp
                .body_mut()
                .with_config()
                .limit(8 * 1024 * 1024)
                .read_to_vec()
                .map_err(|e| e.to_string())?;
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&path, &b);
            b
        }
    };
    Ok(bytes)
}

/// Sanatçı sayfasının geniş afişi (kırpma yok, vurgu ve bulanıklık hesaplanmaz).
pub fn load_wide(key: &str, url: &str, w: u32, h: u32) -> Result<Art, String> {
    if url.is_empty() {
        return Err("afiş yok".into());
    }
    let bytes = fetch(key, url)?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let img = img.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgba8();
    let (width, height) = img.dimensions();
    Ok(Art { rgba: img.into_raw(), width, height, accent: (0, 0, 0), blur: Vec::new(), blur2: Vec::new(), palette: [(0, 0, 0); 3] })
}

/// Kenarlardaki neredeyse siyah satır/sütunları atlayan içerik kutusu.
fn content_box(img: &image::RgbaImage) -> (u32, u32, u32, u32) {
    let (w, h) = img.dimensions();
    let dark_row = |y: u32| (0..w).step_by(4).all(|x| {
        let p = img.get_pixel(x, y);
        (p[0] as u32 + p[1] as u32 + p[2] as u32) < 60
    });
    let dark_col = |x: u32, y0: u32, y1: u32| (y0..y1).step_by(4).all(|y| {
        let p = img.get_pixel(x, y);
        (p[0] as u32 + p[1] as u32 + p[2] as u32) < 60
    });
    let mut top = 0;
    while top < h / 3 && dark_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while bottom > h * 2 / 3 && dark_row(bottom - 1) {
        bottom -= 1;
    }
    let mut left = 0;
    while left < w / 3 && dark_col(left, top, bottom) {
        left += 1;
    }
    let mut right = w;
    while right > w * 2 / 3 && dark_col(right - 1, top, bottom) {
        right -= 1;
    }
    // Tamamen koyu kapakları bozmamak için çok küçük sonuçta orijinali kullan.
    if right - left < w / 3 || bottom - top < h / 3 {
        return (0, 0, w, h);
    }
    (left, top, right - left, bottom - top)
}

/// Doygun piksellere ağırlık veren ortalama, sonra koyu zeminde okunur aralığa çekilir.
/// Renkli piksellerin en kalabalık ton dilimi (h, s). Kapağın az bir kısmı renkliyse None: gri kapak gri kalır.
fn dominant_hue(img: &image::RgbaImage) -> Option<(f64, f64)> {
    const N: usize = 12;
    let mut bins = [[0f64; 4]; N];
    let (mut total, mut colored) = (0u32, 0u32);
    for p in img.pixels().step_by(7) {
        total += 1;
        let (r, g, b) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
        let max = r.max(g).max(b);
        let sat = if max > 0.0 { (max - r.min(g).min(b)) / max } else { 0.0 };
        if sat < 0.35 || max < 0.25 {
            continue;
        }
        colored += 1;
        let (h, _, _) = rgb_to_hsl(r, g, b);
        let w = sat * max;
        let bin = &mut bins[((h.rem_euclid(1.0) * N as f64) as usize).min(N - 1)];
        for (i, v) in [r * w, g * w, b * w, w].into_iter().enumerate() {
            bin[i] += v;
        }
    }
    if total == 0 || (colored as f64) < total as f64 * 0.15 {
        return None;
    }
    let best = bins.iter().max_by(|a, b| a[3].total_cmp(&b[3]))?;
    let (h, s, _) = rgb_to_hsl(best[0] / best[3], best[1] / best[3], best[2] / best[3]);
    Some((h, s))
}

fn accent_of(img: &image::RgbaImage) -> (u8, u8, u8) {
    let (mut r, mut g, mut b, mut w) = (0f64, 0f64, 0f64, 0f64);
    for p in img.pixels().step_by(7) {
        let (pr, pg, pb) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        let weight = 0.05 + sat * sat * max; // gri ve karanlık pikseller az sayılır
        r += pr * weight;
        g += pg * weight;
        b += pb * weight;
        w += weight;
    }
    let (mut h, mut s, _) = rgb_to_hsl(r / w, g / w, b / w);
    // Çok renkli kapakta karşıt renkler ortalamada birbirini götürüp griye düşer: baskın rengi al.
    if s < 0.20 && let Some((dh, ds)) = dominant_hue(img) {
        (h, s) = (dh, ds);
    }
    // Koyu tema: açıklık 0.68, doygunluk en az 0.45 (gri kapakta nötr kalsın)
    let s = if s < 0.12 { s } else { s.max(0.45).min(0.85) };
    let (r, g, b) = hsl_to_rgb(h, s, 0.68);
    ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// blur2: 180° döndürülmüş, ışık gibi aydınlatılmış, merkez 1 → kenar 0 yumuşak radyal alfa.
fn halo_layer(src: &image::RgbaImage, vivid: Option<(f64, f64)>, rng: &mut crate::ambience::Rng) -> Vec<u8> {
    let n = src.width() as usize;
    let mut out = vec![0u8; n * n * 4];
    let center = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let p = src.get_pixel((n - 1 - x) as u32, (n - 1 - y) as u32);
            let dx = (x as f32 - center) / center;
            let dy = (y as f32 - center) / center;
            let edge = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            let a = edge * edge * (3.0 - 2.0 * edge);
            let i = (y * n + x) * 4;
            let (r2, g2, b2) = halo_pixel(p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0, vivid);
            for (c, v) in [r2, g2, b2].into_iter().enumerate() {
                let d = rng.unit() - rng.unit();
                out[i + c] = (v as f32 * 255.0 + d).round().clamp(0.0, 255.0) as u8;
            }
            // alfa titreşimi yalnız dairenin içinde: dışarıda kalırsa kare sınır görünür
            let da = if a > 0.0 { rng.unit() - rng.unit() } else { 0.0 };
            out[i + 3] = (a * 255.0 + da).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Tek hale pikseli. Renk, ton çemberinde değil kroma düzleminde (vektör) işlenir:
/// solgun piksel kapağın canlı rengine karışırken ara tonlardan (gökkuşağı) geçmez,
/// koyu/açık pikselin yanıltıcı HSL doygunluğu yerine gerçek kroma kullanılır.
fn halo_pixel(r: f64, g: f64, b: f64, vivid: Option<(f64, f64)>) -> (f64, f64, f64) {
    const GAIN: f64 = 1.6; // kroma → çıkış doygunluğu
    let (h, _, l) = rgb_to_hsl(r, g, b);
    let c = r.max(g).max(b) - r.min(g).min(b);
    let ang = h * std::f64::consts::TAU;
    let (mut u, mut v) = (c * ang.cos(), c * ang.sin());
    if let Some((vh, vs)) = vivid {
        // Kromu C0'ın altındaki pikseller canlı renge çekilir (ağırlık soluklukla artar).
        const C0: f64 = 0.22;
        if c < C0 {
            let w = (C0 - c) / C0;
            let tc = (vs * 1.2).min(0.85) / GAIN;
            let va = vh * std::f64::consts::TAU;
            u += (tc * va.cos() - u) * w;
            v += (tc * va.sin() - v) * w;
        }
    }
    let c2 = (u * u + v * v).sqrt();
    let h2 = (v.atan2(u) / std::f64::consts::TAU).rem_euclid(1.0);
    let sat = (c2 * GAIN).min(0.9);
    // Işık gibi parlasın: açıklık 0.42–0.82 bandına; renksiz kapakta tavan alçak (beyaz sis olmasın).
    let light = if vivid.is_none() { 0.34 + l * 0.28 } else { 0.42 + l * 0.4 };
    hsl_to_rgb(h2, sat, light)
}

/// Hale için kapağın en canlı rengi (ton, doygunluk): paletten ya da vurgudan.
/// Kapakta belirgin renk yoksa None (hale beyazımsı kalır).
fn halo_vivid(palette: &[(u8, u8, u8); 3], accent: (u8, u8, u8)) -> Option<(f64, f64)> {
    palette
        .iter()
        .chain(std::iter::once(&accent))
        .map(|&(r, g, b)| rgb_to_hsl(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
        // Çok koyu ya da çok açık renklerin doygunluğu yanıltıcı: orta açıklığa yakın olan önde
        .map(|(h, s, l)| (h, s, s * (1.0 - (l - 0.5).abs() * 1.2).max(0.0)))
        .max_by(|a, b| a.2.total_cmp(&b.2))
        // Gerçekten renkli bir ton yoksa (gri/siyah-beyaz kapak) hale tarafsız kalsın;
        // hafif kâğıt/ışık tonunu "renk" sayıp abartmak kapakta olmayan bir renk üretiyordu.
        .filter(|v| v.1 >= 0.25)
        .map(|(h, s, _)| (h, s))
}

/// (Eski yöntem; yalnız karşılaştırma testinde.) Soluk pikseli canlı tona doğru çek: doygunluk 0.35'in altındaysa ton ve doygunluk
/// canlı renge karışır (ağırlık soluklukla artar).
#[cfg(test)]
fn halo_tint(h: f64, sat: f64, vivid: Option<(f64, f64)>) -> (f64, f64) {
    const FLOOR: f64 = 0.35;
    let Some((vh, vs)) = vivid else { return (h, sat) };
    if sat >= FLOOR {
        return (h, sat);
    }
    let w = (FLOOR - sat) / FLOOR;
    // tonu kısa yoldan karıştır (0..1 çember)
    let mut d = vh - h;
    if d > 0.5 {
        d -= 1.0;
    } else if d < -0.5 {
        d += 1.0;
    }
    let h2 = (h + d * w).rem_euclid(1.0);
    // hedef: kapağın kendi canlı renginin biraz üstü (uydurma doygunluk yok)
    let s2 = sat + ((vs * 1.2).min(0.85) - sat).max(0.0) * w;
    (h2, s2)
}

fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    if s == 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

/// Kapak önbelleği temizliği: `days` gündür kullanılmayanları sil, sonra toplamı `limit` baytın altına indir.
/// Listelere özel kapaklar: kullanıcı verisi, önbellek temizliği silmez.
pub fn playlist_cover_dir() -> PathBuf {
    crate::paths::data_dir().join("playlist-covers")
}

/// Liste kapağı kare boyutu (başlıkta 180 px gösterilir).
pub const PL_COVER: u32 = 320;

/// Seçilen resmi kareye kırpıp küçültür ve JPEG (q=80) olarak kendi klasörüne kaydeder; dosya adını döner.
fn save_playlist_cover_img(img: image::DynamicImage) -> Result<String, String> {
    let img = img.resize_to_fill(PL_COVER, PL_COVER, image::imageops::FilterType::Lanczos3);
    let dir = playlist_cover_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let name = format!("pl-{stamp}.jpg");
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80)
        .encode_image(&img.to_rgb8())
        .map_err(|e| format!("kodlanamadı: {e}"))?;
    std::fs::write(dir.join(&name), &buf).map_err(|e| format!("kaydedilemedi: {e}"))?;
    Ok(name)
}

/// Yedekleme için liste kapağını bellekte JPEG (q=80) baytlarına çevirir; zaten JPEG ise olduğu gibi döner.
pub fn encode_cover_jpeg(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    if raw.len() >= 3 && raw[0] == 0xFF && raw[1] == 0xD8 && raw[2] == 0xFF {
        return Ok(raw);
    }
    let img = image::load_from_memory(&raw).map_err(|e| e.to_string())?;
    let rgb = img.to_rgb8();
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

pub fn import_playlist_cover(src: &std::path::Path) -> Result<String, String> {
    let img = image::open(src).map_err(|e| format!("resim açılamadı: {e}"))?;
    save_playlist_cover_img(img)
}

/// Uzak bağlantıdaki liste kapağını indirip `playlist-covers` altına kaydeder.
pub fn import_playlist_cover_url(url: &str) -> Result<String, String> {
    let agent: ureq::Agent = vynz_core::net::agent(ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .build());
    let mut resp = agent.get(url).call().map_err(|e| format!("kapak indirilemedi: {e}"))?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("kapak okunamadı: {e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("kapak çözülemedi: {e}"))?;
    save_playlist_cover_img(img)
}

/// Kaydedilmiş liste kapağını çöz (vurgu rengiyle).
/// Eşitleme kapağın adını `.jpg` yapar; yerel dosya eski uzantısıyla (`.png`, `.webp`) kalmış olabilir.
fn playlist_cover_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let p = dir.join(name);
    if p.exists() {
        return Some(p);
    }
    ["png", "webp", "jpeg", "jpg"].iter().map(|e| p.with_extension(e)).find(|p| p.exists())
}

pub fn load_playlist_cover(name: &str) -> Result<Art, String> {
    let path = playlist_cover_path(&playlist_cover_dir(), name).ok_or("kapak dosyası yok")?;
    let img = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let accent = accent_of(&img);
    let (width, height) = img.dimensions();
    Ok(Art { rgba: img.into_raw(), width, height, accent, blur: Vec::new(), blur2: Vec::new(), palette: [(0, 0, 0); 3] })
}

pub fn remove_playlist_cover(name: &str) {
    if !name.is_empty() && !name.contains('/') && !name.contains('\\') {
        let _ = std::fs::remove_file(playlist_cover_dir().join(name));
    }
}

pub fn prune(days: u64, limit: u64) {
    let Ok(rd) = std::fs::read_dir(cache_dir()) else { return };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let t = m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        if t.elapsed().map(|d| d.as_secs() > days * 86400).unwrap_or(false) {
            let _ = std::fs::remove_file(e.path());
            continue;
        }
        files.push((e.path(), m.len(), t));
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.2);
    for (p, len, _) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halo_outside_circle_is_transparent() {
        let n = 64u32;
        let src = image::RgbaImage::from_pixel(n, n, image::Rgba([200, 60, 90, 255]));
        let out = halo_layer(&src, None, &mut crate::ambience::Rng(0xA5A5_1357));
        let c = (n as f32 - 1.0) / 2.0;
        for y in 0..n as usize {
            for x in 0..n as usize {
                let r = (((x as f32 - c) / c).powi(2) + ((y as f32 - c) / c).powi(2)).sqrt();
                if r >= 1.0 {
                    assert_eq!(out[(y * n as usize + x) * 4 + 3], 0, "({x},{y})");
                }
            }
        }
    }

    #[test]
    fn cover_found_under_old_extension() {
        let dir = std::env::temp_dir().join(format!("vynz-kapak-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pl-1.png"), b"x").unwrap();
        assert_eq!(playlist_cover_path(&dir, "pl-1.jpg"), Some(dir.join("pl-1.png")));
        assert_eq!(playlist_cover_path(&dir, "pl-2.jpg"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn hue_d(a: f64, b: f64) -> f64 {
        let d = (a - b).abs().rem_euclid(1.0);
        d.min(1.0 - d)
    }

    /// Eski hale piksel yöntemi (ton çemberinde karıştırma, şişirilmiş kaynak).
    fn old_pixel(src: [u8; 3], vivid: Option<(f64, f64)>) -> (f64, f64, f64) {
        let (h, sat, l) = rgb_to_hsl(src[0] as f64 / 255.0, src[1] as f64 / 255.0, src[2] as f64 / 255.0);
        let (h, sat) = halo_tint(h, sat, vivid);
        let light = if vivid.is_none() { 0.34 + l * 0.28 } else { 0.42 + l * 0.4 };
        hsl_to_rgb(h, (sat * 1.15).min(0.9), light)
    }

    /// Kapakta olmayan renk oranı: belirgin renkli çıkış pikseli, ne kendi kaynağının
    /// ne de kapağın canlı renginin tonuna yakın değilse "uydurma" sayılır.
    fn invented(raw: &image::RgbaImage, out: &[(f64, f64, f64)], vivid: Option<(f64, f64)>) -> f64 {
        let (mut bad, mut tot) = (0.0, 0.0);
        for (i, p) in raw.pixels().enumerate() {
            let (r, g, b) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
            let sc = r.max(g).max(b) - r.min(g).min(b);
            let (sh, _, _) = rgb_to_hsl(r, g, b);
            let (orr, og, ob) = out[i];
            let oc = orr.max(og).max(ob) - orr.min(og).min(ob);
            let (oh, _, _) = rgb_to_hsl(orr, og, ob);
            tot += 1.0;
            if oc < 0.12 {
                continue;
            }
            let near_src = sc >= 0.06 && hue_d(oh, sh) < 0.11;
            let near_viv = vivid.map(|(vh, _)| hue_d(oh, vh) < 0.11).unwrap_or(false);
            if !near_src && !near_viv {
                bad += oc;
            }
        }
        bad / tot
    }

    /// Önbellekteki kapaklarda eski/yeni haleyi karşılaştırır.
    /// VYNZ_COVERS=klasör VYNZ_HALO_OUT=klasör cargo test --release halo_rainbow_scan -- --ignored --nocapture
    #[test]
    #[ignore]
    fn halo_rainbow_scan() {
        let dir = std::env::var("VYNZ_COVERS").expect("VYNZ_COVERS");
        let outdir = std::env::var("VYNZ_HALO_OUT").ok();
        let mut rows = Vec::new();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let Ok(bytes) = std::fs::read(e.path()) else { continue };
            let Ok(img) = image::load_from_memory(&bytes) else { continue };
            let img = img.to_rgba8();
            let (x, y, w, h) = content_box(&img);
            let img = image::DynamicImage::ImageRgba8(image::imageops::crop_imm(&img, x, y, w, h).to_image())
                .resize_to_fill(160, 160, image::imageops::FilterType::Triangle)
                .to_rgba8();
            let accent = accent_of(&img);
            let mut small = image::imageops::resize(&img, BLUR, BLUR, image::imageops::FilterType::Triangle);
            let palette = crate::ambience::palette(&small, accent);
            let vivid = halo_vivid(&palette, accent);
            let raw = image::imageops::blur(&small, 10.0);
            for p in small.pixels_mut() {
                let (h, s, l) = rgb_to_hsl(p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
                let (r, g, b) = hsl_to_rgb(h, (s * 1.4).min(0.9), 0.18 + l * 0.54);
                *p = image::Rgba([(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, 255]);
            }
            let boosted = image::imageops::blur(&small, 10.0);
            let old: Vec<_> = boosted.pixels().map(|p| old_pixel([p[0], p[1], p[2]], vivid)).collect();
            let new: Vec<_> = raw.pixels().map(|p| halo_pixel(p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0, vivid)).collect();
            let so = invented(&raw, &old, vivid);
            let sn = invented(&raw, &new, vivid);
            rows.push((so, sn, e.file_name().to_string_lossy().to_string(), img, old, new));
        }
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let n = rows.len() as f64;
        let mo: f64 = rows.iter().map(|r| r.0).sum::<f64>() / n;
        let mn: f64 = rows.iter().map(|r| r.1).sum::<f64>() / n;
        let bo = rows.iter().filter(|r| r.0 > 0.02).count();
        let bn = rows.iter().filter(|r| r.1 > 0.02).count();
        println!("kapak {}: ortalama uydurma eski {:.4} yeni {:.4}; >0.02 eski {} yeni {}", rows.len(), mo, mn, bo, bn);
        for (k, r) in rows.iter().take(16).enumerate() {
            println!("{:2} {:.4} -> {:.4}  {}", k, r.0, r.1, r.2);
            if let Some(od) = &outdir {
                let b = BLUR;
                let mut canvas = image::RgbaImage::from_pixel(160 + 2 * b * 2 + 20, 256, image::Rgba([9, 10, 13, 255]));
                image::imageops::overlay(&mut canvas, &r.3, 0, 48);
                for (j, px) in [&r.4, &r.5].iter().enumerate() {
                    let big = image::RgbaImage::from_fn(b, b, |x, y| {
                        let (rr, gg, bb) = px[(y * b + x) as usize];
                        image::Rgba([(rr * 255.0) as u8, (gg * 255.0) as u8, (bb * 255.0) as u8, 255])
                    });
                    let big = image::imageops::resize(&big, b * 2, b * 2, image::imageops::FilterType::Triangle);
                    image::imageops::overlay(&mut canvas, &big, (170 + j as u32 * (b * 2 + 10)) as i64, 0);
                }
                canvas.save(format!("{od}/{k:02}.png")).unwrap();
            }
        }
    }
}

#[cfg(test)]
mod accent_tests {
    use super::*;

    #[test]
    fn multicolor_cover_is_not_gray() {
        // Mavi ve sarı yarı yarıya: ortalaması gri, baskın renk değil
        let multi = image::RgbaImage::from_fn(70, 70, |x, _| {
            if x < 38 { image::Rgba([20, 60, 230, 255]) } else { image::Rgba([240, 210, 20, 255]) }
        });
        let (r, g, b) = accent_of(&multi);
        assert!(r.max(g).max(b) - r.min(g).min(b) > 60, "{r} {g} {b}");
        let gray = image::RgbaImage::from_fn(70, 70, |x, _| {
            let v = (x * 3) as u8;
            image::Rgba([v, v, v, 255])
        });
        let (r, g, b) = accent_of(&gray);
        assert!(r.max(g).max(b) - r.min(g).min(b) < 8);
    }
}
