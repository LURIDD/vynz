//! Liste içi arama: aksan, büyük-küçük harf ve kelime sırası fark etmez.
//! Android'deki eşi `ListFind.kt`; ikisi aynı örneklerle sınanır.

use crate::model::{fold_char, TrackInfo};

/// Karşılaştırma metni: küçük harf, aksansız; kesme işareti düşer, öbür noktalama boşluk olur.
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            // "İ" küçülünce "i" + birleşen nokta olur; ayrık yazılmış aksanlar da böyle düşer.
            '\u{300}'..='\u{36f}' | '\'' | '’' | '‘' | '`' => {}
            c if c.is_alphanumeric() => out.push(fold_char(c)),
            // Harf ve rakam dışındaki yazı işaretleri (ör. Hintçe ünlüler) korunur.
            c if !c.is_ascii() && !c.is_whitespace() && !is_punct(c) => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

fn is_punct(c: char) -> bool {
    matches!(c, '\u{2010}'..='\u{205e}' | '\u{3000}'..='\u{303f}' | '«' | '»' | '¿' | '¡' | '·' | '،' | '؟')
}

/// Yazılan aramanın kelimeleri.
pub struct ListQuery(Vec<String>);

impl ListQuery {
    pub fn new(text: &str) -> Self {
        Self(fold(text).split_whitespace().map(str::to_string).collect())
    }

    /// Aranacak bir şey yok: bütün liste görünür.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Her kelime şarkı adında, sanatçıda ya da albümde geçmeli.
    pub fn matches(&self, t: &TrackInfo) -> bool {
        if self.is_empty() {
            return true;
        }
        let hay = fold(&format!("{}\n{}\n{}", t.title, t.artist, t.album));
        self.0.iter().all(|w| hay.contains(w.as_str()))
    }

    /// Eşleşen satırların listedeki gerçek sıraları.
    pub fn rows(&self, tracks: &[TrackInfo]) -> Vec<usize> {
        tracks.iter().enumerate().filter(|(_, t)| self.matches(t)).map(|(i, _)| i).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str, album: &str) -> TrackInfo {
        TrackInfo {
            source: crate::model::Source::Ytm,
            id: title.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration: 0.0,
            thumb: String::new(),
            url: None,
        }
    }

    #[test]
    fn finds_regardless_of_accents_case_and_order() {
        for (q, title, artist, want) in [
            ("sarki", "Şarkı Söyle", "Biri", true),
            ("ŞARKI", "sarki", "Biri", true),
            ("istanbul", "İstanbul", "Biri", true),
            ("İSTANBUL", "istanbul", "Biri", true),
            ("isik", "Işık", "Biri", true),
            ("im with you", "I'm With You", "Avril Lavigne", true),
            ("i’m", "I'm With You", "Avril Lavigne", true),
            ("avril with", "I'm With You", "Avril Lavigne", true),
            ("peep star", "Star Shopping", "Lil Peep", true),
            ("beyonce", "Halo", "Beyoncé", true),
            ("jay z", "99 Problems", "JAY-Z", true),
            ("remix", "Pain (Remix)", "Biri", true),
            ("فيروز", "نسم علينا الهوى", "فيروز", true),
            ("夜", "夜に駆ける", "YOASOBI", true),
            ("peep pain", "Star Shopping", "Lil Peep", false),
            ("zzz", "Star Shopping", "Lil Peep", false),
        ] {
            assert_eq!(ListQuery::new(q).matches(&t(title, artist, "")), want, "{q} / {title}");
        }
    }

    #[test]
    fn blank_or_punctuation_only_shows_everything() {
        let list = [t("a", "b", ""), t("c", "d", "")];
        for q in ["", "   ", "'", "-"] {
            assert_eq!(ListQuery::new(q).rows(&list), vec![0, 1], "{q:?}");
        }
    }

    #[test]
    fn rows_keep_real_positions_and_search_albums() {
        let list = [t("a", "x", "Gece"), t("b", "x", "Gündüz"), t("c", "x", "Gece")];
        assert_eq!(ListQuery::new("gece").rows(&list), vec![0, 2]);
        assert_eq!(ListQuery::new("gunduz").rows(&list), vec![1]);
    }
}
