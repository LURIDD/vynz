// Windows accent color: the current song's cover color is applied to the taskbar, Start and
// window borders. Based on YCHstudio's Lux project (https://github.com/YCHstudio/Lux):
// cover color -> accent values under HKCU -> "settings changed" notification.
//
// Differences from Lux: no separate server/process; the user's own colors are backed up to a
// file before the first write and restored when the feature or the app is turned off. If the app
// crashes the backup stays: the next start keeps it if the feature is on, restores it if off.

/// Windows `AccentPalette` order: three lighter shades, the color, three darker shades, complement.
#[cfg(any(target_os = "windows", test))]
fn palette((r, g, b): (u8, u8, u8)) -> [u8; 32] {
    let mix = |to: f32, k: f32| [r, g, b].map(|c| (c as f32 + (to - c as f32) * k).round() as u8);
    let tones = [mix(255.0, 0.6), mix(255.0, 0.4), mix(255.0, 0.2), [r, g, b], mix(0.0, 0.25), mix(0.0, 0.45), mix(0.0, 0.65), [r, g, b]];
    let mut out = [0u8; 32];
    for (slot, t) in out.chunks_exact_mut(4).zip(tones) {
        slot[..3].copy_from_slice(&t);
    }
    out
}

/// 0xAABBGGRR (most accent values).
#[cfg(any(target_os = "windows", test))]
fn abgr(r: u8, g: u8, b: u8) -> u32 {
    u32::from_be_bytes([0xFF, b, g, r])
}

/// 0xAARRGGBB (only DWM `Colorization*`); alpha 0xC4 is what Windows itself writes.
#[cfg(any(target_os = "windows", test))]
fn argb(r: u8, g: u8, b: u8) -> u32 {
    u32::from_be_bytes([0xC4, r, g, b])
}

#[cfg(target_os = "windows")]
pub use imp::{set_color, set_enabled, shutdown};

#[cfg(not(target_os = "windows"))]
pub fn set_enabled(_on: bool) {}
#[cfg(not(target_os = "windows"))]
pub fn set_color(_rgb: (u8, u8, u8)) {}
#[cfg(not(target_os = "windows"))]
pub fn shutdown() {}

#[cfg(target_os = "windows")]
mod imp {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, RecvTimeoutError, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    use serde::{Deserialize, Serialize};
    use windows::core::{s, w, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND,
        RRF_RT_ANY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    const ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
    const DWM: &str = r"Software\Microsoft\Windows\DWM";
    const COLORS: &str = r"Control Panel\Colors";

    /// Write only the last color when songs are skipped quickly.
    const SETTLE: Duration = Duration::from_millis(400);

    enum Msg {
        Enable(bool),
        Color((u8, u8, u8)),
        Quit(Sender<()>),
    }

    /// Registry value: type + raw bytes.
    type Raw = (u32, Vec<u8>);

    #[derive(Serialize, Deserialize)]
    struct Saved {
        key: String,
        name: String,
        /// None: the value did not exist, so restoring deletes it
        value: Option<Raw>,
    }

    static TX: OnceLock<Mutex<Sender<Msg>>> = OnceLock::new();

    fn send(m: Msg) {
        let tx = TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new().name("win-accent".into()).spawn(move || run(rx)).ok();
            Mutex::new(tx)
        });
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(m);
        }
    }

    pub fn set_enabled(on: bool) {
        send(Msg::Enable(on));
    }

    pub fn set_color(rgb: (u8, u8, u8)) {
        send(Msg::Color(rgb));
    }

    /// The app is closing: restore the user's colors and wait (briefly) for it to finish.
    pub fn shutdown() {
        let (tx, rx) = mpsc::channel();
        send(Msg::Quit(tx));
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }

    fn backup_path() -> PathBuf {
        crate::paths::data_dir().join("windows-accent-backup.json")
    }

    fn run(rx: mpsc::Receiver<Msg>) {
        let path = backup_path();
        let mut on = false;
        let mut want: Option<(u8, u8, u8)> = None;
        let mut applied: Option<(u8, u8, u8)> = None;
        loop {
            let pending = on && want.is_some() && want != applied;
            let msg = if pending {
                rx.recv_timeout(SETTLE)
            } else {
                rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match msg {
                Ok(Msg::Color(c)) => want = Some(c),
                Ok(Msg::Enable(v)) => {
                    on = v;
                    if !on {
                        restore(&path);
                        applied = None;
                    }
                }
                Ok(Msg::Quit(done)) => {
                    restore(&path);
                    let _ = done.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(c) = want {
                        if let Err(e) = apply(&path, c) {
                            eprintln!("could not apply the Windows accent color: {e}");
                        }
                        // Do not keep retrying the same color after an error; the next song tries again.
                        applied = Some(c);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn values(rgb: (u8, u8, u8)) -> Vec<(&'static str, &'static str, Raw)> {
        let (r, g, b) = rgb;
        let dw = |v: u32| (REG_DWORD.0, v.to_le_bytes().to_vec());
        let accent = super::abgr(r, g, b);
        let pal = super::palette(rgb);
        let start = super::abgr(pal[16], pal[17], pal[18]); // one shade darker, as Windows does
        let glass = super::argb(r, g, b);
        let text: Raw = (REG_SZ.0, format!("{r} {g} {b}\0").encode_utf16().flat_map(u16::to_le_bytes).collect());
        vec![
            // Let Start and the taskbar use the accent color
            (PERSONALIZE, "ColorPrevalence", dw(1)),
            (PERSONALIZE, "AccentColor", dw(accent)),
            (ACCENT, "AccentPalette", (REG_BINARY.0, pal.to_vec())),
            (ACCENT, "AccentColor", dw(accent)),
            (ACCENT, "AccentColorMenu", dw(accent)),
            (ACCENT, "StartColorMenu", dw(start)),
            (DWM, "AccentColor", dw(accent)),
            (DWM, "ColorizationColor", dw(glass)),
            (DWM, "ColorizationAfterglow", dw(glass)),
            (COLORS, "Hilight", text.clone()),
            (COLORS, "HotTrackingColor", text.clone()),
            (COLORS, "AccentColor", text),
        ]
    }

    fn apply(path: &Path, rgb: (u8, u8, u8)) -> Result<(), String> {
        let vals = values(rgb);
        backup(path, vals.iter().map(|(k, n, _)| (*k, *n)))?;
        for (key, name, raw) in &vals {
            write(key, name, raw)?;
        }
        notify();
        Ok(())
    }

    /// Saves the original values once. An existing backup is left alone: by then the registry
    /// holds our own color. If the backup cannot be written, the color is not changed either.
    fn backup<'a>(path: &Path, items: impl Iterator<Item = (&'a str, &'a str)>) -> Result<(), String> {
        if path.exists() {
            return Ok(());
        }
        let mut saved = Vec::new();
        for (key, name) in items {
            saved.push(Saved { key: key.into(), name: name.into(), value: read(key, name)? });
        }
        let json = serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?;
        crate::paths::write_atomic(path, &json).map_err(|e| format!("could not write the backup: {e}"))
    }

    fn restore(path: &Path) {
        let Ok(raw) = std::fs::read(path) else { return };
        match put_back(&raw) {
            Ok(()) => {
                let _ = std::fs::remove_file(path);
            }
            Err(e) => eprintln!("could not restore the Windows accent color: {e}"),
        }
        notify();
    }

    fn put_back(raw: &[u8]) -> Result<(), String> {
        let saved: Vec<Saved> = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
        let mut res = Ok(());
        for s in &saved {
            let r = match &s.value {
                Some(v) => write(&s.key, &s.name, v),
                None => delete(&s.key, &s.name),
            };
            // If one fails, still restore the rest
            if r.is_err() {
                res = r;
            }
        }
        res
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read(key: &str, name: &str) -> Result<Option<Raw>, String> {
        let (k, n) = (wide(key), wide(name));
        let mut ty = REG_VALUE_TYPE::default();
        let mut buf = vec![0u8; 1024];
        let mut len = buf.len() as u32;
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(k.as_ptr()),
                PCWSTR(n.as_ptr()),
                RRF_RT_ANY | RRF_NOEXPAND,
                Some(&mut ty),
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if r.is_err() {
            return Err(format!("{key}\\{name} could not be read: {r:?}"));
        }
        buf.truncate(len as usize);
        Ok(Some((ty.0, buf)))
    }

    fn write(key: &str, name: &str, (ty, data): &Raw) -> Result<(), String> {
        let (k, n) = (wide(key), wide(name));
        let r = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), *ty, Some(data.as_ptr().cast()), data.len() as u32)
        };
        if r.is_err() { Err(format!("{key}\\{name} could not be written: {r:?}")) } else { Ok(()) }
    }

    fn delete(key: &str, name: &str) -> Result<(), String> {
        let (k, n) = (wide(key), wide(name));
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())) };
        if r.is_err() && r != ERROR_FILE_NOT_FOUND { Err(format!("{key}\\{name} could not be deleted: {r:?}")) } else { Ok(()) }
    }

    /// Tell open windows and Explorer that the colors changed (Explorer is not restarted).
    fn notify() {
        unsafe {
            // The function Lux calls; it is undocumented in user32, so it is looked up by name.
            if let Some(f) = GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("UpdatePerUserSystemParameters"))) {
                let f: unsafe extern "system" fn(u32, i32) -> i32 = std::mem::transmute(f);
                f(1, 1);
            }
            let area = w!("ImmersiveColorSet");
            SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Does not touch the real color settings: it works in its own test key.
        #[test]
        fn backup_then_restore_brings_back_originals() {
            let key = format!(r"Software\VynzTest\accent-{}", std::process::id());
            let path = std::env::temp_dir().join(format!("vynz-accent-{}.json", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let orig: Raw = (REG_DWORD.0, vec![1, 2, 3, 4]);
            let ours: Raw = (REG_DWORD.0, vec![9, 9, 9, 9]);
            write(&key, "var", &orig).unwrap();

            let items = || [(key.as_str(), "var"), (key.as_str(), "missing")].into_iter();
            backup(&path, items()).unwrap();
            write(&key, "var", &ours).unwrap();
            write(&key, "missing", &ours).unwrap();
            // Second song: the backup must not be overwritten with our color
            backup(&path, items()).unwrap();
            put_back(&std::fs::read(&path).unwrap()).unwrap();

            let (a, b) = (read(&key, "var").unwrap(), read(&key, "missing").unwrap());
            let _ = std::fs::remove_file(&path);
            let k = wide(&key);
            unsafe {
                let _ = windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
                // Deleted only if empty
                let _ = windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, w!(r"Software\VynzTest"));
            }
            assert_eq!(a, Some(orig));
            assert_eq!(b, None, "a value that did not exist must be deleted");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_byte_orders() {
        assert_eq!(abgr(0x74, 0x4D, 0xA9), 0xFFA9_4D74);
        assert_eq!(argb(0x74, 0x4D, 0xA9), 0xC474_4DA9);
    }

    #[test]
    fn palette_goes_light_to_dark_around_the_color() {
        let p = palette((0x74, 0x4D, 0xA9));
        assert_eq!(&p[12..16], &[0x74, 0x4D, 0xA9, 0]);
        let sum = |i: usize| p[i * 4..i * 4 + 3].iter().map(|c| *c as u32).sum::<u32>();
        assert!((0..6).all(|i| sum(i) > sum(i + 1)));
    }
}
