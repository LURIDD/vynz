// Vynz Hesap (Google / Discord Login), Bulut Yedekleme (Cloudflare Workers + D1),
// Yerel Yedek ve Anonim Kurulum Sayacı.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::TrackInfo;

use crate::paths;
use vynz_core::sync as core;
pub use vynz_core::sync::{check_me, login_url, Account, AccountStatus, BackupBundle, MAX_BACKUP_BYTES};
use vynz_core::sync::{agent, b64_decode, b64_encode, now_unix};

const MAX_HISTORY_LINES: usize = 500;
const MAX_COVER_TOTAL: usize = 1_200_000;

#[derive(Clone, Debug, Default)]
pub struct RestoreSummary {
    pub playlists: usize,
    pub likes: usize,
    pub has_settings: bool,
}

#[derive(Clone, Debug)]
pub enum PushOutcome {
    Ok {
        skipped_covers: usize,
        covers_omitted_quota: bool,
    },
    RateLimited {
        retry_after: u64,
    },
}

fn account_path() -> PathBuf {
    paths::data_dir().join("sync-account.json")
}

fn install_id_path() -> PathBuf {
    paths::data_dir().join("install-id")
}

fn last_ping_path() -> PathBuf {
    paths::cache_dir().join("last-ping")
}

fn write_atomic(path: &Path, bytes: &[u8], secret: bool) -> std::io::Result<()> {
    if secret {
        paths::write_atomic_secret(path, bytes)
    } else {
        paths::write_atomic(path, bytes)
    }
}

pub fn load_account() -> Option<Account> {
    let raw = std::fs::read(account_path()).ok()?;
    let acc: Account = serde_json::from_slice(&raw).ok()?;
    (!acc.token.trim().is_empty()).then_some(acc)
}

pub fn save_account(acc: &Account) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(acc).map_err(|e| e.to_string())?;
    write_atomic(&account_path(), &bytes, true).map_err(|e| format!("hesap kaydedilemedi: {e}"))
}

/// Ortak eşitleme tabanını (`sync-state.json`) sıfırlar; yeni hesapla ilk eşitleme
/// güvenli birleşim (union) yapar ve eski hesabın anahtarları yeni veriyi silmez.
pub fn clear_state() {
    let _ = std::fs::remove_file(state_path());
}

fn login_pending_path() -> PathBuf {
    paths::data_dir().join("login-pending")
}

/// Giriş bu cihazda başlatıldı: tek kullanımlık kodu üretir, saklar ve döndürür.
/// Dosyada durur, çünkü dönüşe kadar uygulama kapanmış olabilir.
pub fn begin_login() -> Result<String, String> {
    let mut raw = [0u8; 16];
    getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
    let nonce: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    write_atomic(&login_pending_path(), format!("{} {nonce}", now()).as_bytes(), true).map_err(|e| e.to_string())?;
    Ok(nonce)
}

/// Dönen kod bekleyen girişinkiyse kabul edip tüketir. Başkasının gönderdiği `vynz://auth`
/// bağlantısı kullanıcıyı o kişinin hesabına bağlayamaz, bekleyen gerçek girişi de bozamaz.
pub fn take_login(state: &str) -> bool {
    let p = login_pending_path();
    let ok = login_expected(std::fs::read_to_string(&p).ok().as_deref(), state, now());
    if ok {
        let _ = std::fs::remove_file(&p);
    }
    ok
}

fn login_expected(pending: Option<&str>, state: &str, now: u64) -> bool {
    let Some((started, nonce)) = pending.and_then(|p| p.trim().split_once(' ')) else { return false };
    nonce.len() == 32 && nonce == state && started.parse::<u64>().is_ok_and(|s| s <= now && now - s <= 30 * 60)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn clear_account() {
    let _ = std::fs::remove_file(account_path());
    clear_state();
}

/// Sunucudaki oturumu sonlandırır ve yerel oturum dosyasını siler.
pub fn logout(token: &str) {
    core::logout_remote(token);
    clear_account();
}

/// Bulut hesabını ve buluttaki yedeği tamamen siler (KVKK); yerel veriler korunur.
pub fn delete_account(token: &str) -> Result<(), String> {
    core::delete_remote(token)?;
    clear_account();
    Ok(())
}

fn read_json_opt(path: &Path) -> Option<serde_json::Value> {
    let raw = std::fs::read(path).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn is_safe_cover_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && (name.ends_with(".png") || name.ends_with(".jpg") || name.ends_with(".jpeg") || name.ends_with(".webp"))
}

fn jpeg_cover_name(orig: &str) -> String {
    if orig.ends_with(".jpg") || orig.ends_with(".jpeg") {
        orig.to_string()
    } else if let Some(stem) = orig.rsplit_once('.').map(|(s, _)| s) {
        format!("{stem}.jpg")
    } else {
        format!("{orig}.jpg")
    }
}

/// JPEG'e çevrilmiş kapak adlarını (`pl-123.png` → `pl-123.jpg`) listedeki `image` alanıyla eşleştirir.
fn normalize_list_cover_names(lists: &mut [core::Playlist], covers: &HashMap<String, String>) {
    for p in lists.iter_mut() {
        if !p.image.is_empty() && !covers.contains_key(&p.image) {
            let jpg = jpeg_cover_name(&p.image);
            if covers.contains_key(&jpg) {
                p.image = jpg;
            }
        }
    }
}

fn normalize_library_value_covers(lib: &mut serde_json::Value, covers: &HashMap<String, String>) {
    let Some(arr) = lib.as_array_mut() else { return };
    for pl in arr.iter_mut() {
        let Some(img) = pl.get("image").and_then(serde_json::Value::as_str).map(str::to_string) else {
            continue;
        };
        if !img.is_empty() && !covers.contains_key(&img) {
            let jpg = jpeg_cover_name(&img);
            if covers.contains_key(&jpg) {
                if let Some(obj) = pl.as_object_mut() {
                    obj.insert("image".into(), serde_json::Value::String(jpg));
                }
            }
        }
    }
}

/// Tüm yerel kullanıcı verilerini tek pakette toplar.
/// Dönen tuple: `(paket, sığmayan_kapak_sayısı, toplam_yerel_kapak_sayısı)`.
pub fn build_bundle_with_opts(include_covers: bool, max_cover_bytes: usize) -> (BackupBundle, usize, usize) {
    let data = paths::data_dir();
    let cfg = paths::config_dir();
    let mut library = read_json_opt(&data.join("library.json"));
    let mut playlist_covers = HashMap::new();
    let cover_dir = data.join("playlist-covers");
    let mut cover_bytes = 0usize;
    let mut skipped_covers = 0usize;
    let mut seen_covers: HashMap<String, Option<String>> = HashMap::new();
    let mut total_local_covers = 0usize;

    if let Some(arr) = library.as_mut().and_then(serde_json::Value::as_array_mut) {
        for pl in arr.iter_mut() {
            let Some(img) = pl.get("image").and_then(serde_json::Value::as_str).map(str::to_string) else {
                continue;
            };
            if !is_safe_cover_name(&img) {
                continue;
            }
            if let Some(mapped) = seen_covers.get(&img) {
                if let Some(new_name) = mapped {
                    if let Some(obj) = pl.as_object_mut() {
                        obj.insert("image".into(), serde_json::Value::String(new_name.clone()));
                    }
                }
                continue;
            }
            let path = cover_dir.join(&img);
            if !path.exists() {
                seen_covers.insert(img, None);
                continue;
            }
            total_local_covers += 1;
            if !include_covers {
                seen_covers.insert(img, None);
                continue;
            }
            let Ok(jpeg_bytes) = crate::art::encode_cover_jpeg(&path) else {
                seen_covers.insert(img, None);
                continue;
            };
            let enc = b64_encode(&jpeg_bytes);
            let backup_name = jpeg_cover_name(&img);
            if cover_bytes.saturating_add(enc.len()) <= max_cover_bytes {
                cover_bytes += enc.len();
                playlist_covers.insert(backup_name.clone(), enc);
                if let Some(obj) = pl.as_object_mut() {
                    obj.insert("image".into(), serde_json::Value::String(backup_name.clone()));
                }
                seen_covers.insert(img, Some(backup_name));
            } else {
                skipped_covers += 1;
                seen_covers.insert(img, None);
            }
        }
    }
    let history_tail = std::fs::read_to_string(data.join("history.jsonl"))
        .ok()
        .map(|s| {
            let lines: Vec<String> = s.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
            let skip = lines.len().saturating_sub(MAX_HISTORY_LINES);
            lines.into_iter().skip(skip).collect()
        })
        .unwrap_or_default();
    let bundle = BackupBundle {
        version: 1,
        exported_at: now_unix(),
        library,
        likes: read_json_opt(&data.join("likes.json")),
        dislikes: read_json_opt(&data.join("dislikes.json")),
        boosts: read_json_opt(&data.join("boosts.json")),
        lyric_offsets: read_json_opt(&data.join("lyric-offsets.json")),
        settings: read_json_opt(&cfg.join("settings.json")),
        history_tail,
        playlist_covers,
        stats_monthly: None,
    };
    (bundle, skipped_covers, total_local_covers)
}

/// Tüm yerel kullanıcı verilerini (listeler, kapakları, beğeniler, zevkler, ayarlar, son geçmiş) tek pakette toplar.
#[allow(dead_code)]
pub fn build_bundle() -> BackupBundle {
    build_bundle_with_opts(true, MAX_COVER_TOTAL).0
}

/// Yedek paketini yerel diske atomik olarak geri yükler.
pub fn apply_bundle(b: &BackupBundle) -> Result<RestoreSummary, String> {
    let data = paths::data_dir();
    let cfg = paths::config_dir();
    let mut sum = RestoreSummary::default();
    if let Some(lib) = &b.library {
        let mut lib_norm = lib.clone();
        if !b.playlist_covers.is_empty() {
            normalize_library_value_covers(&mut lib_norm, &b.playlist_covers);
        }
        if let Some(arr) = lib_norm.as_array() {
            sum.playlists = arr.len();
        }
        let bytes = serde_json::to_vec_pretty(&lib_norm).map_err(|e| e.to_string())?;
        write_atomic(&data.join("library.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(likes) = &b.likes {
        if let Some(arr) = likes.as_array() {
            sum.likes = arr.len();
        } else if let Some(obj) = likes.as_object() {
            sum.likes = obj.len();
        }
        let bytes = serde_json::to_vec_pretty(likes).map_err(|e| e.to_string())?;
        write_atomic(&data.join("likes.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(dislikes) = &b.dislikes {
        let bytes = serde_json::to_vec_pretty(dislikes).map_err(|e| e.to_string())?;
        write_atomic(&data.join("dislikes.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(boosts) = &b.boosts {
        let bytes = serde_json::to_vec_pretty(boosts).map_err(|e| e.to_string())?;
        write_atomic(&data.join("boosts.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(offsets) = &b.lyric_offsets {
        let bytes = serde_json::to_vec_pretty(offsets).map_err(|e| e.to_string())?;
        write_atomic(&data.join("lyric-offsets.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if let Some(settings) = &b.settings {
        sum.has_settings = true;
        let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        write_atomic(&cfg.join("settings.json"), &bytes, false).map_err(|e| e.to_string())?;
    }
    if !b.history_tail.is_empty() {
        let mut body = b.history_tail.join("\n");
        body.push('\n');
        write_atomic(&data.join("history.jsonl"), body.as_bytes(), false).map_err(|e| e.to_string())?;
    }
    if !b.playlist_covers.is_empty() {
        let cover_dir = data.join("playlist-covers");
        for (name, b64) in &b.playlist_covers {
            if !is_safe_cover_name(name) {
                continue;
            }
            if let Some(bytes) = b64_decode(b64) {
                let _ = write_atomic(&cover_dir.join(name), &bytes, false);
            }
        }
    }
    Ok(sum)
}

/// Yerel dosyaya tek tıkla tam yedek al (kapak sınırı olmadan).
pub fn export_to_file(path: &Path) -> Result<usize, String> {
    let (b, _, _) = build_bundle_with_opts(true, usize::MAX);
    let bytes = serde_json::to_vec_pretty(&b).map_err(|e| e.to_string())?;
    write_atomic(path, &bytes, false).map_err(|e| format!("yedek yazılamadı: {e}"))?;
    Ok(bytes.len())
}

/// Yerel yedek dosyasından geri yükle.
pub fn import_from_file(path: &Path) -> Result<RestoreSummary, String> {
    let raw = std::fs::read(path).map_err(|e| format!("yedek okunamadı: {e}"))?;
    let b: BackupBundle = serde_json::from_slice(&raw).map_err(|e| format!("geçersiz yedek dosyası: {e}"))?;
    apply_bundle(&b)
}

/// Senkronun ortak tabanı: son başarılı eşitlemedeki beğeni, beğenmeme, liste ve söz kayması hâli.
/// Üç yönlü birleştirme bununla iki taraftaki silmeleri ayırt eder.
#[derive(Default, Serialize, Deserialize)]
struct SyncState {
    #[serde(default)]
    likes_base: Vec<String>,
    #[serde(default)]
    dislikes_base: core::DislikesBase,
    #[serde(default)]
    library_base: core::LibraryBase,
    #[serde(default)]
    lyric_offsets_base: core::LyricOffsets,
    #[serde(default)]
    boosts_base: Vec<String>,
    /// Eski (cihazsız) dinleme satırları bu cihaza yazıldı mı.
    #[serde(default)]
    tagged: bool,
}

fn state_path() -> PathBuf {
    paths::data_dir().join("sync-state.json")
}

fn load_state() -> SyncState {
    std::fs::read(state_path()).ok().and_then(|r| serde_json::from_slice(&r).ok()).unwrap_or_default()
}

/// Bu kurulumun cihaz kimliği (dinleme satırlarında ve aylık özetlerde).
pub fn device_id() -> String {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| format!("pc-{}", &ensure_install_hash()[..12])).clone()
}

/// Cihaz alanı olmayan (eski) satırları bu cihaza yaz.
fn tag_untagged(lines: &[String], device: &str) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            if l.contains("\"device\"") {
                return l.clone();
            }
            match serde_json::from_str::<serde_json::Value>(l) {
                Ok(serde_json::Value::Object(mut m)) if !m.contains_key("device") => {
                    m.insert("device".into(), serde_json::Value::String(device.to_string()));
                    serde_json::to_string(&m).unwrap_or_else(|_| l.clone())
                }
                _ => l.clone(),
            }
        })
        .collect()
}

/// Yerel geçmiş satırları; ilk eşitlemeden önceki cihazsız satırlar bu cihaza yazılmış olarak.
pub fn local_history_lines() -> Vec<String> {
    let lines = crate::history::History::raw_lines();
    if load_state().tagged {
        lines
    } else {
        tag_untagged(&lines, &device_id())
    }
}

fn to_core_lists(lists: &[crate::library::Playlist]) -> Vec<core::Playlist> {
    lists.iter().filter_map(|p| serde_json::to_value(p).ok().and_then(|v| serde_json::from_value(v).ok())).collect()
}

fn from_core_lists(lists: &[core::Playlist]) -> Vec<crate::library::Playlist> {
    lists.iter().filter_map(|p| serde_json::to_value(p).ok().and_then(|v| serde_json::from_value(v).ok())).collect()
}

/// Bulutla eşitlemenin sonucu. Arayüz iş parçacığında `apply_synced` ile uygulanır.
pub struct Synced {
    /// Eşitleme başlarken alınan yerel hâl: arada yapılan değişiklikler bununla korunur.
    snap: core::LocalSnapshot,
    snap_boosts: Vec<String>,
    synced: core::LocalData,
    boosts: Vec<TrackInfo>,
    likes_base: Vec<String>,
    dislikes_base: core::DislikesBase,
    library_base: core::LibraryBase,
    lyric_offsets_base: core::LyricOffsets,
    boosts_base: Vec<String>,
    /// Buluttaki yedek (geri yüklemede ayarlar ve kapaklar buradan).
    pub remote: Option<BackupBundle>,
    pub outcome: PushOutcome,
}

fn owned_differ(a: &BackupBundle, b: &BackupBundle) -> bool {
    a.settings != b.settings
        || a.boosts != b.boosts
        || a.playlist_covers != b.playlist_covers
}

/// Bulutla iki yönlü eşitleme (beğeniler, beğenmemeler, listeler, söz kaymaları, dinleme geçmişi, aylık özetler). Bu
/// cihazın ayarları ve liste kapakları da yedeğe yazılır. En fazla bir yükleme yapar.
/// Arka planda çağrılır; sonuç `apply_synced` ile uygulanır.
#[allow(clippy::too_many_arguments)]
pub fn sync(
    token: &str,
    allow_covers: bool,
    max_bytes: usize,
    snap_likes: Vec<TrackInfo>,
    snap_dislikes: core::Dislikes,
    snap_lists: Vec<crate::library::Playlist>,
    snap_lyric_offsets: core::LyricOffsets,
    snap_boosts: Vec<TrackInfo>,
) -> Result<Synced, String> {
    let remote = core::download(token)?;
    let state = load_state();
    let dev = device_id();
    let lines = local_history_lines();
    let mut local_stats = vynz_core::listens::StatsMonthly::new();
    let mine = vynz_core::listens::monthly_from_history(&lines, &dev, crate::stats::utc_offset());
    if !mine.is_empty() {
        local_stats.insert(dev.clone(), mine);
    }
    // Bu cihazın sahip olduğu alanlar bulutu koşulsuz ezmez:
    // - settings: yerel varsayılan/boşken buluttaki özelleştirilmiş ayarlar korunur
    // - boosts: 3 yönlü birleştirme (çekirdek)
    // - playlist_covers: birleşim (buluttaki kapaklar korunur, yereller üstüne yazılır)
    let (local, skipped_covers, total_local_covers) = build_bundle_with_opts(allow_covers, MAX_COVER_TOTAL);
    let base = remote.clone().unwrap_or(BackupBundle { version: 1, ..Default::default() });
    let mut rb = base.clone();
    let local_settings_default = local
        .settings
        .as_ref()
        .and_then(|v| serde_json::from_value::<crate::settings::Settings>(v.clone()).ok())
        .is_none_or(|s| s.is_default_user_prefs());
    rb.settings = if base.settings.is_some() && local_settings_default {
        base.settings.clone()
    } else {
        local.settings
    };
    let remote_boosts = core::bundle_boosts(&base);
    let merged_boosts = core::merge_boosts(&state.boosts_base, &snap_boosts, &remote_boosts);
    let merged_boosts_keys: Vec<String> = merged_boosts.iter().map(TrackInfo::key).collect();
    let remote_boosts_keys: Vec<String> = remote_boosts.iter().map(TrackInfo::key).collect();
    rb.boosts = if merged_boosts.is_empty() && base.boosts.is_none() {
        None
    } else {
        Some(serde_json::json!({ "tracks": merged_boosts }))
    };
    rb.playlist_covers = core::merge_covers(&base.playlist_covers, &local.playlist_covers);
    let orig_core_lists = to_core_lists(&snap_lists);
    let mut core_lists = orig_core_lists.clone();
    normalize_list_cover_names(&mut core_lists, &rb.playlist_covers);
    // PNG/WebP'den JPEG'e çevrilen kapakların yerel .jpg kopyası yoksa diske yaz ki
    // apply_synced sonrası masaüstü yeni .jpg adını sorunsuz okusun.
    let cover_dir = paths::data_dir().join("playlist-covers");
    for (orig, norm) in orig_core_lists.iter().zip(core_lists.iter()) {
        if orig.image != norm.image && is_safe_cover_name(&norm.image) {
            let dst = cover_dir.join(&norm.image);
            if !dst.exists() {
                if let Some(bytes) = rb.playlist_covers.get(&norm.image).and_then(|b64| b64_decode(b64)) {
                    let _ = write_atomic(&dst, &bytes, false);
                }
            }
        }
    }
    let ds = core::sync_device(
        token,
        &state.likes_base,
        &snap_likes,
        &state.dislikes_base,
        &snap_dislikes,
        &state.library_base,
        &core_lists,
        &state.lyric_offsets_base,
        &snap_lyric_offsets,
        &lines,
        &local_stats,
        usize::MAX,
        Some(rb.clone()),
    )?;
    let mut outcome = PushOutcome::Ok { skipped_covers, covers_omitted_quota: !allow_covers && total_local_covers > 0 };
    let mut bundle = ds.bundle.clone();
    if let Some(retry_after) = ds.retry_after {
        outcome = PushOutcome::RateLimited { retry_after };
    } else if ds.bundle.as_ref().map(|b| b.exported_at) == Some(rb.exported_at) && owned_differ(&rb, &base) {
        // Beğeni/beğenmeme/liste/söz kayması/geçmiş değişmedi ama ayarlar ya da kapaklar değişti: yalnız onları yükle.
        let mut b = ds.bundle.clone().unwrap_or(rb);
        b.exported_at = now_unix();
        match core::upload(token, &b, max_bytes)? {
            core::Upload::Ok => bundle = Some(b),
            core::Upload::RateLimited { retry_after } => outcome = PushOutcome::RateLimited { retry_after },
        }
    }
    if matches!(outcome, PushOutcome::Ok { .. }) {
        if let Some(mut acc) = load_account() {
            acc.last_sync = now_unix();
            let _ = save_account(&acc);
        }
    }
    let boosts_base = if matches!(outcome, PushOutcome::Ok { .. }) {
        merged_boosts_keys
    } else {
        remote_boosts_keys
    };
    Ok(Synced {
        snap: core::LocalSnapshot::from_data(&snap_likes, &snap_dislikes, &orig_core_lists, &snap_lyric_offsets),
        snap_boosts: snap_boosts.iter().map(TrackInfo::key).collect(),
        synced: core::LocalData {
            likes: ds.likes,
            dislikes: ds.dislikes,
            library: ds.library,
            lyric_offsets: ds.lyric_offsets,
            history: ds.history,
        },
        boosts: merged_boosts,
        likes_base: ds.likes_base,
        dislikes_base: ds.dislikes_base,
        library_base: ds.library_base,
        lyric_offsets_base: ds.lyric_offsets_base,
        boosts_base,
        remote: remote.map(|_| bundle.unwrap_or(base)),
        outcome,
    })
}

/// Eşitleme sonucunu uygular (arayüz iş parçacığında; dinleme kaydı ve beğeni de orada
/// yazıldığı için yarış olmaz). Eşitleme sürerken yapılan yerel değişiklikler korunur.
/// Yeni (beğeniler, listeler, söz kaymaları) döner.
pub fn apply_synced(
    s: &Synced,
    cur_likes: &[TrackInfo],
    cur_lists: &[crate::library::Playlist],
    cur_offsets: &core::LyricOffsets,
    history: &mut crate::history::History,
) -> (Vec<TrackInfo>, Vec<crate::library::Playlist>, core::LyricOffsets) {
    let cur_dislikes = core::Dislikes {
        tracks: history.disliked_tracks.clone(),
        artists: history.disliked_artists.clone(),
    };
    let current = core::LocalData {
        likes: cur_likes.to_vec(),
        dislikes: cur_dislikes.clone(),
        library: to_core_lists(cur_lists),
        lyric_offsets: cur_offsets.clone(),
        history: local_history_lines(),
    };
    let merged = core::reconcile_synced(&s.snap, &current, &s.synced, usize::MAX);
    if merged.dislikes.base() != cur_dislikes.base() {
        history.set_dislikes(merged.dislikes.tracks, merged.dislikes.artists);
    }
    let cur_boosts = history.boosted_tracks.clone();
    let merged_boosts = core::merge_boosts(&s.snap_boosts, &cur_boosts, &s.boosts);
    if merged_boosts.iter().map(TrackInfo::key).ne(cur_boosts.iter().map(TrackInfo::key)) {
        history.set_boosts(merged_boosts);
    }
    let lists = from_core_lists(&merged.library);
    if merged.history != crate::history::History::raw_lines() {
        history.replace_lines(&merged.history);
    }
    let st = SyncState {
        likes_base: s.likes_base.clone(),
        dislikes_base: s.dislikes_base.clone(),
        library_base: s.library_base.clone(),
        lyric_offsets_base: s.lyric_offsets_base.clone(),
        boosts_base: s.boosts_base.clone(),
        tagged: true,
    };
    if let Ok(bytes) = serde_json::to_vec(&st) {
        let _ = write_atomic(&state_path(), &bytes, false);
    }
    (merged.likes, lists, merged.lyric_offsets)
}

/// Geri yükleme: ayarlar, liste kapakları ve zevkler buluttan yazılır.
/// Beğeniler, beğenmemeler, listeler, söz kaymaları ve geçmiş yerelle birleştirilir (`sync`), üzerine yazılmaz.
pub fn apply_owned(b: &BackupBundle) -> Result<RestoreSummary, String> {
    let owned = BackupBundle {
        version: b.version,
        boosts: b.boosts.clone(),
        settings: b.settings.clone(),
        playlist_covers: b.playlist_covers.clone(),
        ..Default::default()
    };
    let mut sum = apply_bundle(&owned)?;
    sum.playlists = core::bundle_library(b).len();
    sum.likes = core::bundle_likes(b).len();
    Ok(sum)
}

fn ensure_install_hash() -> String {
    let p = install_id_path();
    let raw = std::fs::read_to_string(&p).ok().map(|s| s.trim().to_string()).filter(|s| s.len() >= 16).unwrap_or_else(|| {
        let mut h = Sha256::new();
        h.update(now_unix().to_le_bytes());
        h.update(std::process::id().to_le_bytes());
        if let Ok(d) = std::env::current_exe() {
            h.update(d.to_string_lossy().as_bytes());
        }
        let id = format!("{:x}", h.finalize());
        let _ = write_atomic(&p, id.as_bytes(), false);
        id
    });
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    format!("{:x}", h.finalize())
}

/// Günde en fazla bir kez (sürüm değişince hemen) anonim sürüm/OS sayacı gönderir (kişisel veri veya müzik bilgisi yok).
pub fn ping_once_daily(enabled: bool) {
    if !enabled {
        return;
    }
    let now = now_unix();
    let version = env!("CARGO_PKG_VERSION");
    if let Ok(raw) = std::fs::read_to_string(last_ping_path()) {
        if !ping_due(&raw, now, version) {
            return;
        }
    }
    std::thread::spawn(move || {
        let id_hash = ensure_install_hash();
        let url = core::api("/api/ping");
        let body = serde_json::json!({
            "id": id_hash,
            "version": version,
            "os": std::env::consts::OS,
        });
        if let Ok(resp) = agent().post(&url).header("Content-Type", "application/json").send(body.to_string()) {
            if resp.status().as_u16() == 200 {
                let _ = write_atomic(&last_ping_path(), format!("{now} {version}").as_bytes(), false);
            }
        }
    });
}

/// Son gönderimden 20 saat geçtiyse ya da sürüm değiştiyse (güncelleme hemen sayılsın) gönderilir.
/// Eski biçim yalnız zaman damgasıdır; sürüm bilinmediği için değişmiş sayılır.
fn ping_due(last: &str, now: u64, version: &str) -> bool {
    let mut it = last.split_whitespace();
    let Some(ts) = it.next().and_then(|t| t.parse::<u64>().ok()) else { return true };
    it.next() != Some(version) || now.saturating_sub(ts) >= 20 * 3600
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sayim_surum_degisince_hemen_gider() {
        let now = 1_000_000;
        assert!(!ping_due("999000 0.7.0", now, "0.7.0"));
        assert!(ping_due("999000 0.6.0", now, "0.7.0"));
        assert!(ping_due("999000", now, "0.7.0"));
        assert!(ping_due(&format!("{} 0.7.0", now - 20 * 3600), now, "0.7.0"));
        assert!(ping_due("bozuk", now, "0.7.0"));
    }

    #[test]
    fn yalniz_beklenen_giris_kabul_edilir() {
        let n = "0123456789abcdef0123456789abcdef";
        let p = format!("1000 {n}");
        assert!(!login_expected(None, n, 1000), "uygulama başlatmadı");
        assert!(login_expected(Some(&p), n, 1000));
        assert!(login_expected(Some(&p), n, 1000 + 30 * 60));
        assert!(!login_expected(Some(&p), n, 1001 + 30 * 60), "süresi geçti");
        assert!(!login_expected(Some(&p), n, 999), "saat geri alınmış");
        assert!(!login_expected(Some(&p), "", 1000), "kodsuz bağlantı");
        assert!(!login_expected(Some(&p), "ffffffffffffffffffffffffffffffff", 1000), "başkasının kodu");
        assert!(!login_expected(Some("1000"), "", 1000), "eski biçim");
        assert!(!login_expected(Some("1000 "), "", 1000));
    }

    #[test]
    fn account_display_formats_provider() {
        let a = Account { token: "vynz_123".into(), provider: "discord".into(), name: "LURID".into(), last_sync: 0 };
        assert_eq!(a.display_label(), "LURID (Discord)");
        assert!(login_url("discord", "ab").ends_with("/auth/discord?app=ab"));
        assert!(login_url("google", "ab").ends_with("/auth/google?app=ab"));
        let sample = b"hello vynz cover png \x00\xff\x80";
        assert_eq!(b64_decode(&b64_encode(sample)).as_deref(), Some(sample.as_slice()));
        assert!(is_safe_cover_name("pl-12345.png"));
        assert!(is_safe_cover_name("pl-12345.jpg"));
        assert!(!is_safe_cover_name("../evil.png"));
        assert_eq!(jpeg_cover_name("pl-12345.png"), "pl-12345.jpg");
        assert_eq!(jpeg_cover_name("pl-12345.jpg"), "pl-12345.jpg");
    }

    #[test]
    fn old_sync_state_loads_without_dislikes_base() {
        let old_json = r#"{"likes_base":["0-abc"],"library_base":{"A":["0-1"]},"tagged":true}"#;
        let st: SyncState = serde_json::from_str(old_json).unwrap();
        assert_eq!(st.likes_base, vec!["0-abc"]);
        assert!(st.dislikes_base.tracks.is_empty());
        assert!(st.dislikes_base.artists.is_empty());
        assert!(st.lyric_offsets_base.is_empty());
        assert!(st.tagged);
    }

    #[test]
    fn encode_cover_jpeg_converts_png_to_jpeg() {
        let dir = std::env::temp_dir().join("vynz-test-cover-jpeg");
        let _ = std::fs::create_dir_all(&dir);
        let png_path = dir.join("sample.png");
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([120, 80, 220, 255]));
        img.save(&png_path).unwrap();
        let jpg = crate::art::encode_cover_jpeg(&png_path).unwrap();
        assert!(jpg.len() >= 3 && jpg[0] == 0xFF && jpg[1] == 0xD8 && jpg[2] == 0xFF);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_cover_names_updates_png_and_webp_to_jpg() {
        let mut covers = HashMap::new();
        covers.insert("pl-1.jpg".to_string(), "AAAA".to_string());
        covers.insert("pl-2.jpg".to_string(), "BBBB".to_string());
        let mut lists = vec![
            core::Playlist { name: "A".into(), origin: String::new(), tracks: vec![], image: "pl-1.png".into(), hidden: false, extra: Default::default() },
            core::Playlist { name: "B".into(), origin: String::new(), tracks: vec![], image: "pl-2.webp".into(), hidden: false, extra: Default::default() },
            core::Playlist { name: "C".into(), origin: String::new(), tracks: vec![], image: "missing.png".into(), hidden: false, extra: Default::default() },
        ];
        normalize_list_cover_names(&mut lists, &covers);
        assert_eq!(lists[0].image, "pl-1.jpg");
        assert_eq!(lists[1].image, "pl-2.jpg");
        assert_eq!(lists[2].image, "missing.png");

        let mut v = serde_json::json!([
            {"name": "A", "image": "pl-1.png", "tracks": []},
            {"name": "C", "image": "missing.png", "tracks": []}
        ]);
        normalize_library_value_covers(&mut v, &covers);
        assert_eq!(v[0]["image"], "pl-1.jpg");
        assert_eq!(v[1]["image"], "missing.png");
    }
}
