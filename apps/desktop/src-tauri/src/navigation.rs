//! Điều hướng, sự kiện trang, zoom, in. Chủ: F3.
use std::sync::{Arc, OnceLock};

use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Manager, Url, Webview, Wry};

use crate::url_policy::{HOME_URL, clamp_zoom_factor, resolve_navigable};

const HOME_TITLE: &str = "Tab mới";
const BLOCKED_TITLE: &str = "Địa chỉ không được phép mở";
const FAILED_TITLE: &str = "Không mở được trang";

/// Vỏ giao diện không được rời khỏi trang của chính nó; liên kết ngoài và
/// `target="_blank"` mở thành thẻ mới.
pub fn configure_chrome(builder: WebviewBuilder<Wry>, app: &AppHandle) -> WebviewBuilder<Wry> {
    let dev_url = app.config().build.dev_url.clone();
    // Builder không cho biết label cửa sổ; lấy từ webview ở sự kiện đầu tiên.
    let window = Arc::new(OnceLock::<String>::new());
    let seen = window.clone();
    let (navigation_app, navigation_window) = (app.clone(), window.clone());
    let popup_app = app.clone();
    builder
        .on_document_title_changed(move |webview, _| {
            let _ = seen.set(webview.window().label().to_string());
        })
        .on_navigation(move |url| {
            let allowed = is_app_url(url, dev_url.as_ref());
            if !allowed {
                open_from(&navigation_app, navigation_window.get(), url);
            }
            allowed
        })
        .on_new_window(move |url, _| {
            open_from(&popup_app, window.get(), &url);
            NewWindowResponse::Deny
        })
}

/// Liên kết bị chặn ở vỏ -> thẻ thường mới, như `will-navigate` của Electron.
fn open_from(app: &AppHandle, window: Option<&String>, url: &Url) {
    let Some(window) = window.cloned() else {
        return;
    };
    let (app, url) = (app.clone(), url.to_string());
    // Không tạo webview ngay trong event handler (deadlock trên Windows).
    tauri::async_runtime::spawn(async move {
        if let Err(error) = crate::tabs::open_tab(&app, &window, Some(&url), false) {
            eprintln!("[navigation] không mở được thẻ: {error}");
        }
    });
}

fn is_app_url(url: &Url, dev_url: Option<&Url>) -> bool {
    url.host_str() == Some("tauri.localhost")
        || url.scheme() == "tauri"
        || (tauri::is_dev() && dev_url.is_some_and(|dev| dev.origin() == url.origin()))
}

/// URL một trang web được phép tự đi tới. [`HOME_URL`] chỉ dành cho vỏ.
fn web_url(input: &str) -> Option<String> {
    resolve_navigable(input).filter(|url| url != HOME_URL)
}

/// `on_navigation` (kể cả chuyển hướng), `on_new_window`, tiêu đề, trạng thái tải.
pub fn configure_tab(
    builder: WebviewBuilder<Wry>,
    app: &AppHandle,
    id: &str,
) -> WebviewBuilder<Wry> {
    let (navigation_app, navigation_id) = (app.clone(), id.to_string());
    let (popup_app, popup_id) = (app.clone(), id.to_string());
    let (title_app, title_id) = (app.clone(), id.to_string());
    let (load_app, load_id) = (app.clone(), id.to_string());
    builder
        .on_navigation(move |url| {
            let allowed = web_url(url.as_str()).is_some();
            if allowed {
                crate::tabs::update_tab(&navigation_app, &navigation_id, |tab| tab.loading = true);
            }
            allowed
        })
        .on_new_window(move |url, _| {
            let (app, id) = (popup_app.clone(), popup_id.clone());
            tauri::async_runtime::spawn(async move { open_popup(&app, &id, url.as_str()) });
            NewWindowResponse::Deny
        })
        .on_document_title_changed(move |_, title| {
            update_live(&title_app, &title_id, |tab| tab.title = title);
        })
        .on_page_load(move |_, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            update_live(&load_app, &load_id, |tab| tab.loading = loading);
        })
}

/// Sự kiện đến muộn từ webview đã huỷ (thẻ về trang chủ) bị bỏ qua.
fn update_live(app: &AppHandle, id: &str, change: impl FnOnce(&mut crate::types::TabState)) {
    if app.get_webview(id).is_some() {
        crate::tabs::update_tab(app, id, change);
    }
}

/// `window.open` -> thẻ mới cùng chế độ ẩn danh với thẻ mở nó.
fn open_popup(app: &AppHandle, opener: &str, url: &str) {
    let Some(window) = crate::tabs::window_of(app, opener) else {
        return;
    };
    let mut incognito = None;
    crate::tabs::update_tab(app, opener, |tab| incognito = Some(tab.incognito));
    // Thẻ mở đã đóng: không đoán chế độ, tránh đưa trang ẩn danh ra thẻ thường.
    let Some(incognito) = incognito else {
        return;
    };
    if let Err(error) = crate::tabs::open_tab(app, &window, Some(url), incognito) {
        eprintln!("[navigation] không mở được thẻ: {error}");
    }
}

/// Phần phải gắn qua WebView2 sau khi webview đã tồn tại: đổi URL (kể cả trong
/// trang) và lỗi tải trang.
pub fn attach(app: &AppHandle, webview: &Webview) {
    #[cfg(windows)]
    {
        let (app, id) = (app.clone(), webview.label().to_string());
        let result = webview.with_webview(move |platform| {
            if let Err(error) = webview2::watch(&platform, app, id) {
                eprintln!("[navigation] không gắn được sự kiện WebView2: {error}");
            }
        });
        if let Err(error) = result {
            eprintln!("[navigation] with_webview: {error}");
        }
    }
}

#[cfg(windows)]
mod webview2 {
    use tauri::AppHandle;
    use tauri::webview::PlatformWebview;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        ContentLoadingEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
        SourceChangedEventHandler, take_pwstr,
    };
    use windows_core::{BOOL, Interface, PWSTR};

    pub fn watch(
        platform: &PlatformWebview,
        app: AppHandle,
        id: String,
    ) -> windows_core::Result<()> {
        // SAFETY: gọi trên luồng chính (trong `with_webview`), đối tượng COM
        // không rời luồng này.
        unsafe {
            let core = platform.controller().CoreWebView2()?;
            let mut token = 0;

            let (source_app, source_id) = (app.clone(), id.clone());
            core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |webview, args| {
                    let Some(webview) = webview else {
                        return Ok(());
                    };
                    let mut source = PWSTR::null();
                    webview.Source(&mut source)?;
                    let mut new_document = BOOL::from(true);
                    if let Some(args) = args {
                        args.IsNewDocument(&mut new_document)?;
                    }
                    if let Some(url) = super::web_url(&take_pwstr(source)) {
                        super::update_live(&source_app, &source_id, |tab| {
                            tab.url = url;
                            if !new_document.as_bool() {
                                tab.nav.same_document();
                            }
                        });
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let (start_app, start_id) = (app.clone(), id.clone());
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut number = 0;
                        args.NavigationId(&mut number)?;
                        super::update_live(&start_app, &start_id, |tab| tab.nav.starting(number));
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let (shown_app, shown_id) = (app.clone(), id.clone());
            core.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let (mut number, mut error_page) = (0, BOOL::default());
                        args.NavigationId(&mut number)?;
                        args.IsErrorPage(&mut error_page)?;
                        if !error_page.as_bool() {
                            super::update_live(&shown_app, &shown_id, |tab| tab.nav.shown(number));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    let mut success = BOOL::default();
                    args.IsSuccess(&mut success)?;
                    let mut error = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    args.WebErrorStatus(&mut error)?;
                    let mut number = 0;
                    args.NavigationId(&mut number)?;
                    let mut http_status = 0;
                    if let Ok(args) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                        args.HttpStatusCode(&mut http_status)?;
                    }
                    let aborted = error == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                        || error == COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED;
                    let failed = super::is_load_failure(success.as_bool(), aborted, http_status);
                    super::update_live(&app, &id, |tab| {
                        tab.nav
                            .completed(number, success.as_bool(), aborted, http_status);
                        if failed {
                            tab.loading = false;
                            tab.title = super::FAILED_TITLE.into();
                        }
                    });
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
}

/// Lỗi mạng thật. Bỏ qua lượt bị huỷ (lượt mới thay thế, tải tệp, bị chính sách
/// chặn) và trang lỗi do chính máy chủ trả về (404…).
fn is_load_failure(success: bool, aborted: bool, http_status: i32) -> bool {
    !success && !aborted && http_status == 0
}

/// Thẻ `id` có thuộc cửa sổ của webview gọi lệnh không.
fn owns(webview: &Webview, id: &str) -> bool {
    crate::tabs::window_of(webview.app_handle(), id).as_deref() == Some(webview.window().label())
}

/// Webview của thẻ `id`, chỉ khi thẻ thuộc cửa sổ gọi lệnh.
fn view_of(webview: &Webview, id: &str) -> Option<Webview> {
    if !owns(webview, id) {
        return None;
    }
    webview.app_handle().get_webview(id)
}

/// Cổng của `TabManager.navigate`. Không được gọi từ lệnh đồng bộ/event handler.
fn navigate(app: &AppHandle, window_label: &str, id: &str, input: &str) -> tauri::Result<()> {
    let target = resolve_navigable(input);
    let Some(target) = target else {
        crate::tabs::update_tab(app, id, |tab| {
            tab.loading = false;
            tab.nav.request();
            tab.nav.fail("blocked_url");
            tab.title = BLOCKED_TITLE.into();
        });
        return Ok(());
    };

    if target == HOME_URL {
        if let Some(view) = app.get_webview(id) {
            view.close()?;
        }
        crate::tabs::update_tab(app, id, |tab| {
            tab.url = HOME_URL.into();
            tab.title = HOME_TITLE.into();
            tab.loading = false;
            tab.nav.finish();
        });
        crate::tabs::relayout(app, window_label);
        return Ok(());
    }

    let url = Url::parse(&target).map_err(tauri::Error::InvalidUrl)?;
    let mut incognito = None;
    crate::tabs::update_tab(app, id, |tab| {
        tab.url = target;
        tab.loading = true;
        tab.nav.request();
        incognito = Some(tab.incognito);
    });
    let Some(incognito) = incognito else {
        return Ok(());
    };
    match app.get_webview(id) {
        Some(view) => view.navigate(url)?,
        None => {
            // `create_view` tự đóng webview nếu thẻ bị đóng trong lúc tạo.
            crate::tabs::create_view(app, window_label, id, url, incognito)?;
        }
    }
    crate::tabs::relayout(app, window_label);
    Ok(())
}

#[tauri::command]
pub async fn browser_navigate(webview: Webview, id: String, url: String) -> Result<(), String> {
    if !owns(&webview, &id) {
        return Ok(());
    }
    let app = webview.app_handle();
    if let Err(error) = navigate(app, webview.window().label(), &id, &url) {
        eprintln!("[navigation] {error}");
        crate::tabs::update_tab(app, &id, |tab| {
            tab.loading = false;
            tab.nav.fail("load_failed");
            tab.title = FAILED_TITLE.into();
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn browser_reload(webview: Webview, id: String) -> Result<(), String> {
    match view_of(&webview, &id) {
        Some(view) => {
            crate::tabs::update_tab(webview.app_handle(), &id, |tab| tab.nav.request());
            view.reload().map_err(|e| e.to_string())
        }
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn browser_print(webview: Webview, id: String) -> Result<(), String> {
    match view_of(&webview, &id) {
        Some(view) => view.print().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn browser_set_zoom(webview: Webview, id: String, factor: f64) -> Result<(), String> {
    match view_of(&webview, &id) {
        Some(view) => view
            .set_zoom(clamp_zoom_factor(factor))
            .map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(input: &str) -> Url {
        Url::parse(input).unwrap()
    }

    #[test]
    fn chrome_stays_on_app_pages() {
        let dev = url("http://localhost:5173");
        assert!(is_app_url(&url("http://tauri.localhost/index.html"), None));
        assert!(is_app_url(&url("tauri://localhost/index.html"), None));
        assert!(!is_app_url(&url("https://vnexpress.net/"), Some(&dev)));
        assert!(!is_app_url(&url("file:///C:/Windows/win.ini"), Some(&dev)));
        assert!(!is_app_url(&url("http://localhost:8080/"), Some(&dev)));
        assert_eq!(is_app_url(&dev, Some(&dev)), tauri::is_dev());
    }

    #[test]
    fn web_pages_only_reach_http() {
        assert!(web_url("https://vnexpress.net/").is_some());
        assert_eq!(web_url(HOME_URL), None);
        assert_eq!(web_url("about:blank"), None);
        assert_eq!(web_url("data:text/html,x"), None);
        assert_eq!(web_url("http://ipc.localhost/x"), None);
    }

    #[test]
    fn only_network_errors_count_as_failure() {
        assert!(is_load_failure(false, false, 0));
        assert!(!is_load_failure(true, false, 200));
        assert!(!is_load_failure(false, false, 404));
        assert!(!is_load_failure(false, true, 0));
    }
}
