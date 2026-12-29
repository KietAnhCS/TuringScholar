//! Phím tắt khi tiêu điểm ở nội dung web (`AcceleratorKeyPressed`). Chủ: F8.
//!
//! Chỉ gắn vào webview THẺ; khi tiêu điểm ở vỏ giao diện thì
//! `useBrowserShortcuts.ts` tự bắt `keydown`. Không đăng ký phím toàn hệ thống.
use tauri::{AppHandle, Webview};

// Mã phím ảo Windows (chữ cái = mã ASCII viết hoa, theo bố cục bàn phím).
const VK_ESCAPE: u32 = 0x1B;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_DELETE: u32 = 0x2E;
const VK_F5: u32 = 0x74;

/// Cùng bảng phím với `tabManager.shortcutName` (bản Electron) và
/// `shortcutFromEvent` (vỏ giao diện). Lệch nhau thì một phím tắt chỉ chạy ở
/// nửa số trường hợp.
fn shortcut_name(vk: u32, ctrl: bool, alt: bool, shift: bool) -> Option<&'static str> {
    let letter = u8::try_from(vk).map(char::from).unwrap_or('\0');

    if ctrl && !alt && !shift {
        match letter {
            'T' => return Some("newTab"),
            'W' => return Some("closeTab"),
            'L' => return Some("focusOmnibox"),
            'D' => return Some("bookmark"),
            'R' => return Some("reload"),
            'F' => return Some("findInPage"),
            'J' => return Some("downloads"),
            'H' => return Some("history"),
            'N' => return Some("newWindow"),
            _ => {}
        }
    }
    if ctrl && shift && !alt {
        if letter == 'N' {
            return Some("newIncognitoTab");
        }
        if vk == VK_DELETE {
            return Some("clearBrowsingData");
        }
    }
    if vk == VK_ESCAPE && !ctrl && !alt {
        return Some("escape");
    }
    if alt && !ctrl {
        if letter == 'D' {
            return Some("focusOmnibox");
        }
        match vk {
            VK_LEFT => return Some("back"),
            VK_RIGHT => return Some("forward"),
            VK_HOME => return Some("home"),
            _ => {}
        }
    }
    if vk == VK_F5 && !ctrl && !alt {
        return Some("reload");
    }
    None
}

/// Phím tắt làm trang đang giữ tiêu điểm bị đóng/ẩn, hoặc cần gõ vào vỏ giao
/// diện: phải chuyển tiêu điểm sang vỏ, nếu không phím gõ tiếp theo rơi vào
/// webview đã ẩn/đã huỷ (`element.focus()` trong vỏ không kéo được tiêu điểm
/// từ webview khác sang).
fn needs_chrome_focus(name: &str) -> bool {
    matches!(
        name,
        "newTab"
            | "newIncognitoTab"
            | "closeTab"
            | "focusOmnibox"
            | "findInPage"
            | "home"
            | "history"
            | "clearBrowsingData"
    )
}

/// Bắt phím trong thẻ rồi phát `browser:shortcut` tới vỏ giao diện cùng cửa sổ.
#[cfg(windows)]
pub fn attach(app: &AppHandle, webview: &Webview) {
    let app = app.clone();
    let chrome = crate::windows::chrome_label(webview.window().label());
    let id = webview.label().to_owned();

    let result = webview.with_webview(move |platform| {
        if let Err(error) = win::listen(&platform.controller(), app, chrome) {
            eprintln!("[shortcuts] {id}: {error}");
        }
    });
    if let Err(error) = result {
        eprintln!("[shortcuts] {}: {error}", webview.label());
    }
}

/// Ngoài Windows chưa hỗ trợ (xem docs/TuringScholar.pdf).
#[cfg(not(windows))]
pub fn attach(_app: &AppHandle, _webview: &Webview) {}

#[cfg(windows)]
mod win {
    use tauri::{AppHandle, Emitter, EventTarget, Manager};
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, ICoreWebView2AcceleratorKeyPressedEventArgs,
        ICoreWebView2Controller,
    };

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyState(virtual_key: i32) -> i16;
    }

    fn is_down(virtual_key: i32) -> bool {
        // SAFETY: hàm chỉ đọc trạng thái bàn phím; bit cao = đang giữ.
        unsafe { GetKeyState(virtual_key) < 0 }
    }

    /// Phải gọi trên luồng chính (trong `with_webview`). Handler sống cùng
    /// controller nên không cần gỡ khi thẻ đóng.
    pub fn listen(
        controller: &ICoreWebView2Controller,
        app: AppHandle,
        chrome: String,
    ) -> windows_core::Result<()> {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                handle(&args, &app, &chrome)?;
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: đối tượng COM còn sống và ta đang ở luồng đã tạo nó.
        unsafe { controller.add_AcceleratorKeyPressed(&handler, &mut token) }
    }

    fn handle(
        args: &ICoreWebView2AcceleratorKeyPressedEventArgs,
        app: &AppHandle,
        chrome: &str,
    ) -> windows_core::Result<()> {
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut vk = 0;
        // SAFETY: `args` hợp lệ trong suốt lời gọi handler.
        unsafe {
            args.KeyEventKind(&mut kind)?;
            args.VirtualKey(&mut vk)?;
        }
        // Tổ hợp có Alt đến dưới dạng SYSTEM_KEY_DOWN.
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        {
            return Ok(());
        }
        // VK_CONTROL, VK_MENU (Alt), VK_SHIFT.
        let Some(name) = super::shortcut_name(vk, is_down(0x11), is_down(0x12), is_down(0x10))
        else {
            return Ok(());
        };
        // Chặn cả trang lẫn phím tắt mặc định của WebView2 (Ctrl+R, F5, Ctrl+F…).
        // SAFETY: như trên.
        unsafe { args.SetHandled(true)? };

        // Không gọi ngược vào WebView2 từ trong handler của nó.
        let app = app.clone();
        let chrome = chrome.to_owned();
        tauri::async_runtime::spawn(async move {
            if super::needs_chrome_focus(name)
                && let Some(webview) = app.get_webview(&chrome)
            {
                let _ = webview.set_focus();
            }
            let _ = app.emit_to(
                EventTarget::webview(chrome),
                crate::types::EVENT_SHORTCUT,
                name,
            );
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(vk: impl Into<u32>, mods: &str) -> Option<&'static str> {
        shortcut_name(
            vk.into(),
            mods.contains('c'),
            mods.contains('a'),
            mods.contains('s'),
        )
    }

    #[test]
    fn ctrl_letters() {
        for (key, expected) in [
            ('T', "newTab"),
            ('W', "closeTab"),
            ('L', "focusOmnibox"),
            ('D', "bookmark"),
            ('R', "reload"),
            ('F', "findInPage"),
            ('J', "downloads"),
            ('H', "history"),
            ('N', "newWindow"),
        ] {
            assert_eq!(name(key, "c"), Some(expected), "Ctrl+{key}");
            assert_eq!(name(key, ""), None, "{key}");
            assert_eq!(name(key, "ca"), None, "AltGr+{key}");
        }
    }

    #[test]
    fn ctrl_shift() {
        assert_eq!(name('N', "cs"), Some("newIncognitoTab"));
        assert_eq!(name(VK_DELETE, "cs"), Some("clearBrowsingData"));
        assert_eq!(name('T', "cs"), None);
        assert_eq!(name(VK_DELETE, "c"), None);
        assert_eq!(name(VK_DELETE, ""), None);
    }

    #[test]
    fn alt_escape_f5() {
        assert_eq!(name('D', "a"), Some("focusOmnibox"));
        assert_eq!(name(VK_LEFT, "a"), Some("back"));
        assert_eq!(name(VK_RIGHT, "a"), Some("forward"));
        assert_eq!(name(VK_HOME, "a"), Some("home"));
        assert_eq!(name(VK_LEFT, ""), None);
        assert_eq!(name(VK_LEFT, "ca"), None);
        for mods in ["", "s"] {
            assert_eq!(name(VK_ESCAPE, mods), Some("escape"));
            assert_eq!(name(VK_F5, mods), Some("reload"));
        }
        for mods in ["c", "a"] {
            assert_eq!(name(VK_ESCAPE, mods), None);
            assert_eq!(name(VK_F5, mods), None);
        }
    }

    #[test]
    fn codes_outside_ascii_letters_do_not_alias() {
        // 0x74 = F5 trùng mã 't' thường; 0x154 cắt còn 8 bit sẽ thành 'T'.
        assert_eq!(name(VK_F5, "c"), None);
        assert_eq!(name(0x154u32, "c"), None);
    }
}
