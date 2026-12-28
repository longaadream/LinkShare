#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use linkshare::{
    app::{App, check},
    platform,
};
use serde_json::Value;
use std::{io, path::PathBuf};
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::Mutex;

struct Service {
    state: Mutex<App>,
    #[cfg(debug_assertions)]
    qa: Option<PathBuf>,
}

#[tauri::command]
async fn link_command(
    op: String,
    data: Value,
    service: State<'_, Service>,
) -> Result<Value, String> {
    #[cfg(debug_assertions)]
    if op == "qa" {
        if let Some(dir) = &service.qa {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("report.txt"))
            {
                let _ = writeln!(f, "{}", data.as_str().unwrap_or(""));
            }
        }
        return Ok(Value::Null);
    }
    if op.len() > 20 || data.to_string().len() > 16384 {
        return Err("请求过大".into());
    }
    if op == "check" {
        let (p, h) = service
            .state
            .lock()
            .await
            .diagnostic(&data)
            .map_err(|e| e.to_string())?;
        return check(p, &h).await.map_err(|e| e.to_string());
    }
    service
        .state
        .lock()
        .await
        .handle(&op, data)
        .await
        .map_err(|e| e.to_string())
}

// Share the mutex name with v2.0 so both builds never own the same gateway.
#[cfg(windows)]
fn instance(_dir: &std::path::Path) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::{
        os::windows::io::{FromRawHandle, OwnedHandle},
        ptr::null,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    };
    let name = if cfg!(debug_assertions) {
        r"Local\LinkShare_2_Debug"
    } else {
        r"Local\LinkShare_2"
    };
    let name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        let h = CreateMutexW(null(), 0, name.as_ptr());
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let handle = OwnedHandle::from_raw_handle(h);
        if exists {
            return Err(io::Error::other("LinkShare 已在运行，请切换到原窗口。"));
        }
        Ok(handle)
    }
}
#[cfg(unix)]
fn instance(dir: &std::path::Path) -> io::Result<std::fs::File> {
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("instance.lock"))?;
    f.try_lock()
        .map_err(|_| io::Error::other("LinkShare 已在运行，请切换到原窗口。"))?;
    Ok(f)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let base: PathBuf = platform::data_dir();
    #[cfg(debug_assertions)]
    let qa = std::env::var_os("LINKSHARE_QA").map(PathBuf::from);
    #[cfg(debug_assertions)]
    let base = qa.clone().unwrap_or(base);
    std::fs::create_dir_all(&base)?;
    let guard = instance(&base)?;
    let state = Mutex::new(App::load(base.join("profiles.dat")));
    let app = tauri::Builder::default()
        .manage(guard)
        .manage(Service {
            state,
            #[cfg(debug_assertions)]
            qa: qa.clone(),
        })
        .invoke_handler(tauri::generate_handler![link_command])
        .setup(move |app| {
            let window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("LinkShare")
                    .inner_size(1024.0, 760.0)
                    .min_inner_size(740.0, 550.0)
                    .incognito(true)
                    .zoom_hotkeys_enabled(false)
                    .devtools(false)
                    .disable_drag_drop_handler()
                    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                    .on_navigation(|u| {
                        matches!(
                            (u.scheme(), u.host_str()),
                            ("tauri", Some("localhost"))
                                | ("http" | "https", Some("tauri.localhost"))
                        ) && matches!(u.path(), "/" | "/index.html")
                    });
            #[cfg(windows)]
            let window = window.data_directory(base.join("WebView2"));
            #[cfg(debug_assertions)]
            let window = if qa.is_some() {
                let b = window
                    .position(-6000., 0.)
                    .focused(false)
                    .initialization_script(format!(
                        "window.addEventListener('DOMContentLoaded',()=>{{\n{}\n}});",
                        include_str!("../tests/ui.js")
                    ));
                if std::env::var_os("LINKSHARE_SMALL").is_some() {
                    b.inner_size(780., 595.)
                } else {
                    b
                }
            } else {
                window
            };
            let main = window.build()?;
            let h = app.handle().clone();
            main.on_window_event(move |e| {
                if matches!(e, WindowEvent::CloseRequested { .. }) {
                    tauri::async_runtime::block_on(async {
                        let s = h.state::<Service>();
                        let _ = s.state.lock().await.handle("stop", Value::Null).await;
                    });
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|_, _| {});
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                MB_ICONINFORMATION, MB_OK, MessageBoxW,
            };
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
            MessageBoxW(
                std::ptr::null_mut(),
                wide(&e.to_string()).as_ptr(),
                wide("LinkShare").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        #[cfg(not(windows))]
        eprintln!("{e}");
    }
}
