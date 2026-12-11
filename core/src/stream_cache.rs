//! Ortak akış URL önbelleği: `ip=` tabanlı toplu geçersizleştirme ve eşzamanlı çözümleme
//! isteklerini tekilleştirme.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

use crate::ytfast::{ResolveError, Resolved};

/// Adresin bitmesine bu kadar saniye kala önbellekten sayılmaz, yeniden çözülür.
pub const EXPIRY_MARGIN: u64 = 120;

/// Adresteki sorgu parametresi (`?ip=...&` biçimi).
pub fn url_param(url: &str, name: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=').map(str::to_string))
}

/// Açılamayan önbellek adresini unut; YouTube adresleri çözüldükleri IP'ye bağlıdır,
/// IP değiştiyse (Wi-Fi ↔ mobil, modem) aynı IP'li bütün adresler de ölüdür.
/// Dönen değer: `(unutulan_kayıt_sayısı, silinen_kaydın_ip_değeri)`.
pub fn invalidate_stale_map(cache: &mut HashMap<String, Resolved>, key: &str) -> (usize, Option<String>) {
    let Some(r) = cache.remove(key) else {
        return (0, None);
    };
    let mut removed = 1;
    let ip = url_param(&r.stream, "ip");
    if let Some(ref ip_val) = ip {
        let before = cache.len();
        cache.retain(|_, x| url_param(&x.stream, "ip").as_deref() != Some(ip_val.as_str()));
        removed += before - cache.len();
    }
    (removed, ip)
}

/// `forget_stale` sonucu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForgetOutcome {
    /// Önbellekten atılan kayıt sayısı (aynı IP'ye bağlı diğer kayıtlar dahil).
    pub removed: usize,
    /// `visitorData` da silinmeli mi (IP değişmediyse / sorun IP değilse true).
    pub should_forget_visitor: bool,
}

struct InFlight {
    state: Mutex<Option<Result<Resolved, ResolveError>>>,
    cvar: Condvar,
}

impl InFlight {
    fn new() -> Self {
        Self { state: Mutex::new(None), cvar: Condvar::new() }
    }

    fn complete(&self, res: Result<Resolved, ResolveError>) {
        let mut g = self.state.lock().unwrap();
        if g.is_none() {
            *g = Some(res);
            self.cvar.notify_all();
        }
    }

    fn wait(&self) -> Result<Resolved, ResolveError> {
        let mut g = self.state.lock().unwrap();
        while g.is_none() {
            g = self.cvar.wait(g).unwrap();
        }
        g.clone().unwrap()
    }
}

#[derive(Default)]
struct State {
    entries: HashMap<String, Resolved>,
    in_flight: HashMap<String, Arc<InFlight>>,
    /// İlk kez 403/hata alan IP; aynı IP'de ikinci kez hata alınırsa sorun IP değil visitorData'dır.
    last_invalidated_ip: Option<String>,
}

/// İş parçacığı güvenli, istek tekilleştirmeli akış önbelleği.
#[derive(Default)]
pub struct StreamCache {
    inner: Mutex<State>,
}

impl StreamCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Önbellekte geçerli kayıt varsa döner.
    pub fn get(&self, key: &str, now: u64) -> Option<Resolved> {
        let g = self.inner.lock().unwrap();
        g.entries.get(key).filter(|r| r.expire > now + EXPIRY_MARGIN).cloned()
    }

    /// Tüm önbelleği temizler (ör. veri tasarrufu ayarı değiştiğinde).
    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        g.entries.clear();
        g.last_invalidated_ip = None;
    }

    /// Önbellekten getirir; yoksa aynı anahtar için eşzamanlı istekleri tekilleştirerek `resolver` çalıştırır.
    pub fn resolve_with<F>(&self, key: &str, now: u64, resolver: F) -> Result<Resolved, ResolveError>
    where
        F: FnOnce() -> Result<Resolved, ResolveError>,
    {
        let flight = {
            let mut g = self.inner.lock().unwrap();
            if let Some(r) = g.entries.get(key).filter(|r| r.expire > now + EXPIRY_MARGIN) {
                return Ok(r.clone());
            }
            if let Some(existing) = g.in_flight.get(key).cloned() {
                drop(g);
                return existing.wait();
            }
            let f = Arc::new(InFlight::new());
            g.in_flight.insert(key.to_string(), f.clone());
            f
        };

        struct Guard<'a> {
            cache: &'a StreamCache,
            key: String,
            flight: Arc<InFlight>,
            done: bool,
        }
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                if !self.done {
                    let mut g = self.cache.inner.lock().unwrap();
                    g.in_flight.remove(&self.key);
                    drop(g);
                    self.flight.complete(Err(ResolveError::Other("çözümleme yarıda kesildi".into())));
                }
            }
        }

        let mut guard = Guard { cache: self, key: key.to_string(), flight: flight.clone(), done: false };
        let res = resolver();
        {
            let mut g = self.inner.lock().unwrap();
            g.in_flight.remove(key);
            if let Ok(ref r) = res {
                let new_ip = url_param(&r.stream, "ip");
                if new_ip.is_some() && new_ip != g.last_invalidated_ip {
                    g.last_invalidated_ip = None;
                }
                g.entries.insert(key.to_string(), r.clone());
            }
        }
        flight.complete(res.clone());
        guard.done = true;
        res
    }

    /// Başarısız kaydı ve aynı IP'ye bağlı tüm önbellek kayıtlarını atar.
    /// Ziyaretçi kimliği (`visitorData`) yalnızca IP değişmemişse (aynı IP'de ikinci hata ya da
    /// kayıtta IP yoksa) silinmelidir.
    pub fn forget_stale(&self, key: &str) -> ForgetOutcome {
        let mut g = self.inner.lock().unwrap();
        let (removed, ip) = invalidate_stale_map(&mut g.entries, key);
        let should_forget_visitor = match ip {
            None => true,
            Some(ip_val) => {
                if g.last_invalidated_ip.as_deref() == Some(ip_val.as_str()) {
                    g.last_invalidated_ip = None;
                    true
                } else {
                    g.last_invalidated_ip = Some(ip_val);
                    false
                }
            }
        };
        ForgetOutcome { removed, should_forget_visitor }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn sample(ip: &str, expire: u64) -> Resolved {
        Resolved {
            stream: format!("https://rr1---sn-x.googlevideo.com/videoplayback?expire={expire}&ip={ip}&itag=251"),
            expire,
            ext: Some("webm".into()),
            content_length: Some(1024),
        }
    }

    #[test]
    fn url_param_reads_ip() {
        let u = "https://rr7---sn-x.googlevideo.com/videoplayback?expire=1795891846&ip=95.8.224.234&id=o-A&itag=251";
        assert_eq!(url_param(u, "ip").as_deref(), Some("95.8.224.234"));
        assert_eq!(url_param(u, "itag").as_deref(), Some("251"));
        assert_eq!(url_param(u, "i"), None);
        assert_eq!(url_param("/yerel/dosya.opus", "ip"), None);
    }

    #[test]
    fn forget_stale_drops_same_ip_and_keeps_visitor_on_ip_change() {
        let cache = StreamCache::new();
        let now = 1_000;
        let _ = cache.resolve_with("a", now, || Ok(sample("1.2.3.4", 5_000)));
        let _ = cache.resolve_with("b", now, || Ok(sample("1.2.3.4", 5_000)));
        let _ = cache.resolve_with("c", now, || Ok(sample("5.6.7.8", 5_000)));

        // İlk 403 (IP değişimi olabilir): aynı IP'li a ve b silinir, c kalır, visitor korunur.
        let out1 = cache.forget_stale("a");
        assert_eq!(out1, ForgetOutcome { removed: 2, should_forget_visitor: false });
        assert!(cache.get("a", now).is_none());
        assert!(cache.get("b", now).is_none());
        assert!(cache.get("c", now).is_some());

        // Yeni çözüm yine aynı IP (1.2.3.4) ile gelip tekrar hata verirse: sorun IP değil, visitor silinir.
        let _ = cache.resolve_with("a", now, || Ok(sample("1.2.3.4", 5_000)));
        let out2 = cache.forget_stale("a");
        assert_eq!(out2, ForgetOutcome { removed: 1, should_forget_visitor: true });
    }

    #[test]
    fn forget_stale_resets_ip_memory_when_new_ip_succeeds() {
        let cache = StreamCache::new();
        let now = 1_000;
        let _ = cache.resolve_with("a", now, || Ok(sample("1.2.3.4", 5_000)));
        let out1 = cache.forget_stale("a");
        assert!(!out1.should_forget_visitor);

        // Yeni IP ile çözüm başarılı -> ağ değişmişti; bir sonraki yeni IP hatasında da visitor korunur.
        let _ = cache.resolve_with("a", now, || Ok(sample("9.9.9.9", 5_000)));
        let out2 = cache.forget_stale("a");
        assert!(!out2.should_forget_visitor);
    }

    #[test]
    fn concurrent_resolves_are_deduplicated() {
        let cache = Arc::new(StreamCache::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let c = cache.clone();
            let n = calls.clone();
            handles.push(std::thread::spawn(move || {
                c.resolve_with("vid1", 1_000, || {
                    n.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(40));
                    Ok(sample("1.2.3.4", 5_000))
                })
            }));
        }
        for h in handles {
            let r = h.join().unwrap().unwrap();
            assert!(r.stream.contains("ip=1.2.3.4"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
