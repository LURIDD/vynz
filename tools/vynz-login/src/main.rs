#![cfg_attr(windows, windows_subsystem = "windows")]
//! Vynz YouTube Music giriş yardımcısı (Y15).
//!
//! Ayrı bir pencerede Google girişini açar. Kullanıcı giriş yapıp music.youtube.com'a
//! dönünce youtube.com çerezlerini okur ve tek satır JSON olarak verir, sonra kapanır.
//! Gizli (incognito) web görünümü kullanılır: çerezler diske yazılmaz.
//!
//! Çıktı (stdout, tek satır):
//!   {"cookie": "a=b; c=d"}   giriş tamam
//!   {"cancel": true}         pencere kapatıldı
//!   {"error": "..."}         web görünümü kurulamadı
//!
//! `--out DOSYA`: çerezi stdout yerine 0600 izinli dosyaya yazar; stdout'a yalnız çerez adları
//! gider (deneme sırasında değer ekrana düşmesin).

use std::cell::Cell;
use std::io::Write;
use std::rc::Rc;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::{PageLoadEvent, WebViewBuilder};

const START: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
/// Oturum açıldığını gösteren çerez (SAPISIDHASH bundan üretilir).
const SESSION_COOKIE: &str = "__Secure-3PAPISID";

fn emit(v: serde_json::Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn write_private(path: &str, text: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        f.write_all(text.as_bytes())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, text)
    }
}

/// NVIDIA sürücüsünde WebKitGTK'nin DMABUF çizicisi X11'de tampon ayıramıyor ("Failed to create
/// GBM buffer") ve pencere boş kalıyor. Giriş sayfası için ekran kartı gerekmez; çizici kapatılır.
/// Kullanıcı bu değişkenlerden birini kendisi verdiyse dokunulmaz.
#[cfg(target_os = "linux")]
fn nvidia_workaround() {
    const OFF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    let user_set = [OFF, "WEBKIT_DMABUF_RENDERER_FORCE_SHM"].iter().any(|k| std::env::var_os(k).is_some());
    if !user_set && std::path::Path::new("/proc/driver/nvidia/version").exists() {
        std::env::set_var(OFF, "1");
    }
}

fn main() {
    // GTK ve web süreci başlamadan önce; henüz tek iş parçacığı var.
    #[cfg(target_os = "linux")]
    nvidia_workaround();

    let args: Vec<String> = std::env::args().collect();
    let out_path = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).cloned();
    let user_agent = std::env::var("VYNZ_LOGIN_UA").ok();
    let title = args.iter().position(|a| a == "--title").and_then(|i| args.get(i + 1)).cloned()
        .unwrap_or_else(|| "Vynz · YouTube Music".to_string());

    let event_loop = EventLoop::new();
    let window = match WindowBuilder::new()
        .with_title(&title)
        .with_inner_size(LogicalSize::new(520.0, 760.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            emit(serde_json::json!({"error": format!("pencere: {e}")}));
            std::process::exit(1);
        }
    };

    // Sayfa yüklendi olayı ana iş parçacığında gelir; döngü bayrağa bakıp çerezleri okur.
    let on_music = Rc::new(Cell::new(false));
    let flag = on_music.clone();
    let mut builder = WebViewBuilder::new()
        .with_url(START)
        .with_incognito(true)
        .with_on_page_load_handler(move |ev, url| {
            if matches!(ev, PageLoadEvent::Finished) && url.starts_with("https://music.youtube.com/") {
                flag.set(true);
            }
        });
    if let Some(ua) = &user_agent {
        builder = builder.with_user_agent(ua);
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(vbox) => builder.build_gtk(vbox),
            None => {
                emit(serde_json::json!({"error": "gtk kutusu yok"}));
                std::process::exit(1);
            }
        }
    };
    let webview = match built {
        Ok(w) => w,
        Err(e) => {
            emit(serde_json::json!({"error": format!("web görünümü: {e}")}));
            std::process::exit(1);
        }
    };

    let tick = Duration::from_millis(500);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + tick);
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                emit(serde_json::json!({"cancel": true}));
                *control_flow = ControlFlow::Exit;
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) if on_music.get() => {
                let Ok(all) = webview.cookies() else { return };
                let yt: Vec<_> = all
                    .iter()
                    .filter(|c| c.domain().is_some_and(|d| d.trim_start_matches('.').ends_with("youtube.com")))
                    .collect();
                if !yt.iter().any(|c| c.name() == SESSION_COOKIE) {
                    return; // henüz giriş yapılmadı (ya da yönlendirme sürüyor)
                }
                let header = yt.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; ");
                match &out_path {
                    Some(p) => {
                        let names: Vec<&str> = yt.iter().map(|c| c.name()).collect();
                        match write_private(p, &header) {
                            Ok(()) => emit(serde_json::json!({"saved": p, "names": names, "len": header.len()})),
                            Err(e) => emit(serde_json::json!({"error": format!("yazılamadı: {e}")})),
                        }
                    }
                    None => emit(serde_json::json!({"cookie": header})),
                }
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
