/// Mọi lệnh phải có tên ở đây: nhờ vậy Tauri sinh quyền `allow-<lệnh>` và TỪ CHỐI
/// mọi webview không được capability cấp quyền (tức là mọi thẻ web).
const COMMANDS: &[&str] = &[
    "browser_list_tabs",
    "browser_new_tab",
    "browser_close_tab",
    "browser_switch_tab",
    "browser_navigate",
    "browser_reload",
    "browser_print",
    "browser_set_zoom",
    "browser_find_in_page",
    "browser_stop_find_in_page",
    "browser_read_page",
    "browser_page_action",
    "browser_set_panel_width",
    "browser_set_overlay",
    "downloads_list",
    "downloads_pause",
    "downloads_resume",
    "downloads_cancel",
    "downloads_open",
    "downloads_show_in_folder",
    "downloads_remove",
    "downloads_clear_finished",
    "downloads_default_directory",
    "win_minimize",
    "win_close",
    "win_toggle_full_screen",
    "win_drag_start",
    "win_drag_end",
    "win_new_window",
    "win_is_maximized",
    "win_toggle_maximize",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("tauri-build");
}
