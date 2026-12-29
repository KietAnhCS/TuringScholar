// Khung A/F1. Chữ ký giữa các mô-đun: xem docs/TuringScholar.pdf.
// Bỏ dòng allow này khi tích hợp xong các stub.
#![allow(dead_code, unused_variables)]

mod downloads;
mod find;
mod nav;
mod navigation;
mod page;
mod session;
mod shortcuts;
mod state;
mod tabs;
mod types;
mod url_policy;
mod windows;

pub fn run() {
    tauri::Builder::default()
        .manage(state::AppState::default())
        .on_window_event(windows::on_window_event)
        .invoke_handler(tauri::generate_handler![
            tabs::browser_list_tabs,
            tabs::browser_new_tab,
            tabs::browser_close_tab,
            tabs::browser_switch_tab,
            tabs::browser_set_panel_width,
            tabs::browser_set_overlay,
            navigation::browser_navigate,
            navigation::browser_reload,
            navigation::browser_print,
            navigation::browser_set_zoom,
            find::browser_find_in_page,
            find::browser_stop_find_in_page,
            page::browser_read_page,
            page::browser_page_action,
            downloads::downloads_list,
            downloads::downloads_pause,
            downloads::downloads_resume,
            downloads::downloads_cancel,
            downloads::downloads_open,
            downloads::downloads_show_in_folder,
            downloads::downloads_remove,
            downloads::downloads_clear_finished,
            downloads::downloads_default_directory,
            windows::win_minimize,
            windows::win_close,
            windows::win_toggle_full_screen,
            windows::win_drag_start,
            windows::win_drag_end,
            windows::win_new_window,
            windows::win_is_maximized,
            windows::win_toggle_maximize,
        ])
        .setup(|app| {
            // Phải đăng ký trước cửa sổ đầu tiên để UI của nó cũng bị chặn quay màn hình.
            session::register_hardening(app.handle());
            windows::create_window(app.handle(), false)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("không khởi động được TuringScholar");
}
