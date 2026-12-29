//! Đọc chữ và cuộn trang cho trợ lý AI.
//!
//! Chỉ chạy các đoạn script CỐ ĐỊNH trong tệp này: chữ từ người dùng hay từ mô
//! hình không bao giờ được ghép vào script. Kết quả do trang web quyết định nên
//! coi là dữ liệu không đáng tin.
use serde::{Deserialize, Serialize};
use tauri::Webview;

use crate::find::tab_of;

#[derive(Default, Serialize, Deserialize)]
pub struct Link {
    text: String,
    url: String,
}

#[derive(Default, Serialize, Deserialize)]
pub struct PageContent {
    text: String,
    links: Vec<Link>,
}

const READ: &str = r#"(() => {
  const main = document.querySelector('article') || document.querySelector('main') || document.body;
  let text = main ? main.innerText : '';
  if (text.length < 400 && document.body) text = document.body.innerText;
  const seen = new Set(), links = [];
  for (const a of document.querySelectorAll('a[href]')) {
    const label = (a.innerText || a.title || a.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
    if (!label || !/^https?:/.test(a.href) || seen.has(a.href) || !a.getClientRects().length) continue;
    seen.add(a.href);
    links.push({ text: label.slice(0, 200), url: a.href });
    if (links.length >= 300) break;
  }
  return { text: text.replace(/\n{3,}/g, '\n\n').slice(0, 40000), links };
})()"#;

fn script(action: &str) -> Option<&'static str> {
    Some(match action {
        // Trả `false` khi đã ở mép trang: cuộn thêm sẽ không có gì xảy ra.
        "scroll_down" => {
            "(() => { const e = document.scrollingElement; const can = e.scrollTop + innerHeight < e.scrollHeight - 2; if (can) scrollBy({top: innerHeight * 0.8, behavior: 'smooth'}); return can; })()"
        }
        "scroll_up" => {
            "(() => { const can = document.scrollingElement.scrollTop > 2; if (can) scrollBy({top: -innerHeight * 0.8, behavior: 'smooth'}); return can; })()"
        }
        "scroll_top" => "scrollTo({top: 0, behavior: 'smooth'}), true",
        "scroll_bottom" => {
            "scrollTo({top: document.documentElement.scrollHeight, behavior: 'smooth'}), true"
        }
        "media_play" => {
            "(() => { const m = document.querySelector('video, audio'); if (!m) return false; m.play().catch(() => {}); return true; })()"
        }
        // Chỉ đọc: `play()` có thể bị trang từ chối mà không báo lỗi.
        "media_playing" => {
            "[...document.querySelectorAll('video, audio')].some(m => !m.paused && !m.ended && m.readyState > 2)"
        }
        "media_pause" => {
            "(() => { const all = [...document.querySelectorAll('video, audio')]; all.forEach(m => m.pause()); return all.length > 0; })()"
        }
        // Tốc độ chỉ được chọn trong danh sách này, không ghép số vào script.
        "media_speed_0.75" => "(() => { const all = [...document.querySelectorAll('video, audio')]; all.forEach(m => m.playbackRate = 0.75); return all.length > 0; })()",
        "media_speed_1" => "(() => { const all = [...document.querySelectorAll('video, audio')]; all.forEach(m => m.playbackRate = 1); return all.length > 0; })()",
        "media_speed_1.25" => "(() => { const all = [...document.querySelectorAll('video, audio')]; all.forEach(m => m.playbackRate = 1.25); return all.length > 0; })()",
        "media_speed_1.5" => "(() => { const all = [...document.querySelectorAll('video, audio')]; all.forEach(m => m.playbackRate = 1.5); return all.length > 0; })()",
        "media_speed_2" => "(() => { const all = [...document.querySelectorAll('video, audio')]; all.forEach(m => m.playbackRate = 2); return all.length > 0; })()",
        _ => return None,
    })
}

#[tauri::command]
pub async fn browser_read_page(webview: Webview, id: String) -> Result<PageContent, String> {
    let Some(tab) = tab_of(&webview, &id) else {
        return Ok(PageContent::default());
    };
    let json = run(&tab, READ).await?;
    // Trang lỗi hoặc cố tình trả thứ khác thì coi như không có chữ.
    Ok(serde_json::from_str(&json).unwrap_or_default())
}

/// `false`: không có trang web, hoặc trang không có video để điều khiển.
#[tauri::command]
pub async fn browser_page_action(
    webview: Webview,
    id: String,
    action: String,
) -> Result<bool, String> {
    let script = script(&action).ok_or("lệnh trang không hợp lệ")?;
    let Some(tab) = tab_of(&webview, &id) else {
        return Ok(false);
    };
    Ok(run(&tab, script).await? == "true")
}

/// Chạy script trong trang và trả kết quả dạng JSON.
#[cfg(windows)]
async fn run(tab: &Webview, script: &'static str) -> Result<String, String> {
    use std::sync::mpsc;
    use std::time::Duration;
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;

    let (send, receive) = mpsc::channel::<Result<String, String>>();
    tab.with_webview(move |platform| {
        let done = send.clone();
        let started = unsafe {
            platform.controller().CoreWebView2().and_then(|view| {
                view.ExecuteScript(
                    &HSTRING::from(script),
                    &ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
                        let _ = done.send(status.map(|()| json).map_err(|e| e.to_string()));
                        Ok(())
                    })),
                )
            })
        };
        if let Err(error) = started {
            let _ = send.send(Err(error.to_string()));
        }
    })
    .map_err(|e| e.to_string())?;

    // Trang treo thì script không bao giờ xong. Đợi trên luồng riêng để không chặn runtime.
    tauri::async_runtime::spawn_blocking(move || receive.recv_timeout(Duration::from_secs(5)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "trang không phản hồi".to_string())?
}

#[cfg(not(windows))]
async fn run(_tab: &Webview, _script: &'static str) -> Result<String, String> {
    Err("đọc trang chỉ hỗ trợ Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_actions_have_a_script() {
        assert!(script("scroll_down").is_some());
        assert!(script("media_pause").is_some());
        assert!(script("media_speed_2").is_some());
        assert!(script("media_speed_99").is_none());
        assert!(script("alert(1)").is_none());
    }

    #[test]
    fn page_content_survives_a_hostile_page() {
        assert!(serde_json::from_str::<PageContent>("null").is_err());
        let page: PageContent = serde_json::from_str("null").unwrap_or_default();
        assert!(page.text.is_empty() && page.links.is_empty());
    }
}
