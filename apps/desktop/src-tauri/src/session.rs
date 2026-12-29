//! Ẩn danh, hồ sơ dữ liệu và quyền thiết bị. Chủ: F7.
//!
//! - Thẻ ẩn danh dùng InPrivate của WebView2: mọi thẻ ẩn danh (mọi cửa sổ) chung
//!   một hồ sơ nằm trong bộ nhớ, tách khỏi hồ sơ thường. Khác Electron một điểm:
//!   hồ sơ bị bỏ ngay khi webview ẩn danh CUỐI CÙNG đóng, không đợi thoát app.
//! - Vỏ giao diện có hồ sơ RIÊNG (thư mục `chrome-profile`), kể cả ở cửa sổ ẩn
//!   danh. WebView2 lưu quyền đã cấp vào hồ sơ theo origin: chung hồ sơ thì thẻ
//!   cùng origin với vỏ (dev: `http://localhost:5173`) được micro mà không hỏi lại.
use std::path::PathBuf;
use std::sync::Once;

use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};
use tauri::webview::{PermissionKind, PermissionResponse, WebviewBuilder};
use tauri::{AppHandle, Webview, Wry};

/// Trùng `identifier` trong `tauri.conf.json` (chữ ký `configure_chrome` không có
/// `AppHandle` để hỏi đường dẫn).
const APP_IDENTIFIER: &str = "com.vnsearch.browser";

/// Vỏ giao diện: được dùng micro (trợ lý giọng nói), không gì khác.
pub fn configure_chrome(builder: WebviewBuilder<Wry>, _incognito: bool) -> WebviewBuilder<Wry> {
    let builder = builder
        .general_autofill_enabled(false)
        .on_permission_request(|_, kind| chrome_permission(kind));
    match chrome_profile_dir() {
        Some(dir) => builder.data_directory(dir),
        None => builder,
    }
}

/// `%LOCALAPPDATA%\<identifier>\chrome-profile`; `None` ngoài Windows.
fn chrome_profile_dir() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(base.join(APP_IDENTIFIER).join("chrome-profile"))
}

/// Thẻ web: không micro/camera/vị trí…; thẻ ẩn danh không ghi gì xuống đĩa.
pub fn configure_tab(
    builder: WebviewBuilder<Wry>,
    app: &AppHandle,
    incognito: bool,
) -> WebviewBuilder<Wry> {
    register_hardening(app);
    builder
        .incognito(incognito)
        // Electron không tự điền biểu mẫu, nên tắt cho cả thẻ thường.
        .general_autofill_enabled(false)
        .on_permission_request(|_, _| PermissionResponse::Deny)
}

fn chrome_permission(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone => PermissionResponse::Allow,
        _ => PermissionResponse::Deny,
    }
}

/// Hai thứ `WebviewBuilder` không làm được: chặn `getDisplayMedia` (WebView2 không
/// đưa nó qua `PermissionRequested`) và tắt lưu mật khẩu. Cần webview đã tồn tại,
/// nên đăng ký một plugin để được gọi cho mỗi webview tạo ra SAU đó. Gọi nhiều
/// lần được; `configure_tab` tự gọi.
pub fn register_hardening(app: &AppHandle) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Err(error) = app.plugin(hardening_plugin()) {
            eprintln!("[session] không đăng ký được plugin: {error}");
        }
    });
}

fn hardening_plugin() -> TauriPlugin<Wry> {
    PluginBuilder::new("vnsearch-session")
        .on_webview_ready(|webview| harden(&webview))
        .build()
}

#[cfg(windows)]
fn harden(webview: &Webview) {
    let label = webview.label().to_string();
    let result = webview.with_webview(move |platform| {
        if let Err(error) = harden_webview2(&platform.controller()) {
            eprintln!("[session] {label}: {error}");
        }
    });
    if let Err(error) = result {
        eprintln!("[session] with_webview: {error}");
    }
}

#[cfg(not(windows))]
fn harden(_webview: &Webview) {}

#[cfg(windows)]
fn harden_webview2(
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_27, ICoreWebView2Settings4};
    use webview2_com::ScreenCaptureStartingEventHandler;
    use windows_core::Interface;

    // SAFETY: gọi COM trên luồng chính (`with_webview`), đối tượng không rời luồng.
    unsafe {
        let core = controller.CoreWebView2()?;
        core.Settings()?
            .cast::<ICoreWebView2Settings4>()?
            .SetIsPasswordAutosaveEnabled(false)?;

        // Runtime quá cũ thiếu `_27`: trả lỗi; người dùng vẫn phải tự chọn màn
        // hình trong hộp thoại của WebView2 thì trang mới thấy được.
        let mut token = 0;
        core.cast::<ICoreWebView2_27>()?.add_ScreenCaptureStarting(
            &ScreenCaptureStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_tauri_config() {
        let config = include_str!("../tauri.conf.json");
        assert!(config.contains(&format!("\"identifier\": \"{APP_IDENTIFIER}\"")));
    }

    #[test]
    fn chrome_gets_only_the_microphone() {
        assert_eq!(
            chrome_permission(PermissionKind::Microphone),
            PermissionResponse::Allow
        );
        for kind in [
            PermissionKind::Camera,
            PermissionKind::Geolocation,
            PermissionKind::Notifications,
            PermissionKind::ClipboardRead,
            PermissionKind::DisplayCapture,
            PermissionKind::Other,
        ] {
            assert_eq!(chrome_permission(kind), PermissionResponse::Deny, "{kind}");
        }
    }
}
