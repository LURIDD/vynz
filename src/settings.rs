// Kullanıcı ayarları: ~/.config/vynz/settings.json

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Seçenek listeleri arayüzdeki düğmelerle aynı sırada.
pub const CACHE_GB: [f32; 5] = [0.0, 1.0, 2.0, 5.0, 10.0];
pub const READAHEAD_SECS: [u32; 4] = [30, 60, 120, 0]; // 0 = sınırsız
/// Arka plan indirme hız sınırı (KB/sn; 0 = sınırsız).
pub const DOWNLOAD_KBPS: [u32; 4] = [256, 512, 1024, 0];
/// Dinlenmeyen şarkıların önbellekte kalma süresi (gün; 0 = süresiz).
pub const KEEP_DAYS: [u32; 4] = [14, 30, 90, 0];
/// Çapraz geçiş süresi (sn; 0 = kapalı).
/// Değişirse ui/app.slint içindeki `fade-s` de değişmeli (Sıradaki kartının zamanı).
pub const CROSSFADE_SECS: [u32; 5] = [0, 3, 5, 8, 12];
/// Ekolayzır hazır ayarları (ad, EQ_BANDS sırasıyla dB). Arayüzdeki sırayla aynı.
pub const EQ_PRESETS: [(&str, [f32; 10]); 9] = [
    ("Düz", [0.0; 10]),
    ("Bas", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Tiz", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    ("Vokal", [-2.0, -2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 2.0, 0.0, -1.0]),
    ("Rap", [5.0, 4.0, 2.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 2.0]),
    ("Elektronik", [4.0, 3.0, 1.0, 0.0, -2.0, 0.0, 1.0, 2.0, 3.0, 4.0]),
    ("Akustik", [3.0, 2.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 2.0, 1.0]),
    ("Rock", [4.0, 3.0, 2.0, 0.0, -1.0, -1.0, 1.0, 3.0, 4.0, 4.0]),
    ("Gece", [-1.0, 0.0, 1.0, 1.0, 0.0, -1.0, -2.0, -3.0, -4.0, -5.0]),
];
/// Vurgu renkleri (0 = kapaktan otomatik).
pub const ACCENTS: [u32; 9] = [0, 0xA78BFA, 0x60A5FA, 0x34D399, 0xFB7185, 0xFBBF24, 0xF97316, 0x22D3EE, 0xE4E6EB];
/// Zeminler: (canvas, outer, floating, drawer)
pub const BACKDROPS: [[u32; 4]; 5] = [
    [0x090A0D, 0x050507, 0x13151C, 0x101218], // Gece
    [0x000000, 0x000000, 0x0C0C0E, 0x08080A], // OLED
    [0x0A0F1C, 0x060914, 0x131B2D, 0x0F1626], // Lacivert
    [0x0F0B16, 0x09060E, 0x1B1526, 0x151020], // Mor
    [0x141518, 0x0E0F11, 0x1E2025, 0x191B1F], // Grafit
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Son ses düzeyi (0..1); kapanışta kaydedilir, açılışta geri gelir
    pub volume: f32,
    pub cache_gb: f32,
    pub prefetch: bool,
    pub readahead_secs: u32,
    pub download_kbps: u32,
    /// Kuyruk bitince çalan şarkının radyosuyla devam et.
    pub autoradio: bool,
    /// Söz vitrini: 0 Modern, 1 Klasik (serif), 2 Sade
    pub lyrics_style: i32,
    /// 0 küçük, 1 orta, 2 büyük
    pub lyrics_size: i32,
    /// 0 sola, 1 ortalı
    pub lyrics_align: i32,
    /// Söz satır aralığı: 0 sıkı, 1 normal, 2 geniş
    pub lyrics_spacing: i32,
    /// Hareketli kapak zemini
    pub lyrics_motion: bool,
    /// Gelişmiş: söz ekranında ±0.5 sn senkron düğmeleri
    pub lyrics_offset_buttons: bool,
    /// Düet sözlerinde ikinci şarkıcının satırlarını karşı tarafa yasla
    pub lyrics_duet: bool,
    /// Mini oynatıcıda söz kipi açık mı (varsayılan kapalı)
    pub mini_lyrics: bool,
    /// Gelişmiş: çalar çubuğunda ekolayzır düğmesi (EQ açıkken her zaman görünür)
    pub eq_button: bool,
    /// Önbellekteki şarkı bu kadar gün çalınmazsa silinir (0 = süresiz)
    pub keep_days: u32,
    /// Söz çevirisi: 0 kapalı, 1 Türkçe, 2 İngilizce
    pub lyrics_translate: i32,
    /// Ses seviyesi dengeleme (mpv dynaudnorm)
    pub normalize: bool,
    /// Discord Rich Presence (çalan şarkı profilde görünür)
    pub discord_rpc: bool,
    /// Windows'ta çarpıya basınca sistem tepsisine in (varsayılan açık)
    pub close_to_tray: bool,
    /// İlk açılış Zevkler seçimi tamamlandı mı (veya geçildi mi)
    pub tastes_done: bool,
    /// Seçilen müzik türleri (ana sayfa önerileri için)
    pub taste_genres: Vec<String>,
    /// Önerilmesi istenmeyen türler (negatif filtre)
    pub blocked_genres: Vec<String>,
    /// Zevkler ekranında beğenilen örnek şarkılar (ana sayfa tohumları)
    pub taste_tracks: Vec<crate::model::TrackInfo>,
    /// Çapraz geçiş (sn; 0 = kapalı)
    pub crossfade_secs: u32,
    pub eq_on: bool,
    /// EQ_BANDS sırasıyla dB
    pub eq_gains: [f32; 10],
    /// Seçili hazır ayar; -1 = özel
    pub eq_preset: i32,
    /// ACCENTS indeksi (0 = kapaktan)
    pub theme_accent: i32,
    /// Windows accent color follows the current song's cover (Lux; off by default)
    pub windows_accent: bool,
    /// BACKDROPS indeksi
    pub theme_backdrop: i32,
    /// Açılışta güncelleme denetimi
    pub auto_update: bool,
    /// "Bu sürümü atla" denen sürüm
    pub skip_version: String,
    /// "Yenilikler" penceresinde en son görülen sürüm
    pub last_seen_version: String,
    /// Ortam zemini stili: 0 kapak, 1 renk lekeleri, 2 sade, 3 sıvı kapak, 4 hale
    pub bg_style: i32,
    /// Ortam zemini parlaklığı: 0 sade, 1 orta, 2 canlı
    pub bg_level: i32,
    /// Ortam zemini çalarken süzülsün
    pub bg_motion: bool,
    /// Animasyonlar: genel anahtar (kapalı = düşük işlemci) ve tek tek seçimler.
    pub anim_on: bool,
    pub anim_color: bool,
    pub anim_scroll: bool,
    pub anim_nav: bool,
    pub anim_page: bool,
    /// Ortam zemini basla nabız atsın (Linux: cava)
    pub bg_reactive: bool,
    /// Ortam zemininde ince kumlanma dokusu
    pub bg_grain: bool,
    /// Arayüz dili: "" sistem dili, "tr", "en", "pt_BR"
    pub lang: String,
    /// Hale rengi: 0 kapaktan, 1 vurgu rengi
    pub halo_color: i32,
    /// Hale yayılımı çarpanı (0.6–1.8; her yerin kendi temel boyutuyla çarpılır)
    pub halo_spread: f32,
    /// Sol çubuk zemini: 0 saydam, 1 yarı koyu, 2 koyu (ışık altında okunurluk)
    pub sidebar_dim: i32,
    /// Son pencere boyutu (mantıksal piksel; 0 = varsayılan 1400×860)
    pub win_w: u32,
    pub win_h: u32,
    /// Son pencere konumu (fiziksel piksel, sol üst köşe); Wayland konum vermez, orada boş kalır
    pub win_pos: Option<[i32; 2]>,
    /// Pencere ekranı kaplıyor muydu
    pub win_maximized: bool,
    /// Vynz'de dinlenen şarkı ve beğenileri YouTube Music algoritmasına bildir
    pub yt_sync_back: bool,
    /// İlk YouTube bağlamasında YTM zevk tohumları Vynz algoritmasıyla harmanlandı mı
    pub yt_seeded: bool,
    /// YTM'den harmanlanan tohum şarkı sayısı (0 = henüz başarıyla harmanlanmadı; v0.5.0'da
    /// harmanlama sessizce boş bitip yt_seeded'i işaretliyordu, bu yüzden ayrı sayaç)
    pub yt_seed_count: u32,
    /// YTM'den harmanlanan tohum şarkılar; ana sayfadaki "YouTube Music zevkinden" bölümü bunlardan
    pub yt_seeds: Vec<crate::model::TrackInfo>,
    /// Tekrar kipi: 0 kapalı, 1 kuyruk, 2 tek şarkı.
    #[serde(default)]
    pub repeat_mode: i32,
    /// Günde bir kez anonim sürüm/OS sayacı gönder (kişisel veri veya müzik bilgisi içermez)
    pub anon_ping: bool,
    /// İsteğe bağlı bulut girişi penceresi gösterildi/geçildi mi
    pub login_prompt_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            volume: 0.8,
            cache_gb: 2.0,
            prefetch: true,
            readahead_secs: 60,
            download_kbps: 512,
            autoradio: true,
            lyrics_style: 0,
            lyrics_size: 1,
            lyrics_align: 0,
            lyrics_spacing: 1,
            lyrics_motion: true,
            lyrics_offset_buttons: false,
            lyrics_duet: true,
            mini_lyrics: false,
            eq_button: false,
            keep_days: 30,
            lyrics_translate: 0,
            normalize: false,
            discord_rpc: true,
            close_to_tray: true,
            tastes_done: false,
            taste_genres: Vec::new(),
            blocked_genres: Vec::new(),
            taste_tracks: Vec::new(),
            crossfade_secs: 0,
            eq_on: false,
            eq_gains: [0.0; 10],
            eq_preset: 0,
            theme_accent: 0,
            windows_accent: false,
            theme_backdrop: 0,
            auto_update: true,
            skip_version: String::new(),
            last_seen_version: String::new(),
            bg_style: 0,
            bg_level: 1,
            bg_motion: true,
            anim_on: true,
            anim_color: true,
            anim_scroll: true,
            anim_nav: true,
            anim_page: true,
            bg_reactive: false,
            bg_grain: false,
            lang: String::new(),
            halo_color: 0,
            halo_spread: 1.0,
            sidebar_dim: 1,
            win_w: 0,
            win_h: 0,
            win_pos: None,
            win_maximized: false,
            yt_sync_back: true,
            yt_seeded: false,
            yt_seed_count: 0,
            yt_seeds: Vec::new(),
            repeat_mode: 0,
            anon_ping: true,
            login_prompt_done: false,
        }
    }
}

fn path() -> PathBuf {
    crate::paths::config_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        match std::fs::read(path()) {
            Ok(raw) => serde_json::from_slice(&raw).unwrap_or_default(),
            Err(_) => {
                let s = Settings::default();
                let _ = s.save();
                s
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::paths::write_atomic(&path(), &serde_json::to_vec_pretty(self).unwrap_or_default())
    }

    pub fn cache_bytes(&self) -> u64 {
        (self.cache_gb as f64 * 1024.0 * 1024.0 * 1024.0) as u64
    }

    pub fn crossfade_index(&self) -> i32 {
        CROSSFADE_SECS.iter().position(|k| *k == self.crossfade_secs).unwrap_or(0) as i32
    }

    pub fn cache_index(&self) -> i32 {
        CACHE_GB.iter().position(|g| (*g - self.cache_gb).abs() < 0.01).unwrap_or(2) as i32
    }

    pub fn readahead_index(&self) -> i32 {
        READAHEAD_SECS.iter().position(|s| *s == self.readahead_secs).unwrap_or(1) as i32
    }

    pub fn keep_index(&self) -> i32 {
        KEEP_DAYS.iter().position(|d| *d == self.keep_days).unwrap_or(1) as i32
    }

    pub fn download_index(&self) -> i32 {
        DOWNLOAD_KBPS.iter().position(|k| *k == self.download_kbps).unwrap_or(1) as i32
    }

    /// Pencere/oturum alanları hariç tüm kullanıcı tercihleri varsayılanla aynıysa `true`.
    /// Yeni kurulumda yerel varsayılan ayarların buluttaki özelleştirilmiş ayarları ezmesini önler.
    pub fn is_default_user_prefs(&self) -> bool {
        const IGNORED: &[&str] = &[
            "win_w",
            "win_h",
            "win_pos",
            "win_maximized",
            "login_prompt_done",
            "last_seen_version",
            "skip_version",
        ];
        let (Ok(mut a), Ok(mut b)) = (serde_json::to_value(self), serde_json::to_value(Self::default())) else {
            return false;
        };
        if let (Some(oa), Some(ob)) = (a.as_object_mut(), b.as_object_mut()) {
            for k in IGNORED {
                oa.remove(*k);
                ob.remove(*k);
            }
        }
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_user_prefs_ignores_window_and_prompt_fields() {
        let mut s = Settings::default();
        assert!(s.is_default_user_prefs());
        s.win_w = 1280;
        s.win_h = 720;
        s.win_pos = Some([100, 100]);
        s.win_maximized = true;
        s.login_prompt_done = true;
        s.last_seen_version = "0.9.0".into();
        s.skip_version = "0.9.1".into();
        assert!(s.is_default_user_prefs());

        s.theme_backdrop = 1;
        assert!(!s.is_default_user_prefs());
    }

    #[test]
    fn old_settings_json_keeps_defaults_for_new_fields() {
        let old = r#"{"volume": 0.5, "lyrics_motion": false}"#;
        let s: Settings = serde_json::from_str(old).expect("eski ayar dosyası okunmalı");
        assert!((s.volume - 0.5).abs() < 0.001);
        assert!(!s.lyrics_motion);
        assert!(s.lyrics_duet, "düet satırları varsayılan açık");
        assert!(!s.mini_lyrics, "mini söz kipi varsayılan kapalı");
        assert!(!s.windows_accent, "Windows colors must not change unless the user asks");
    }
}
