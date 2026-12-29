//! Cửa sổ và các lệnh `win_*`. Chủ: F5.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::window::{Color, WindowBuilder};
use tauri::{
    AppHandle, Emitter, EventTarget, LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl,
};

use crate::state::AppState;
use crate::types::EVENT_MAXIMIZE;

const WIDTH: f64 = 1280.0;
const HEIGHT: f64 = 800.0;
const BACKGROUND: Color = Color(0x11, 0x13, 0x18, 0xff);
/// Nền tối hơn: tín hiệu ẩn danh thấy ngay từ khung trống lúc khởi động.
const INCOGNITO_BACKGROUND: Color = Color(0x1b, 0x15, 0x26, 0xff);

/// Label các cửa sổ đang phóng to, để chỉ phát sự kiện khi trạng thái ĐỔI.
static MAXIMIZED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Label webview vỏ giao diện của một cửa sổ: `win-3` -> `chrome-3`.
pub fn chrome_label(window_label: &str) -> String {
    window_label.replacen("win-", "chrome-", 1)
}

/// Tạo cửa sổ + webview vỏ giao diện + thẻ đầu tiên.
///
/// Trên Windows KHÔNG được gọi từ lệnh đồng bộ hay event handler (deadlock).
pub fn create_window(app: &AppHandle, incognito: bool) -> tauri::Result<()> {
    let n = app
        .state::<AppState>()
        .next_window
        .fetch_add(1, Ordering::Relaxed)
        + 1;
    let label = format!("win-{n}");

    let background = if incognito {
        INCOGNITO_BACKGROUND
    } else {
        BACKGROUND
    };

    let window = WindowBuilder::new(app, &label)
        .title("TuringScholar")
        .inner_size(WIDTH, HEIGHT)
        .min_inner_size(900.0, 560.0)
        .center()
        .decorations(false)
        .background_color(background)
        // Hiện khi giao diện tải xong, tránh nháy khung trống.
        .visible(false)
        .build()?;

    let built = build_contents(app, &window, incognito, background);
    if built.is_err() {
        // Không để lại một cửa sổ ẩn mà người dùng không đóng được.
        let _ = window.destroy();
    }
    built
}

fn build_contents(
    app: &AppHandle,
    window: &tauri::Window,
    incognito: bool,
    background: Color,
) -> tauri::Result<()> {
    let label = window.label();
    let builder = WebviewBuilder::new(chrome_label(label), WebviewUrl::App("index.html".into()))
        .auto_resize()
        .disable_drag_drop_handler()
        .background_color(background);
    let builder = crate::session::configure_chrome(builder, incognito);
    let builder = crate::navigation::configure_chrome(builder, app);
    let shown = AtomicBool::new(false);
    let builder = builder.on_page_load(move |webview, payload| {
        // Chỉ lần đầu: tải lại giao diện không được giành tiêu điểm.
        if payload.event() == PageLoadEvent::Finished && !shown.swap(true, Ordering::Relaxed) {
            let window = webview.window();
            let _ = window.show();
            let _ = window.set_focus();
            let _ = webview.set_focus();
        }
    });
    window.add_child(
        builder,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(WIDTH, HEIGHT),
    )?;
    // Tauri chỉ tự gắn vùng kéo đổi cỡ cho cửa sổ không viền một-webview; với
    // webview con, lệnh này gắn nó (mép trên) và đặt nằm trên vỏ giao diện.
    window.set_resizable(true)?;

    crate::tabs::open_tab(app, label, None, incognito)?;
    Ok(())
}

#[tauri::command]
pub async fn win_minimize(webview: Webview) -> Result<(), String> {
    webview.window().minimize().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn win_close(webview: Webview) -> Result<(), String> {
    webview.window().close().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn win_toggle_full_screen(webview: Webview) -> Result<(), String> {
    let window = webview.window();
    let full_screen = window.is_fullscreen().map_err(|e| e.to_string())?;
    window
        .set_fullscreen(!full_screen)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn win_drag_start(webview: Webview) -> Result<(), String> {
    // Hệ điều hành tự kéo, kể cả khôi phục cửa sổ đang phóng to.
    webview.window().start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn win_drag_end(_webview: Webview) -> Result<(), String> {
    // Vòng kéo của hệ điều hành tự dừng khi nhả chuột.
    Ok(())
}

#[tauri::command]
pub async fn win_new_window(app: AppHandle, incognito: Option<bool>) -> Result<(), String> {
    create_window(&app, incognito.unwrap_or(false)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn win_is_maximized(webview: Webview) -> Result<bool, String> {
    webview.window().is_maximized().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn win_toggle_maximize(webview: Webview) -> Result<bool, String> {
    let window = webview.window();
    if window.is_maximized().map_err(|e| e.to_string())? {
        window.unmaximize().map_err(|e| e.to_string())?;
    } else {
        window.maximize().map_err(|e| e.to_string())?;
    }
    window.is_maximized().map_err(|e| e.to_string())
}

/// Đổi kích thước -> bố cục lại thẻ; cửa sổ bị huỷ -> dọn thẻ.
/// Chạy trên luồng chính: không tạo webview từ đây.
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::Resized(_) => {
            crate::tabs::relayout(window.app_handle(), window.label());
            notify_maximize_changed(window);
        }
        tauri::WindowEvent::Destroyed => {
            record_maximized(&mut maximized_windows(), window.label(), false);
            crate::tabs::window_closed(window.app_handle(), window.label());
        }
        _ => {}
    }
}

fn notify_maximize_changed(window: &tauri::Window) {
    // Thu nhỏ một cửa sổ đang phóng to không phải là bỏ phóng to.
    if window.is_minimized().unwrap_or(true) {
        return;
    }
    let Ok(maximized) = window.is_maximized() else {
        return;
    };
    // Khoá được nhả ngay ở cuối câu lệnh này, trước khi phát sự kiện.
    let changed = record_maximized(&mut maximized_windows(), window.label(), maximized);
    if changed {
        let target = EventTarget::webview(chrome_label(window.label()));
        let _ = window.emit_to(target, EVENT_MAXIMIZE, maximized);
    }
}

fn maximized_windows() -> MutexGuard<'static, Option<HashSet<String>>> {
    MAXIMIZED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ghi trạng thái mới của một cửa sổ; `true` nếu khác trạng thái trước đó.
fn record_maximized(state: &mut Option<HashSet<String>>, label: &str, maximized: bool) -> bool {
    let set = state.get_or_insert_default();
    if maximized {
        set.insert(label.to_owned())
    } else {
        set.remove(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_label_follows_window_label() {
        assert_eq!(chrome_label("win-3"), "chrome-3");
        assert_eq!(chrome_label("win-12"), "chrome-12");
    }

    #[test]
    fn maximize_is_reported_only_when_it_changes() {
        let mut state = None;
        assert!(!record_maximized(&mut state, "win-1", false));
        assert!(record_maximized(&mut state, "win-1", true));
        assert!(!record_maximized(&mut state, "win-1", true));
        assert!(record_maximized(&mut state, "win-2", true));
        assert!(record_maximized(&mut state, "win-1", false));
        assert!(!record_maximized(&mut state, "win-1", false));
    }
}
