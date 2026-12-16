// B13A: Söz alıntı kartı üretici (1080 px genişlik, yükseklik metne göre 675–1350; PNG / RGBA).
// Kapak rengiyle degrade zemin, yuvarlatılmış kapak, 1–3 satır söz, şarkı/sanatçı ve küçük Vynz logosu.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont};
use image::{imageops, DynamicImage, Rgba, RgbaImage};

pub const CARD_W: u32 = 1080;
pub const CARD_H: u32 = 1350;

static FONT_DISPLAY: &[u8] = include_bytes!("../ui/fonts/PlusJakartaSans.ttf");
static FONT_SANS: &[u8] = include_bytes!("../ui/fonts/Manrope.ttf");

/// Değişken yazı tipinden belirli ağırlıkta örnek (arayüzdeki font-weight ile aynı).
fn weighted(data: &'static [u8], wght: f32) -> FontRef<'static> {
    let mut f = FontRef::try_from_slice(data).expect("gömülü yazı tipi");
    f.set_variation(b"wght", wght);
    f
}

/// Söz satırları ve başlık: Plus Jakarta Sans 800 (sözler ekranıyla aynı).
fn display_font() -> &'static FontRef<'static> {
    static F: OnceLock<FontRef<'static>> = OnceLock::new();
    F.get_or_init(|| weighted(FONT_DISPLAY, 800.0))
}

/// "Vynz" yazısı: Plus Jakarta Sans 700.
fn display_mid_font() -> &'static FontRef<'static> {
    static F: OnceLock<FontRef<'static>> = OnceLock::new();
    F.get_or_init(|| weighted(FONT_DISPLAY, 700.0))
}

/// Sanatçı: Manrope 500.
fn sans_font() -> &'static FontRef<'static> {
    static F: OnceLock<FontRef<'static>> = OnceLock::new();
    F.get_or_init(|| weighted(FONT_SANS, 500.0))
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    (lerp_u8(a.0, b.0, t), lerp_u8(a.1, b.1, t), lerp_u8(a.2, b.2, t))
}

fn blend_px(dst: &mut Rgba<u8>, src: Rgba<u8>) {
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.001 {
        return;
    }
    if sa >= 0.999 {
        *dst = src;
        return;
    }
    let inv = 1.0 - sa;
    dst[0] = (src[0] as f32 * sa + dst[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[1] = (src[1] as f32 * sa + dst[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[2] = (src[2] as f32 * sa + dst[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[3] = 255;
}

fn draw_rounded_cover(canvas: &mut RgbaImage, cover_rgba: &[u8], cw: u32, ch: u32, dx: i32, dy: i32, size: u32, radius: f32) {
    let Some(src) = RgbaImage::from_raw(cw, ch, cover_rgba.to_vec()) else { return };
    let resized = DynamicImage::ImageRgba8(src)
        .resize_to_fill(size, size, imageops::FilterType::CatmullRom)
        .to_rgba8();

    // Yumuşak gölge
    let pad = 28i32;
    for sy in -pad..(size as i32 + pad) {
        for sx in -pad..(size as i32 + pad) {
            let px = dx + sx;
            let py = dy + sy + 6;
            if px < 0 || py < 0 || px >= canvas.width() as i32 || py >= canvas.height() as i32 {
                continue;
            }
            let dist = rounded_rect_sdf(sx as f32, sy as f32, size as f32, size as f32, radius);
            if dist > 0.0 && dist < pad as f32 {
                let a = (1.0 - dist / pad as f32).powi(2) * 0.20;
                let dst = canvas.get_pixel_mut(px as u32, py as u32);
                blend_px(dst, Rgba([0, 0, 0, (a * 255.0) as u8]));
            }
        }
    }

    // Yuvarlatılmış kapak
    for sy in 0..size {
        for sx in 0..size {
            let px = dx + sx as i32;
            let py = dy + sy as i32;
            if px < 0 || py < 0 || px >= canvas.width() as i32 || py >= canvas.height() as i32 {
                continue;
            }
            let dist = rounded_rect_sdf(sx as f32 + 0.5, sy as f32 + 0.5, size as f32, size as f32, radius);
            if dist > 1.0 {
                continue;
            }
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            let mut p = *resized.get_pixel(sx, sy);
            p[3] = (p[3] as f32 * cov).round() as u8;
            blend_px(canvas.get_pixel_mut(px as u32, py as u32), p);
        }
    }
}

fn rounded_rect_sdf(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = x - w * 0.5;
    let cy = y - h * 0.5;
    let qx = cx.abs() - (w * 0.5 - r);
    let qy = cy.abs() - (h * 0.5 - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn text_width(font: &FontRef<'_>, scale: PxScale, text: &str) -> f32 {
    let sf = font.as_scaled(scale);
    let mut w = 0.0f32;
    let mut prev = None;
    for c in text.chars() {
        let g = sf.glyph_id(c);
        if let Some(p) = prev {
            w += sf.kern(p, g);
        }
        w += sf.h_advance(g);
        prev = Some(g);
    }
    w
}

fn wrap_text(font: &FontRef<'_>, scale: PxScale, text: &str, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && text_width(font, scale, &cand) > max_w {
            out.push(cur);
            cur = word.to_string();
        } else {
            cur = cand;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn elide_text(font: &FontRef<'_>, scale: PxScale, text: &str, max_w: f32) -> String {
    if text_width(font, scale, text) <= max_w {
        return text.to_string();
    }
    let mut s = String::new();
    for c in text.chars() {
        let cand = format!("{s}{c}…");
        if text_width(font, scale, &cand) > max_w {
            break;
        }
        s.push(c);
    }
    if s.is_empty() { "…".into() } else { format!("{s}…") }
}

fn draw_text(canvas: &mut RgbaImage, font: &FontRef<'_>, scale: PxScale, x: f32, baseline_y: f32, text: &str, color: [u8; 4]) {
    let sf = font.as_scaled(scale);
    let mut pen_x = x;
    let mut prev = None;
    for c in text.chars() {
        let gid = sf.glyph_id(c);
        if let Some(p) = prev {
            pen_x += sf.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline_y));
        if let Some(og) = font.outline_glyph(glyph) {
            let bb = og.px_bounds();
            let bx = bb.min.x.floor() as i32;
            let by = bb.min.y.floor() as i32;
            og.draw(|gx, gy, cov| {
                let px = bx + gx as i32;
                let py = by + gy as i32;
                if px >= 0 && py >= 0 && px < canvas.width() as i32 && py < canvas.height() as i32 {
                    let a = ((cov * color[3] as f32).round() as u32).min(255) as u8;
                    if a > 0 {
                        blend_px(canvas.get_pixel_mut(px as u32, py as u32), Rgba([color[0], color[1], color[2], a]));
                    }
                }
            });
        }
        pen_x += sf.h_advance(gid);
        prev = Some(gid);
    }
}

/// Vynz logosu (ui/theme.slint `Icons.logo`, 24×24 görünüm kutusu, yuvarlak uçlu çizgi).
const LOGO_PATH: &str = "M 3.8 6.5 L 8.8 18.2 L 11.8 11.2 M 12.2 7.2 A 5 5 0 0 1 14.8 16.5 M 12.2 3.5 A 8.7 8.7 0 0 1 11.5 20.5";

/// Logoyu `size` px kareye, önizlemedeki gibi (16 px kutuda 1.8 px çizgi) çizer.
fn draw_logo(canvas: &mut RgbaImage, x: f32, y: f32, size: f32, color: [u8; 4]) {
    use resvg::{tiny_skia, usvg};
    let stroke = 1.8 * 24.0 / 16.0;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{LOGO_PATH}" fill="none" stroke="#ffffff" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
    );
    let Ok(tree) = usvg::Tree::from_str(&svg, &usvg::Options::default()) else { return };
    let px = size.round().max(1.0) as u32;
    let Some(mut pm) = tiny_skia::Pixmap::new(px, px) else { return };
    let k = px as f32 / 24.0;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    for (i, p) in pm.pixels().iter().enumerate() {
        let a = p.alpha();
        if a == 0 {
            continue;
        }
        let cx = x.round() as i32 + (i as u32 % px) as i32;
        let cy = y.round() as i32 + (i as u32 / px) as i32;
        if cx < 0 || cy < 0 || cx >= canvas.width() as i32 || cy >= canvas.height() as i32 {
            continue;
        }
        let al = (a as u32 * color[3] as u32 / 255) as u8;
        blend_px(canvas.get_pixel_mut(cx as u32, cy as u32), Rgba([color[0], color[1], color[2], al]));
    }
}

/// Slint `Color::darker(f)`: HSV parlaklığı `1 + f` ile bölünür.
fn darker(c: (u8, u8, u8), f: f32) -> (u8, u8, u8) {
    let k = 1.0 / (1.0 + f);
    ((c.0 as f32 * k).round() as u8, (c.1 as f32 * k).round() as u8, (c.2 as f32 * k).round() as u8)
}

/// CSS/Slint font-size (em) karşılığı ab_glyph ölçeği.
fn em(font: &FontRef<'_>, px: f32) -> PxScale {
    font.pt_to_px_scale(px).unwrap_or(PxScale::from(px * 1.3))
}

/// Satırın yazı yüksekliği bilgisi: (yükselen, inen) piksel.
fn v_metrics(font: &FontRef<'_>, scale: PxScale) -> (f32, f32) {
    let sf = font.as_scaled(scale);
    (sf.ascent(), -sf.descent())
}

/// Kart düzeni uygulamadaki önizlemenin birebir büyütülmüş hâlidir (412 px genişlik → 1080 px).
pub fn render(
    lines: &[String],
    title: &str,
    artist: &str,
    cover: Option<(&[u8], u32, u32)>,
    colors: [(u8, u8, u8); 3],
) -> RgbaImage {
    const K: f32 = CARD_W as f32 / 412.0;
    let w = CARD_W as f32;
    let pad = 24.0 * K;
    let gap = 34.0 * K;
    let disp = display_font();
    let sans = sans_font();
    let cov = (48.0 * K).round() as u32;
    let foot_h = 16.0 * K;

    // 1) Önce söz bloğunun yerleşimi: kart yüksekliği metne göre belirlenir.
    //    Kısa alıntıda yatay/kare, uzunda en çok 4:5 (CARD_H); sığmazsa yazı küçülür.
    let fixed = pad + cov as f32 + gap + gap + foot_h + pad;
    let max_text = CARD_H as f32 - fixed;
    let max_w = w - 2.0 * pad;
    let paras: Vec<&str> = lines.iter().take(3).map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let mut px = 20.0 * K;
    let (sc, asc, lh, wrapped, total) = loop {
        let sc = em(disp, px);
        let (asc, desc) = v_metrics(disp, sc);
        let lh = (asc + desc) * 1.08;
        let wrapped: Vec<Vec<String>> = paras.iter().map(|p| wrap_text(disp, sc, p, max_w)).collect();
        let n: usize = wrapped.iter().map(|w| w.len()).sum();
        let total = n as f32 * lh + wrapped.len().saturating_sub(1) as f32 * 8.0 * K;
        if total <= max_text || px < 18.0 {
            break (sc, asc, lh, wrapped, total);
        }
        px *= 0.92;
    };
    // En az 1080×675 (16:10): tek kısa satırda da kart oranlı kalsın.
    let h = (fixed + total).max(w * 0.625).min(CARD_H as f32).round();
    let mut img = RgbaImage::new(CARD_W, h as u32);

    // 2) 135° degrade: amb1.darker(0.35) → amb2.darker(0.55) %55 → #121118
    let s0 = darker(colors[0], 0.35);
    let s1 = darker(colors[1], 0.55);
    let s2 = (0x12, 0x11, 0x18);
    let len = (w + h) * std::f32::consts::FRAC_1_SQRT_2;
    for y in 0..img.height() {
        for x in 0..CARD_W {
            let dx = x as f32 - w / 2.0;
            let dy = y as f32 - h / 2.0;
            let t = (((dx + dy) * std::f32::consts::FRAC_1_SQRT_2) / len + 0.5).clamp(0.0, 1.0);
            let c = if t < 0.55 { mix_rgb(s0, s1, t / 0.55) } else { mix_rgb(s1, s2, (t - 0.55) / 0.45) };
            img.put_pixel(x, y, Rgba([c.0, c.1, c.2, 255]));
        }
    }

    // 3) Üst: kapak 48 px + başlık (800) / sanatçı
    let mut text_x = pad;
    if let Some((rgba, cw, ch)) = cover {
        draw_rounded_cover(&mut img, rgba, cw, ch, pad as i32, pad as i32, cov, 8.0 * K);
        text_x = pad + cov as f32 + 12.0 * K;
    }
    let meta_w = w - text_x - pad;
    let t_sc = em(disp, 14.0 * K);
    let a_sc = em(sans, 12.0 * K);
    let (ta, td) = v_metrics(disp, t_sc);
    let (aa, ad) = v_metrics(sans, a_sc);
    let block = ta + td + 2.0 * K + aa + ad;
    let top = pad + (cov as f32 - block) / 2.0;
    draw_text(&mut img, disp, t_sc, text_x, top + ta, &elide_text(disp, t_sc, title, meta_w), [255, 255, 255, 255]);
    draw_text(&mut img, sans, a_sc, text_x, top + ta + td + 2.0 * K + aa, &elide_text(sans, a_sc, artist, meta_w), [255, 255, 255, 0xb3]);

    // 4) Alt: Vynz logosu + yazı
    let foot_top = h - pad - foot_h;
    draw_logo(&mut img, pad, foot_top, foot_h, [255, 255, 255, 0xcc]);
    let v_sc = em(display_mid_font(), 12.0 * K);
    let (va, vd) = v_metrics(display_mid_font(), v_sc);
    draw_text(&mut img, display_mid_font(), v_sc, pad + foot_h + 6.0 * K, foot_top + (foot_h - va - vd) / 2.0 + va, "Vynz", [255, 255, 255, 0xcc]);

    // 5) Söz satırları: başlık ile alt bilgi arasında dikey ortalı
    let area_top = pad + cov as f32 + gap;
    let area_bot = foot_top - gap;
    let mut y = area_top + ((area_bot - area_top) - total).max(0.0) / 2.0;
    for (i, ws) in wrapped.iter().enumerate() {
        if i > 0 {
            y += 8.0 * K;
        }
        for line in ws {
            draw_text(&mut img, disp, sc, pad, y + asc, line, [255, 255, 255, 255]);
            y += lh;
        }
    }

    img
}

/// Varsayılan kayıt klasörü: `~/Pictures/Vynz/` (Windows'ta `Resimler\Vynz`).
pub fn default_save_dir() -> PathBuf {
    dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Vynz")
}

/// `dir/ad.png` doluysa `ad (2).png`, `ad (3).png`… döner.
pub fn unique_path(dir: &std::path::Path, fname: &str) -> PathBuf {
    let first = dir.join(fname);
    if !first.exists() {
        return first;
    }
    let stem = fname.strip_suffix(".png").unwrap_or(fname);
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).png")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Dosya sistemi güvenli dosya adı (`sanatçı - şarkı.png`).
pub fn default_filename(artist: &str, title: &str) -> String {
    let raw = match (artist.trim().is_empty(), title.trim().is_empty()) {
        (false, false) => format!("{} - {}", artist.trim(), title.trim()),
        (true, false) => title.trim().to_string(),
        (false, true) => artist.trim().to_string(),
        (true, true) => "vynz-alinti".to_string(),
    };
    let clean: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed: String = clean.chars().take(110).collect();
    let base = trimmed.trim_matches(['.', ' ']);
    if base.is_empty() {
        "vynz-alinti.png".to_string()
    } else {
        format!("{base}.png")
    }
}

pub fn save_png(img: &RgbaImage, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("klasör oluşturulamadı: {e}"))?;
    }
    img.save_with_format(path, image::ImageFormat::Png).map_err(|e| format!("PNG yazılamadı: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_1080x1350_quote_card() {
        let lines = vec![
            "Gecenin içinde parlayan o sessiz ışık".to_string(),
            "Bir gün mutlaka yolumuzu aydınlatacak".to_string(),
        ];
        let cover = vec![180u8; 64 * 64 * 4];
        let img = render(&lines, "Gece Yarısı", "Vynz Test", Some((&cover, 64, 64)), [(92, 108, 178), (120, 88, 72), (32, 28, 38)]);
        assert_eq!(img.width(), CARD_W);
        assert!(img.height() >= 675 && img.height() <= CARD_H);
        // Merkezde ve köşede tamamen boş/şeffaf olmamalı
        assert_eq!(img.get_pixel(10, 10)[3], 255);
        assert_eq!(img.get_pixel(540, img.height() / 2)[3], 255);
        if let Ok(out) = std::env::var("VYNZ_QUOTE_SAMPLE") {
            save_png(&img, std::path::Path::new(&out)).unwrap();
        }
    }

    #[test]
    fn sanitizes_filename() {
        assert_eq!(default_filename("AC/DC", "Back: In *Black*"), "AC_DC - Back_ In _Black_.png");
        assert_eq!(default_filename("", ""), "vynz-alinti.png");
    }
}
