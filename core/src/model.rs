// Kaynaktan bağımsız ortak veri modeli.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Ytm,
    SoundCloud,
    Spotify,
}

impl Source {
    /// Arayüzdeki rozet sırası: 0 YouTube Music, 1 SoundCloud, 2 Spotify.
    pub fn index(self) -> i32 {
        match self {
            Source::Ytm => 0,
            Source::SoundCloud => 1,
            Source::Spotify => 2,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackInfo {
    pub source: Source,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Saniye; bilinmiyorsa 0.
    pub duration: f32,
    /// Kapak adresi (büyük boy).
    pub thumb: String,
    /// Sayfa adresi (SoundCloud gibi kimlikten adres türetilemeyen kaynaklar için).
    #[serde(default)]
    pub url: Option<String>,
}

impl TrackInfo {
    /// Kaynaklar arası benzersiz anahtar (önbellek dosya adı vb.).
    pub fn key(&self) -> String {
        format!("{}-{}", self.source.index(), self.id)
    }

    /// Asıl sanatçı, karşılaştırma için sadeleştirilmiş.
    pub fn artist_id(&self) -> String {
        norm_artist(&self.artist)
    }
}

pub(crate) fn fold_char(c: char) -> char {
    match c {
        'ç' => 'c',
        'ğ' => 'g',
        'ı' | 'î' | 'í' | 'ì' => 'i',
        'ö' | 'ó' | 'ò' | 'ô' => 'o',
        'ş' => 's',
        'ü' | 'ú' | 'ù' | 'û' => 'u',
        'â' | 'á' | 'à' | 'ä' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'ñ' => 'n',
        _ => c,
    }
}

/// Küçük harf, aksansız; parantez içleri ve "- Remastered" gibi ekler atılır.
pub fn norm_text(s: &str) -> String {
    let lower: String = s.to_lowercase().chars().map(fold_char).collect();
    let mut out = String::new();
    let mut depth = 0;
    for c in lower.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.split(" - ").next().unwrap_or(&out).to_string();
    out.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>()
}

/// Asıl sanatçı adını karşılaştırma için sadeleştirir (virgülden öncesi, küçük harf, aksansız).
pub fn norm_artist(name: &str) -> String {
    norm_text(name.split(',').next().unwrap_or("")).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Şarkı olmayan öğe: liste, albüm, sanatçı, ruh hâli ya da kayıtlı liste.
/// Aramanın en iyi sonucu: sanatçı, albüm, liste (`card`) ya da şarkı/video (`track`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TopResult {
    /// Türün yerel adı ("Sanatçı", "Şarkı", "Video").
    pub label: String,
    pub card: Option<Card>,
    pub track: Option<TrackInfo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Card {
    /// "playlist" | "album" | "artist" | "mood" | "saved"
    pub kind: String,
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub thumb: String,
}

impl Card {
    /// Kapak önbellek anahtarı. Adresin özeti de eklenir: "mix"/"discover" gibi sabit anahtarlı
    /// kartların kapağı içerik değişince değişir (yoksa ilk kaydedilen kapak diskten hep okunuyordu).
    pub fn art_key(&self) -> String {
        let mut h: u32 = 0x811C_9DC5; // FNV-1a
        for b in self.thumb.bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        format!("c-{}-{h:08x}", self.key.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect::<String>())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    pub items: Vec<TrackInfo>,
    /// Kart rafları (style 2 liste/albüm, 3 sanatçı, 4 ruh hâli)
    #[serde(default)]
    pub cards: Vec<Card>,
    /// 0 şarkı kartları, 1 hızlı erişim kutucukları, 2 liste/albüm, 3 sanatçı, 4 ruh hâli
    #[serde(default)]
    pub style: i32,
    /// Sütun başına satır (YouTube Music `numItemsPerColumn`; liste rafları 3–4, kart rafları 0).
    #[serde(default)]
    pub rows: u32,
    /// Sıralı liste (öğelerde sıra numarası var: listeler, trendler).
    #[serde(default)]
    pub ranked: bool,
    /// Hızlı erişimde öğe başına "yeni" (hiç dinlenmemiş keşif) işareti; boşsa hiçbiri.
    #[serde(default)]
    pub fresh: Vec<bool>,
}

/// Kaydırdıkça uzayan raf akışı (ana sayfa). `cont` varsa sonraki parça istenebilir.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Feed {
    pub sections: Vec<Section>,
    #[serde(default)]
    pub cont: Option<String>,
}

/// Detay sayfası: albüm, çalma listesi ya da sanatçı.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub thumb: String,
    pub tracks: Vec<TrackInfo>,
    /// Sayfadaki diğer raflar (sanatçının albümleri, benzer sanatçılar vb.).
    #[serde(default)]
    pub sections: Vec<Section>,
}
