// Kullanıcının kaydettiği listeler: ~/.local/share/vynz/library.json

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::TrackInfo;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    /// Aktarıldığı bağlantı (bilgi amaçlı).
    #[serde(default)]
    pub origin: String,
    pub tracks: Vec<TrackInfo>,
    /// Kullanıcının seçtiği kapak (playlist-covers içindeki dosya adı); boşsa mozaik.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// Kenar çubuğunda gösterilmez, yalnız Kitaplık sayfasında görünür.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

fn path() -> PathBuf {
    crate::paths::data_dir().join("library.json")
}

pub fn load() -> Vec<Playlist> {
    let mut lists: Vec<Playlist> = std::fs::read(path()).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
    // Eski sürümlerde aynı liste iki kez aktarılabiliyordu: birebir kopyaları ayıkla.
    if (dedupe(&mut lists) > 0) | unique_names(&mut lists) {
        let _ = save(&lists);
    }
    lists
}

/// Aynı adlı listelere " (2)", " (3)" ekler; değiştiyse true. Bulut senkronu listeleri adla
/// eşleştirir: aynı adlı iki liste birbirinin üzerine yazılmasın.
pub fn unique_names(lists: &mut [Playlist]) -> bool {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut changed = false;
    for i in 0..lists.len() {
        if seen.insert(lists[i].name.clone()) {
            continue;
        }
        let base = lists[i].name.clone();
        let mut n = 2;
        let name = loop {
            let cand = format!("{base} ({n})");
            if !seen.contains(&cand) && !lists.iter().any(|p| p.name == cand) {
                break cand;
            }
            n += 1;
        };
        seen.insert(name.clone());
        lists[i].name = name;
        changed = true;
    }
    changed
}

/// Kaynak bağlantısını karşılaştırılabilir biçime getirir: aynı YouTube listesi
/// `ytm:VL…`, `music.youtube.com/playlist?list=…` ya da `youtube.com/…&list=…&si=…`
/// olarak gelse de aynı anahtarı verir. Boş kaynak boş döner.
pub fn origin_key(origin: &str) -> String {
    let o = origin.trim();
    if o.is_empty() {
        return String::new();
    }
    let yt_id = |id: &str| {
        let id = id.split(['&', '#', '?']).next().unwrap_or("");
        let id = id.strip_prefix("VL").filter(|r| r.len() >= 2).unwrap_or(id);
        format!("yt:{id}")
    };
    if let Some(id) = o.strip_prefix("ytm:") {
        return yt_id(id);
    }
    let lower = o.to_ascii_lowercase();
    if lower.contains("youtube.com") || lower.contains("youtu.be") {
        if let Some(i) = o.find("list=") {
            return yt_id(&o[i + 5..]);
        }
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = lower.split_once("://").map(|x| x.1).unwrap_or(&lower);
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let rest = rest.strip_prefix("www.").or_else(|| rest.strip_prefix("m.")).unwrap_or(rest);
        return rest.trim_end_matches('/').to_string();
    }
    o.to_string()
}

/// Aynı kaynaktan gelen ve şarkıları birebir aynı olan sonraki kopyaları siler.
pub fn dedupe(lists: &mut Vec<Playlist>) -> usize {
    let before = lists.len();
    let mut seen: Vec<(String, Vec<String>)> = Vec::new();
    lists.retain(|p| {
        let k = origin_key(&p.origin);
        if k.is_empty() {
            return true;
        }
        let keys: Vec<String> = p.tracks.iter().map(|t| t.key()).collect();
        if seen.iter().any(|(sk, st)| *sk == k && *st == keys) {
            return false;
        }
        seen.push((k, keys));
        true
    });
    before - lists.len()
}

#[cfg(test)]
mod tests {
    use super::origin_key;

    #[test]
    fn origin_keys_match_across_paths() {
        let a = origin_key("https://music.youtube.com/playlist?list=PLabc123");
        assert_eq!(a, "yt:PLabc123");
        assert_eq!(origin_key("ytm:VLPLabc123"), a);
        assert_eq!(origin_key("https://www.youtube.com/watch?v=x&list=PLabc123&si=zz"), a);
        assert_eq!(origin_key("https://open.spotify.com/playlist/37i9?si=abc"), "open.spotify.com/playlist/37i9");
        assert_eq!(origin_key("https://open.spotify.com/playlist/37i9/"), "open.spotify.com/playlist/37i9");
        assert_eq!(origin_key(""), "");
    }
}

pub fn save(lists: &[Playlist]) -> std::io::Result<()> {
    let p = path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    // Yarım yazılmış dosya kalmasın: önce geçici dosyaya yaz, sonra taşı.
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(lists).unwrap_or_default())?;
    std::fs::rename(tmp, p)
}

#[cfg(test)]
mod unique_tests {
    use super::*;
    fn pl(n: &str) -> Playlist {
        Playlist { name: n.into(), origin: String::new(), tracks: Vec::new(), image: String::new(), hidden: false }
    }
    #[test]
    fn duplicate_names_get_suffix() {
        let mut v = vec![pl("a"), pl("a"), pl("a (2)"), pl("b"), pl("a")];
        assert!(unique_names(&mut v));
        let names: Vec<&str> = v.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["a", "a (3)", "a (2)", "b", "a (4)"]);
        assert!(!unique_names(&mut v));
    }
}
