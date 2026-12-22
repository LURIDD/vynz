// Cihazlar arası dinleme geçmişi ve aylık dinleme özetleri.
//
// Geçmiş, bulut paketinde `history_tail` olarak durur: her öğe masaüstündeki history.jsonl'den
// bir satır (`{"ts","track","played"}`, masaüstü src/history.rs `Listen`). Satırlar ham metin
// olarak saklanır; bilinmeyen alanlar (ör. Android'in yazdığı `device`) kaybolmaz.
//
// Aylık özet (`stats_monthly`) uzun dönem istatistik içindir: `history_tail` yalnız son birkaç yüz
// dinlemeyi taşır. Her cihaz yalnız kendi dinlemelerini sayar; aynı cihaz ve ay için sayılar
// yalnız artar, bu yüzden birleştirmede büyük olan alınır. Cihazlar arası toplam okunurken alınır.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::model::TrackInfo;

/// Bulut paketine giden en fazla geçmiş satırı (masaüstü MAX_HISTORY_LINES ile aynı).
pub const MAX_HISTORY_TAIL: usize = 500;
/// Bir ayda saklanan en fazla parça ve sanatçı (paket boyutu: 2 MB sınırı).
pub const MAX_MONTH_TRACKS: usize = 150;
pub const MAX_MONTH_ARTISTS: usize = 80;
/// Saklanan en fazla ay (cihaz başına).
pub const MAX_MONTHS: usize = 36;

/// Bir dinleme satırı. `extra`: tanınmayan alanlar (yazarken korunur).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Listen {
    pub ts: u64,
    pub track: TrackInfo,
    #[serde(default)]
    pub played: f32,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Listen {
    pub fn parse(line: &str) -> Option<Listen> {
        serde_json::from_str(line).ok()
    }

    /// Tekilleştirme anahtarı: aynı dinleme aynı kaynak, kimlik ve başlangıç anına sahiptir.
    pub fn key(&self) -> (String, u64) {
        (self.track.key(), self.ts)
    }

    /// Satırı yazan cihaz (Android `device` alanını ekler; masaüstü satırlarında yok).
    pub fn device(&self) -> Option<&str> {
        self.extra.get("device").and_then(|v| v.as_str())
    }

    pub fn fraction(&self) -> f32 {
        let d = if self.track.duration > 0.0 { self.track.duration } else { 200.0 };
        (self.played / d).clamp(0.0, 1.0)
    }

    /// Bu dinlemenin beğeni sinyali: sonuna kadar dinlendi +1, erken atlandı eksi.
    pub fn signal(&self) -> f32 {
        let f = self.fraction();
        if f >= 0.9 {
            1.0
        } else if f >= 0.5 {
            0.6
        } else if self.played >= 30.0 {
            0.3
        } else if self.played < 30.0 && f < 0.3 {
            -0.6
        } else {
            0.0
        }
    }

    pub fn skipped(&self) -> bool {
        self.signal() < 0.0
    }
}

/// Dinlemenin kaynağı (`src`) yalnız cihazda kalır: buluta giden satırdan çıkarılır.
/// `src` taşımayan satır olduğu gibi döner.
pub fn strip_src(line: &str) -> String {
    if !line.contains("\"src\"") {
        return line.to_string();
    }
    match serde_json::from_str::<serde_json::Value>(line) {
        Ok(serde_json::Value::Object(mut m)) => {
            m.remove("src");
            serde_json::Value::Object(m).to_string()
        }
        _ => line.to_string(),
    }
}

/// İki geçmişi birleştirir: aynı dinleme (kaynak, kimlik, ts) bir kez kalır, eskiden yeniye
/// sıralanır, en yeni `max` satır döner. Aynı dinlemenin iki hâli varsa yerel olan kalır (yerel
/// `played` daha günceldir). Okunamayan satırlar atılır.
pub fn merge_history(local: &[String], remote: &[String], max: usize) -> Vec<String> {
    let mut seen: HashMap<(String, u64), usize> = HashMap::new();
    let mut out: Vec<(u64, String)> = Vec::new();
    for line in local.iter().chain(remote.iter()) {
        let Some(l) = Listen::parse(line) else { continue };
        let k = l.key();
        if seen.contains_key(&k) {
            continue;
        }
        seen.insert(k, out.len());
        out.push((l.ts, line.clone()));
    }
    // Kararlı sıralama: aynı ts'deki satırlar geliş sırasını korur.
    out.sort_by_key(|(ts, _)| *ts);
    let skip = out.len().saturating_sub(max);
    out.into_iter().skip(skip).map(|(_, l)| l).collect()
}

/// Bir ayda bir parçanın ya da sanatçının sayısı ve dinlenen süresi.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Count {
    pub n: u32,
    /// Saniye.
    pub secs: u32,
    /// Parçalar için gösterim bilgisi (sanatçılarda boş).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub artist: String,
}

/// Bir cihazın bir aylık özeti.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MonthStats {
    /// Toplam dinlenen saniye.
    pub secs: u32,
    /// Dinleme sayısı.
    pub plays: u32,
    /// Parça anahtarı (`TrackInfo::key`) → sayı.
    #[serde(default)]
    pub tracks: BTreeMap<String, Count>,
    /// Sanatçı adı → sayı.
    #[serde(default)]
    pub artists: BTreeMap<String, Count>,
}

/// Cihaz kimliği → ay ("2026-12") → özet.
pub type StatsMonthly = BTreeMap<String, BTreeMap<String, MonthStats>>;

/// Sayılmaya değer dinleme: masaüstü kısa atlamaları da yazar, istatistiğe 30 sn ve üstü girer.
pub const COUNT_AFTER_S: f32 = 30.0;

/// Unix saniyesinden "YYYY-MM" (yerel saat farkı `utc_offset` saniye).
pub fn month_of(ts: u64, utc_offset: i64) -> String {
    let days = (ts as i64 + utc_offset).div_euclid(86_400);
    // Gün sayısından takvim tarihi (Howard Hinnant, civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}")
}

/// İlk sanatçı ("A, B" → "A"); istatistikte ortak sanatçılar ilk adla sayılır.
fn lead_artist(a: &str) -> &str {
    crate::lyrics::first_artist(a)
}

/// Bu cihazın satırlarından (`device` alanı `device` olanlar) aylık özet çıkarır.
pub fn monthly_from_history(lines: &[String], device: &str, utc_offset: i64) -> BTreeMap<String, MonthStats> {
    let mut months: BTreeMap<String, MonthStats> = BTreeMap::new();
    for line in lines {
        let Some(l) = Listen::parse(line) else { continue };
        if l.device() != Some(device) || l.played < COUNT_AFTER_S {
            continue;
        }
        let m = months.entry(month_of(l.ts, utc_offset)).or_default();
        let secs = l.played.round() as u32;
        m.secs += secs;
        m.plays += 1;
        let t = m.tracks.entry(l.track.key()).or_default();
        t.n += 1;
        t.secs += secs;
        t.title.clone_from(&l.track.title);
        t.artist.clone_from(&l.track.artist);
        let name = lead_artist(&l.track.artist);
        if !name.is_empty() {
            let a = m.artists.entry(name.to_string()).or_default();
            a.n += 1;
            a.secs += secs;
        }
    }
    for m in months.values_mut() {
        trim_month(m);
    }
    months
}

fn trim_map(map: &mut BTreeMap<String, Count>, max: usize) {
    if map.len() <= max {
        return;
    }
    let mut v: Vec<(String, Count)> = std::mem::take(map).into_iter().collect();
    v.sort_by(|a, b| (b.1.n, b.1.secs).cmp(&(a.1.n, a.1.secs)).then_with(|| a.0.cmp(&b.0)));
    v.truncate(max);
    *map = v.into_iter().collect();
}

fn trim_month(m: &mut MonthStats) {
    trim_map(&mut m.tracks, MAX_MONTH_TRACKS);
    trim_map(&mut m.artists, MAX_MONTH_ARTISTS);
}

fn max_count(a: &mut Count, b: &Count) {
    a.n = a.n.max(b.n);
    a.secs = a.secs.max(b.secs);
    if a.title.is_empty() {
        a.title.clone_from(&b.title);
    }
    if a.artist.is_empty() {
        a.artist.clone_from(&b.artist);
    }
}

fn max_month(a: &mut MonthStats, b: &MonthStats) {
    a.secs = a.secs.max(b.secs);
    a.plays = a.plays.max(b.plays);
    for (k, c) in &b.tracks {
        max_count(a.tracks.entry(k.clone()).or_default(), c);
    }
    for (k, c) in &b.artists {
        max_count(a.artists.entry(k.clone()).or_default(), c);
    }
    trim_month(a);
}

/// İki özeti birleştirir: aynı cihaz ve ay için her sayıda büyük olan kalır (sayılar yalnız
/// artar; yerel geçmiş kısalınca eski ay buluttaki hâliyle korunur). Her cihazda en yeni
/// `MAX_MONTHS` ay kalır.
pub fn merge_stats(local: &StatsMonthly, remote: &StatsMonthly) -> StatsMonthly {
    let mut out = remote.clone();
    for (dev, months) in local {
        let d = out.entry(dev.clone()).or_default();
        for (month, m) in months {
            max_month(d.entry(month.clone()).or_default(), m);
        }
    }
    for months in out.values_mut() {
        while months.len() > MAX_MONTHS {
            let first = months.keys().next().cloned();
            if let Some(k) = first {
                months.remove(&k);
            }
        }
    }
    out
}

/// Ayların cihazlar arası toplamı (okuma için).
pub fn total_months(stats: &StatsMonthly) -> BTreeMap<String, MonthStats> {
    let mut out: BTreeMap<String, MonthStats> = BTreeMap::new();
    for months in stats.values() {
        for (month, m) in months {
            let t = out.entry(month.clone()).or_default();
            t.secs += m.secs;
            t.plays += m.plays;
            for (k, c) in &m.tracks {
                let e = t.tracks.entry(k.clone()).or_default();
                e.n += c.n;
                e.secs += c.secs;
                if e.title.is_empty() {
                    e.title.clone_from(&c.title);
                    e.artist.clone_from(&c.artist);
                }
            }
            for (k, c) in &m.artists {
                let e = t.artists.entry(k.clone()).or_default();
                e.n += c.n;
                e.secs += c.secs;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, ts: u64, played: f32, device: Option<&str>) -> String {
        let mut v = serde_json::json!({
            "ts": ts,
            "track": {"source": "Ytm", "id": id, "title": format!("T {id}"), "artist": "A, B", "album": "", "duration": 200.0, "thumb": "", "url": null},
            "played": played,
        });
        if let Some(d) = device {
            v["device"] = d.into();
        }
        v.to_string()
    }

    #[test]
    fn merge_history_dedups_and_orders() {
        let local = vec![line("a", 10, 40.0, Some("p")), line("b", 30, 50.0, Some("p"))];
        let remote = vec![line("c", 20, 35.0, None), line("a", 10, 31.0, Some("p")), "bozuk".to_string()];
        let m = merge_history(&local, &remote, 10);
        let ids: Vec<(String, u64, f32)> = m.iter().map(|l| Listen::parse(l).unwrap()).map(|l| (l.track.id, l.ts, l.played)).collect();
        assert_eq!(ids, [("a".into(), 10, 40.0), ("c".into(), 20, 35.0), ("b".into(), 30, 50.0)]);
        // En yeni `max` satır kalır.
        let m = merge_history(&local, &remote, 2);
        assert_eq!(m.len(), 2);
        assert!(m[0].contains("\"c\""));
    }

    #[test]
    fn unknown_fields_survive() {
        let l = line("a", 1, 40.0, Some("telefon"));
        let p = Listen::parse(&l).unwrap();
        assert_eq!(p.device(), Some("telefon"));
        let back = serde_json::to_string(&p).unwrap();
        assert!(back.contains("\"device\":\"telefon\""));
        // Masaüstü satırı (device yok) da okunur.
        assert!(Listen::parse(&line("b", 2, 8.0, None)).unwrap().device().is_none());
    }

    #[test]
    fn month_boundaries() {
        assert_eq!(month_of(0, 0), "1970-01");
        // 2026-12-07 12:00 UTC
        assert_eq!(month_of(1_796_644_800, 0), "2026-12");
        // 2026-11-30 23:30 UTC, +3 saat → Aralık
        let ts = 1_796_081_400;
        assert_eq!(month_of(ts, 0), "2026-11");
        assert_eq!(month_of(ts, 3 * 3600), "2026-12");
        assert_eq!(month_of(951_782_400, 0), "2000-02"); // 29 Şubat 2000
    }

    #[test]
    fn monthly_counts_only_own_long_listens() {
        let lines = vec![
            line("a", 1_796_644_800, 40.0, Some("p")),
            line("a", 1_796_644_900, 60.0, Some("p")),
            line("b", 1_796_645_000, 10.0, Some("p")),  // kısa: sayılmaz
            line("c", 1_796_645_100, 90.0, None),       // başka cihaz
        ];
        let m = monthly_from_history(&lines, "p", 0);
        let dec = &m["2026-12"];
        assert_eq!((dec.plays, dec.secs), (2, 100));
        assert_eq!(dec.tracks.len(), 1);
        assert_eq!(dec.artists["A"].n, 2);
    }

    #[test]
    fn merge_stats_takes_max_per_device_month() {
        let mut a: StatsMonthly = BTreeMap::new();
        let mut b: StatsMonthly = BTreeMap::new();
        let m = |secs, plays| MonthStats { secs, plays, ..Default::default() };
        a.entry("p".into()).or_default().insert("2026-12".into(), m(100, 3));
        b.entry("p".into()).or_default().insert("2026-12".into(), m(80, 4));
        b.entry("p".into()).or_default().insert("2026-01".into(), m(500, 9));
        b.entry("masa".into()).or_default().insert("2026-12".into(), m(1000, 20));
        let s = merge_stats(&a, &b);
        assert_eq!(s["p"]["2026-12"], m(100, 4));
        assert_eq!(s["p"]["2026-01"], m(500, 9)); // yerelde yok, bulutta kalır
        let t = total_months(&s);
        assert_eq!(t["2026-12"].secs, 1100);
        // Birleştirme tekrarlanabilir: aynı sonuç.
        assert_eq!(merge_stats(&s, &s), s);
    }

    #[test]
    fn listen_source_stays_on_the_device() {
        let mut v: serde_json::Value = serde_json::from_str(&line("a", 10, 40.0, Some("p"))).unwrap();
        v["src"] = "mix".into();
        let with = v.to_string();
        let out = strip_src(&with);
        assert!(!out.contains("\"src\"") && out.contains("\"device\""));
        assert_eq!(strip_src(&out), out);
        // Buluttan dönen kaynaksız kopya yereldeki kaynağı silmez.
        assert_eq!(merge_history(&[with.clone()], &[out], 10), [with]);
    }
}
