//! Tìm trong trang (WebView2 `ICoreWebView2_28::Find`). Chủ: F6.
//!
//! Từ khoá đi thẳng vào API COM dưới dạng chuỗi, không tiêm script vào trang.
use tauri::{Manager, Webview};

/// Webview thẻ `id` của đúng cửa sổ đang gọi. `None`: thẻ chưa có webview
/// (trang chủ), đã đóng, hoặc thuộc cửa sổ khác.
pub fn tab_of(chrome: &Webview, id: &str) -> Option<Webview> {
    if !id.starts_with("tab-") {
        return None;
    }
    chrome
        .app_handle()
        .get_webview(id)
        .filter(|tab| tab.window().label() == chrome.window().label())
}

#[tauri::command]
pub async fn browser_find_in_page(
    webview: Webview,
    id: String,
    text: String,
    forward: bool,
    find_next: bool,
) -> Result<(), String> {
    let Some(tab) = tab_of(&webview, &id) else {
        return Ok(());
    };
    #[cfg(windows)]
    {
        if text.is_empty() {
            win::stop(&tab)
        } else {
            win::find(&webview, &tab, text, forward, find_next)
        }
    }
    #[cfg(not(windows))]
    {
        Err("tìm trong trang chỉ hỗ trợ Windows".into())
    }
}

#[tauri::command]
pub async fn browser_stop_find_in_page(webview: Webview, id: String) -> Result<(), String> {
    let Some(tab) = tab_of(&webview, &id) else {
        return Ok(());
    };
    #[cfg(windows)]
    {
        win::stop(&tab)
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(windows)]
mod win {
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;
    use std::sync::mpsc;

    use tauri::webview::PlatformWebview;
    use tauri::{AppHandle, Emitter, EventTarget, Manager, Webview};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_28, ICoreWebView2Environment15, ICoreWebView2Find,
    };
    use webview2_com::{
        FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
        FindStartCompletedHandler,
    };
    use windows_core::{HSTRING, Interface};

    use crate::types::{EVENT_FOUND_IN_PAGE, FindResult};

    /// Một phiên tìm của một thẻ.
    struct Session {
        find: ICoreWebView2Find,
        text: String,
        /// `false` khi phiên đã bị thay: callback đến trễ không được phát nữa.
        alive: Rc<Cell<bool>>,
        /// `Start` đã hoàn tất.
        started: Rc<Cell<bool>>,
        count_token: i64,
        index_token: i64,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            self.alive.set(false);
            // Gỡ handler TRƯỚC `Stop` để giao diện không nhận 0/0 giữa hai phiên.
            // Lỗi ở đây chỉ xảy ra khi webview đã đóng, không có gì để dọn.
            unsafe {
                let _ = self.find.remove_MatchCountChanged(self.count_token);
                let _ = self.find.remove_ActiveMatchIndexChanged(self.index_token);
                let _ = self.find.Stop();
            }
        }
    }

    thread_local! {
        /// Đối tượng COM chỉ sống trên luồng chính (nơi `with_webview` chạy).
        static SESSIONS: RefCell<HashMap<String, Session>> = RefCell::default();
    }

    /// Nơi nhận `browser:foundInPage`.
    #[derive(Clone)]
    struct Reporter {
        app: AppHandle,
        chrome: String,
        tab_id: String,
        alive: Rc<Cell<bool>>,
    }

    impl Reporter {
        fn report(&self, find: &ICoreWebView2Find) {
            if !self.alive.get() {
                return;
            }
            let (mut index, mut matches) = (-1, 0);
            if unsafe {
                find.ActiveMatchIndex(&mut index)
                    .and_then(|()| find.MatchCount(&mut matches))
            }
            .is_err()
            {
                return;
            }
            let _ = self.app.emit_to(
                EventTarget::webview(&self.chrome),
                EVENT_FOUND_IN_PAGE,
                result(self.tab_id.clone(), index, matches),
            );
        }
    }

    /// WebView2 đánh số từ 1 và trả `-1` khi chưa chọn; giao diện dùng `0`.
    fn result(tab_id: String, index: i32, matches: i32) -> FindResult {
        let matches = matches.max(0);
        FindResult {
            tab_id,
            active_match_ordinal: index.clamp(0, matches),
            matches,
        }
    }

    /// Chạy `job` trên luồng chính với webview của thẻ và đợi kết quả.
    fn on_webview(
        tab: &Webview,
        job: impl FnOnce(PlatformWebview) -> windows_core::Result<()> + Send + 'static,
    ) -> Result<(), String> {
        let (send, receive) = mpsc::channel();
        tab.with_webview(move |platform| {
            let _ = send.send(job(platform));
        })
        .map_err(|e| e.to_string())?;
        receive
            .recv()
            .map_err(|_| "thẻ đã đóng".to_string())?
            .map_err(|e| format!("không tìm được trong trang: {e}"))
    }

    pub fn find(
        chrome: &Webview,
        tab: &Webview,
        text: String,
        forward: bool,
        find_next: bool,
    ) -> Result<(), String> {
        let app = chrome.app_handle().clone();
        let chrome = chrome.label().to_string();
        let tab_id = tab.label().to_string();
        // Lấy ngoài luồng chính: dùng để bỏ phiên của những thẻ đã đóng.
        let live: HashSet<String> = app.webviews().into_keys().collect();

        on_webview(tab, move |platform| unsafe {
            // Runtime cũ thiếu `_28`/`Environment15`: `cast` trả lỗi, không panic.
            let find = platform
                .controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_28>()?
                .Find()?;

            SESSIONS.with_borrow_mut(|sessions| {
                sessions.retain(|id, _| live.contains(id));

                if find_next
                    && let Some(session) = sessions.get(&tab_id)
                    && session.text == text
                    && session.find == find
                {
                    if !session.started.get() {
                        return Ok(());
                    }
                    let mut matches = 0;
                    session.find.MatchCount(&mut matches)?;
                    // Không còn kết quả (vd. đã sang trang khác): tìm lại từ đầu.
                    if matches > 0 {
                        return if forward {
                            session.find.FindNext()
                        } else {
                            session.find.FindPrevious()
                        };
                    }
                }

                // `Start` lại cùng tuỳ chọn mà chưa `Stop` sẽ đi tiếp chứ không
                // về kết quả đầu, nên luôn bỏ phiên cũ trước.
                sessions.remove(&tab_id);
                find.Stop()?;

                let options = platform
                    .environment()
                    .cast::<ICoreWebView2Environment15>()?
                    .CreateFindOptions()?;
                options.SetFindTerm(&HSTRING::from(text.as_str()))?;
                options.SetIsCaseSensitive(false)?;
                options.SetShouldMatchWord(false)?;
                options.SetShouldHighlightAllMatches(true)?;
                options.SetSuppressDefaultFindDialog(true)?;

                let reporter = Reporter {
                    app,
                    chrome,
                    tab_id: tab_id.clone(),
                    alive: Rc::new(Cell::new(true)),
                };
                let mut session = Session {
                    find: find.clone(),
                    text,
                    alive: reporter.alive.clone(),
                    started: Rc::new(Cell::new(false)),
                    count_token: 0,
                    index_token: 0,
                };

                // Handler giữ bản sao của `find`; `Drop` gỡ handler nên không rò.
                let (on_count, source) = (reporter.clone(), find.clone());
                find.add_MatchCountChanged(
                    &FindMatchCountChangedEventHandler::create(Box::new(move |_, _| {
                        on_count.report(&source);
                        Ok(())
                    })),
                    &mut session.count_token,
                )?;
                let (on_index, source) = (reporter.clone(), find.clone());
                find.add_ActiveMatchIndexChanged(
                    &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |_, _| {
                        on_index.report(&source);
                        Ok(())
                    })),
                    &mut session.index_token,
                )?;

                let (started, source) = (session.started.clone(), find.clone());
                find.Start(
                    &options,
                    &FindStartCompletedHandler::create(Box::new(move |status| {
                        if status.is_err() || !reporter.alive.get() {
                            return Ok(());
                        }
                        started.set(true);
                        let (mut index, mut matches) = (-1, 0);
                        source.ActiveMatchIndex(&mut index)?;
                        source.MatchCount(&mut matches)?;
                        // Electron chọn sẵn kết quả đầu; làm giống nếu WebView2 chưa chọn.
                        if matches > 0 && index < 1 {
                            source.FindNext()?;
                        }
                        // Phát cả khi 0 kết quả: lúc đó có thể không có sự kiện nào.
                        reporter.report(&source);
                        Ok(())
                    })),
                )?;
                sessions.insert(tab_id, session);
                Ok(())
            })
        })
    }

    /// Dừng tìm và bỏ đánh dấu. Không có phiên nào thì không làm gì.
    pub fn stop(tab: &Webview) -> Result<(), String> {
        let tab_id = tab.label().to_string();
        on_webview(tab, move |_| {
            SESSIONS.with_borrow_mut(|sessions| sessions.remove(&tab_id));
            Ok(())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::result;

        #[test]
        fn ordinal_is_one_based_and_never_negative() {
            let r = result("tab-1-1".into(), -1, 0);
            assert_eq!((r.active_match_ordinal, r.matches), (0, 0));
            let r = result("tab-1-1".into(), 2, 5);
            assert_eq!((r.active_match_ordinal, r.matches), (2, 5));
            let r = result("tab-1-1".into(), -1, 5);
            assert_eq!((r.active_match_ordinal, r.matches), (0, 5));
        }
    }
}
