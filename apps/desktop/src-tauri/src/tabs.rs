//! Mô hình thẻ, webview con và bố cục. Chủ: F2.
use std::collections::HashMap;
use std::sync::MutexGuard;

use tauri::webview::WebviewBuilder;
use tauri::{
    AppHandle, Emitter, EventTarget, LogicalPosition, LogicalSize, Manager, Rect, Webview,
    WebviewUrl,
};

use crate::state::AppState;
use crate::types::{EVENT_TABS, TabState, TabsSnapshot};
use crate::url_policy::{HOME_URL, resolve_navigable};

pub const CHROME_HEIGHT: f64 = 122.0;

const NEW_TAB_TITLE: &str = "Tab mới";
const BLOCKED_TITLE: &str = "Địa chỉ không được phép mở";
const FAILED_TITLE: &str = "Không mở được trang";

/// Trạng thái thẻ của một cửa sổ. F2 được đổi các trường.
#[derive(Default)]
pub struct WindowTabs {
    pub tabs: Vec<TabState>,
    pub active_tab_id: Option<String>,
    pub panel_width: f64,
    pub overlay: bool,
    pub next_tab: u32,
}

/// Phần mô hình thuần (không chạm webview) để kiểm thử được.
impl WindowTabs {
    /// Thêm một thẻ trang chủ, đặt làm thẻ active, trả về id.
    fn add(&mut self, window_label: &str, incognito: bool) -> String {
        let window = window_label.strip_prefix("win-").unwrap_or(window_label);
        self.next_tab += 1;
        let id = format!("tab-{window}-{}", self.next_tab);
        self.tabs.push(TabState {
            id: id.clone(),
            url: HOME_URL.into(),
            title: NEW_TAB_TITLE.into(),
            loading: false,
            nav: Default::default(),
            incognito,
        });
        self.active_tab_id = Some(id.clone());
        id
    }

    /// `false` nếu không có thẻ. Đóng thẻ cuối sẽ tạo thẻ mới cùng chế độ ẩn danh.
    fn close(&mut self, window_label: &str, id: &str) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        let closed = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.add(window_label, closed.incognito);
        } else if self.active_tab_id.as_deref() == Some(id) {
            let next = index.min(self.tabs.len() - 1);
            self.active_tab_id = Some(self.tabs[next].id.clone());
        }
        true
    }

    fn switch(&mut self, id: &str) -> bool {
        let found = self.contains(id);
        if found {
            self.active_tab_id = Some(id.into());
        }
        found
    }

    fn contains(&self, id: &str) -> bool {
        self.tabs.iter().any(|tab| tab.id == id)
    }

    fn set_panel_width(&mut self, px: f64) {
        // `max` đưa cả NaN về 0.
        self.panel_width = px.round().max(0.0);
    }

    fn snapshot(&self) -> TabsSnapshot {
        TabsSnapshot {
            tabs: self.tabs.clone(),
            active_tab_id: self.active_tab_id.clone(),
        }
    }

    fn is_visible(&self, id: &str) -> bool {
        !self.overlay && self.active_tab_id.as_deref() == Some(id)
    }
}

/// Kích thước logical của vùng thẻ trong cửa sổ `width` x `height`.
fn tab_area(width: f64, height: f64, panel_width: f64) -> (f64, f64) {
    (
        (width - panel_width).max(0.0),
        (height - CHROME_HEIGHT).max(0.0),
    )
}

/// KHÔNG gọi API webview/cửa sổ khi đang giữ kết quả của hàm này.
fn lock_windows(state: &AppState) -> MutexGuard<'_, HashMap<String, WindowTabs>> {
    state.windows.lock().unwrap_or_else(|e| e.into_inner())
}

/// Phát `browser:tabs`. Đọc trạng thái trên luồng chính nên các bản phát không
/// thể đến sai thứ tự (bản cũ đè bản mới).
fn emit_tabs(app: &AppHandle, window_label: &str) {
    let (handle, label) = (app.clone(), window_label.to_owned());
    let _ = app.run_on_main_thread(move || {
        let snapshot = lock_windows(&handle.state::<AppState>())
            .get(&label)
            .map(WindowTabs::snapshot);
        if let Some(snapshot) = snapshot {
            let chrome = crate::windows::chrome_label(&label);
            let _ = handle.emit_to(EventTarget::webview(chrome), EVENT_TABS, snapshot);
        }
    });
}

fn block(tab: &mut TabState) {
    tab.nav.request();
    tab.nav.fail("blocked_url");
    tab.title = BLOCKED_TITLE.into();
}

fn close_view(app: &AppHandle, id: &str) {
    if let Some(webview) = app.get_webview(id) {
        let _ = webview.close();
    }
}

/// Mở một thẻ (`url = None` -> trang chủ, chưa cần webview). Trả về id thẻ.
///
/// Khi `url` là trang web, hàm tạo webview nên trên Windows KHÔNG được gọi từ
/// lệnh đồng bộ hay event handler: bọc trong `tauri::async_runtime::spawn`.
pub fn open_tab(
    app: &AppHandle,
    window_label: &str,
    url: Option<&str>,
    incognito: bool,
) -> tauri::Result<String> {
    if app.get_window(window_label).is_none() {
        return Err(tauri::Error::WindowNotFound);
    }
    let url = url.unwrap_or(HOME_URL);
    // URL đến từ renderer hoặc từ trang web: chỉ đi tiếp qua `url_policy`.
    let target = if url == HOME_URL {
        Some(HOME_URL.to_owned())
    } else {
        resolve_navigable(url)
    };
    let mut page = None;
    let id = {
        let state = app.state::<AppState>();
        let mut windows = lock_windows(&state);
        let window = windows.entry(window_label.to_owned()).or_default();
        let id = window.add(window_label, incognito);
        if let Some(tab) = window.tabs.last_mut() {
            match target {
                Some(target) if target == HOME_URL => {}
                Some(target) => match tauri::Url::parse(&target) {
                    Ok(parsed) => {
                        tab.url = target;
                        tab.loading = true;
                        tab.nav.request();
                        page = Some(parsed);
                    }
                    Err(_) => block(tab),
                },
                None => block(tab),
            }
        }
        id
    };
    relayout(app, window_label);
    emit_tabs(app, window_label);

    if let Some(page) = page
        && create_view(app, window_label, &id, page, incognito).is_err()
    {
        update_tab(app, &id, |tab| {
            tab.loading = false;
            tab.nav.fail("load_failed");
            tab.title = FAILED_TITLE.into();
        });
    }
    Ok(id)
}

/// Tạo webview con cho thẻ `id` và gắn mọi hook. `url` ĐÃ qua `url_policy`.
///
/// Thứ tự này là hợp đồng giữa các mô-đun; không gọi từ lệnh đồng bộ.
pub fn create_view(
    app: &AppHandle,
    window_label: &str,
    id: &str,
    url: tauri::Url,
    incognito: bool,
) -> tauri::Result<Webview> {
    let window = app
        .get_window(window_label)
        .ok_or(tauri::Error::WindowNotFound)?;
    let builder = WebviewBuilder::new(id, WebviewUrl::External(url)).disable_drag_drop_handler();
    let builder = crate::session::configure_tab(builder, app, incognito);
    let builder = crate::navigation::configure_tab(builder, app, id);
    let builder = crate::downloads::configure_tab(builder, app, incognito);
    let size = window
        .inner_size()?
        .to_logical::<f64>(window.scale_factor()?);
    let webview = window.add_child(
        builder,
        LogicalPosition::new(0.0, CHROME_HEIGHT),
        LogicalSize::new(
            size.width.max(0.0),
            (size.height - CHROME_HEIGHT).max(0.0),
        ),
    )?;
    crate::navigation::attach(app, &webview);
    crate::downloads::attach(app, &webview, incognito);
    crate::shortcuts::attach(app, &webview);
    // Thẻ có thể đã bị đóng trong lúc đang tạo: không để webview mồ côi.
    if window_of(app, id).is_none() {
        let _ = webview.close();
        return Err(tauri::Error::WebviewNotFound);
    }
    // Áp bề rộng bảng bên, lớp phủ, và ẩn nếu thẻ không còn active.
    relayout(app, window_label);
    Ok(webview)
}

/// Sửa trạng thái một thẻ rồi phát `browser:tabs`. Bỏ qua nếu thẻ đã đóng.
///
/// `change` chạy khi đang giữ khoá: chỉ sửa `TabState`, không gọi API nào.
pub fn update_tab(app: &AppHandle, id: &str, change: impl FnOnce(&mut TabState)) {
    let window_label = {
        let state = app.state::<AppState>();
        let mut windows = lock_windows(&state);
        windows
            .iter_mut()
            .flat_map(|(label, window)| window.tabs.iter_mut().map(move |tab| (label, tab)))
            .find(|(_, tab)| tab.id == id)
            .map(|(label, tab)| {
                change(tab);
                label.clone()
            })
    };
    if let Some(label) = window_label {
        emit_tabs(app, &label);
    }
}

/// Label cửa sổ đang chứa thẻ `id`.
pub fn window_of(app: &AppHandle, id: &str) -> Option<String> {
    lock_windows(&app.state::<AppState>())
        .iter()
        .find(|(_, window)| window.contains(id))
        .map(|(label, _)| label.clone())
}

/// Đặt lại vị trí/hiện-ẩn các webview thẻ (bảng bên, lớp phủ, đổi kích thước).
pub fn relayout(app: &AppHandle, window_label: &str) {
    let (handle, label) = (app.clone(), window_label.to_owned());
    // Mọi lần bố cục xếp hàng trên luồng chính và đọc trạng thái mới nhất, nên
    // hai lệnh song song không thể để lại hai thẻ cùng hiện.
    let _ = app.run_on_main_thread(move || apply_layout(&handle, &label));
}

fn apply_layout(app: &AppHandle, window_label: &str) {
    let Some(window) = app.get_window(window_label) else {
        return;
    };
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else {
        return;
    };
    let size = size.to_logical::<f64>(scale);
    let (tabs, panel_width) = {
        let state = app.state::<AppState>();
        let windows = lock_windows(&state);
        let Some(state) = windows.get(window_label) else {
            return;
        };
        let tabs: Vec<(String, bool)> = state
            .tabs
            .iter()
            .map(|tab| (tab.id.clone(), state.is_visible(&tab.id)))
            .collect();
        (tabs, state.panel_width)
    };
    let (width, height) = tab_area(size.width, size.height, panel_width);
    // Hiện thẻ mới trước rồi mới ẩn thẻ cũ để không nháy nền.
    for (id, _) in tabs.iter().filter(|(_, visible)| *visible) {
        if let Some(webview) = app.get_webview(id) {
            let _ = webview.set_bounds(Rect {
                position: LogicalPosition::new(0.0, CHROME_HEIGHT).into(),
                size: LogicalSize::new(width, height).into(),
            });
            let _ = webview.show();
        }
    }
    for (id, _) in tabs.iter().filter(|(_, visible)| !*visible) {
        if let Some(webview) = app.get_webview(id) {
            let _ = webview.hide();
        }
    }
}

/// Đóng mọi thẻ và bỏ trạng thái khi cửa sổ đóng. `windows.rs` gọi.
pub fn window_closed(app: &AppHandle, window_label: &str) {
    let removed = lock_windows(&app.state::<AppState>()).remove(window_label);
    for tab in removed.into_iter().flat_map(|window| window.tabs) {
        close_view(app, &tab.id);
    }
}

#[tauri::command]
pub async fn browser_list_tabs(webview: Webview) -> Result<TabsSnapshot, String> {
    let label = webview.window().label().to_owned();
    Ok(lock_windows(&webview.state::<AppState>())
        .get(&label)
        .map(WindowTabs::snapshot)
        .unwrap_or_default())
}

#[tauri::command]
pub async fn browser_new_tab(
    webview: Webview,
    url: Option<String>,
    incognito: Option<bool>,
) -> Result<String, String> {
    open_tab(
        webview.app_handle(),
        webview.window().label(),
        url.as_deref(),
        incognito.unwrap_or(false),
    )
    .map_err(|e| e.to_string())
}

/// Sửa trạng thái thẻ của ĐÚNG cửa sổ gọi lệnh; `change` trả `false` = không đổi gì.
fn change_window(webview: &Webview, change: impl FnOnce(&mut WindowTabs, &str) -> bool) -> bool {
    let label = webview.window().label().to_owned();
    let changed = lock_windows(&webview.state::<AppState>())
        .get_mut(&label)
        .is_some_and(|window| change(window, &label));
    if changed {
        relayout(webview.app_handle(), &label);
    }
    changed
}

#[tauri::command]
pub async fn browser_close_tab(webview: Webview, id: String) -> Result<(), String> {
    // `change_window` đã xếp hàng hiện thẻ kế tiếp trước khi huỷ webview cũ.
    if change_window(&webview, |window, label| window.close(label, &id)) {
        close_view(webview.app_handle(), &id);
        emit_tabs(webview.app_handle(), webview.window().label());
    }
    Ok(())
}

#[tauri::command]
pub async fn browser_switch_tab(webview: Webview, id: String) -> Result<(), String> {
    if change_window(&webview, |window, _| window.switch(&id)) {
        emit_tabs(webview.app_handle(), webview.window().label());
    }
    Ok(())
}

#[tauri::command]
pub async fn browser_set_panel_width(webview: Webview, px: f64) -> Result<(), String> {
    change_window(&webview, |window, _| {
        window.set_panel_width(px);
        true
    });
    Ok(())
}

#[tauri::command]
pub async fn browser_set_overlay(webview: Webview, active: bool) -> Result<(), String> {
    change_window(&webview, |window, _| {
        window.overlay = active;
        true
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window_with(count: usize) -> (WindowTabs, Vec<String>) {
        let mut window = WindowTabs::default();
        let ids = (0..count).map(|_| window.add("win-2", false)).collect();
        (window, ids)
    }

    fn active(window: &WindowTabs) -> Option<&str> {
        window.active_tab_id.as_deref()
    }

    #[test]
    fn add_creates_active_home_tab_with_window_scoped_id() {
        let (window, ids) = window_with(2);
        assert_eq!(ids, ["tab-2-1", "tab-2-2"]);
        assert_eq!(active(&window), Some("tab-2-2"));
        assert_eq!(window.tabs[0].url, HOME_URL);
        assert_eq!(window.tabs[0].title, NEW_TAB_TITLE);
        assert!(!window.tabs[0].loading);
    }

    #[test]
    fn closing_active_tab_selects_the_one_that_took_its_place() {
        let (mut window, ids) = window_with(3);
        assert!(window.switch(&ids[1]));
        assert!(window.close("win-2", &ids[1]));
        assert_eq!(active(&window), Some(ids[2].as_str()));
        assert!(window.close("win-2", &ids[2]));
        assert_eq!(active(&window), Some(ids[0].as_str()));
    }

    #[test]
    fn closing_background_tab_keeps_active_tab() {
        let (mut window, ids) = window_with(3);
        assert!(window.close("win-2", &ids[0]));
        assert_eq!(active(&window), Some(ids[2].as_str()));
    }

    #[test]
    fn closing_last_tab_opens_a_new_one_in_the_same_mode() {
        for incognito in [false, true] {
            let mut window = WindowTabs::default();
            let id = window.add("win-1", incognito);
            assert!(window.close("win-1", &id));
            let snapshot = window.snapshot();
            assert_eq!(snapshot.tabs.len(), 1);
            assert_eq!(snapshot.tabs[0].id, "tab-1-2");
            assert_eq!(snapshot.tabs[0].incognito, incognito);
            assert_eq!(snapshot.active_tab_id.as_deref(), Some("tab-1-2"));
        }
    }

    #[test]
    fn unknown_ids_change_nothing() {
        let (mut window, ids) = window_with(1);
        assert!(!window.switch("tab-9-9"));
        assert!(!window.close("win-2", "tab-9-9"));
        assert_eq!(active(&window), Some(ids[0].as_str()));
        assert_eq!(window.tabs.len(), 1);
    }

    #[test]
    fn only_the_active_tab_is_visible_and_overlay_hides_it() {
        let (mut window, ids) = window_with(2);
        assert!(!window.is_visible(&ids[0]));
        assert!(window.is_visible(&ids[1]));
        window.overlay = true;
        assert!(!window.is_visible(&ids[1]));
    }

    #[test]
    fn panel_width_is_rounded_and_never_negative() {
        let mut window = WindowTabs::default();
        for (input, expected) in [(360.4, 360.0), (-5.0, 0.0), (f64::NAN, 0.0)] {
            window.set_panel_width(input);
            assert_eq!(window.panel_width, expected);
        }
    }

    #[test]
    fn tab_area_leaves_room_for_chrome_and_panel() {
        assert_eq!(tab_area(1280.0, 800.0, 0.0), (1280.0, 678.0));
        assert_eq!(tab_area(1280.0, 800.0, 360.0), (920.0, 678.0));
        assert_eq!(tab_area(0.0, 0.0, 360.0), (0.0, 0.0));
    }
}
