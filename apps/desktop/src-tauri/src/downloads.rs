//! Tải xuống. Chủ: F4. Hành vi theo `legacy/desktop-app/src/main/downloadManager.ts`.
//!
//! Không dùng `on_download` của Tauri: WebView2 `DownloadStarting` được gắn trực tiếp để có
//! `ICoreWebView2DownloadOperation` (tiến độ, tạm dừng, tiếp tục, huỷ).
//!
//! Đối tượng COM chỉ sống trên luồng chính (`platform::OPERATIONS`); phần dữ liệu thuần nằm
//! trong `AppState`. Không giữ khoá khi gọi COM hay API webview.
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, Emitter, EventTarget, Manager, Webview, Wry};

use crate::state::AppState;
use crate::types::{DownloadInfo, DownloadState, EVENT_DOWNLOADS};

/// Khoảng tối thiểu giữa hai mốc đo tốc độ.
const SPEED_INTERVAL_MS: u64 = 500;
/// Byte đứng yên lâu hơn mức này mới coi là tốc độ 0 (WebView2 cập nhật số byte theo đợt).
const STALL_MS: u64 = 2_000;
/// Giãn cách tối thiểu giữa hai lần phát tiến độ (đổi trạng thái thì phát ngay).
const PROGRESS_INTERVAL_MS: u64 = 200;
/// Độ dài tên tệp tối đa (đơn vị UTF-16), chừa chỗ cho thư mục trong giới hạn MAX_PATH.
const MAX_NAME_UNITS: usize = 150;

/// Đuôi tệp được mở thẳng bằng ứng dụng mặc định. Danh sách CHO PHÉP, không phải danh sách cấm:
/// Windows có quá nhiều kiểu tệp chạy được mã (exe, bat, lnk, hta, js, msi…) để liệt kê cho đủ.
const OPENABLE_EXTENSIONS: &[&str] = &[
    "pdf", "txt", "log", "md", "csv", "json", "rtf", "epub", // văn bản
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "ico", "avif", "heic", // ảnh
    "mp3", "wav", "flac", "aac", "ogg", "m4a", "opus", // âm thanh
    "mp4", "mkv", "webm", "avi", "mov", "wmv", "m4v", // video
    "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", // văn phòng
    "zip", "7z", "rar", "gz", "tar", // nén
];

struct Entry {
    window: String,
    /// Label webview thẻ đã mở lượt tải.
    source: String,
    info: DownloadInfo,
    /// Mốc đo tốc độ gần nhất: (thời điểm ms, số byte đã nhận).
    sample: (u64, u64),
    emitted_at: u64,
}

/// Toàn app; mỗi mục phải nhớ cửa sổ gốc để `list`/`downloads:changed` chỉ trả đúng cửa sổ.
#[derive(Default)]
pub struct Downloads {
    /// Theo thứ tự bắt đầu (cũ nhất trước).
    entries: Vec<Entry>,
    next_id: u64,
}

impl Downloads {
    fn add(&mut self, window: String, source: String, mut info: DownloadInfo) -> String {
        self.next_id += 1;
        info.id = format!("dl-{}-{}", info.started_at, self.next_id);
        let id = info.id.clone();
        let started_at = info.started_at;
        self.entries.push(Entry {
            window,
            source,
            info,
            sample: (started_at, 0),
            emitted_at: started_at,
        });
        id
    }

    /// Mới nhất trước.
    fn list(&self, window: &str) -> Vec<DownloadInfo> {
        self.entries
            .iter()
            .rev()
            .filter(|e| e.window == window)
            .map(|e| e.info.clone())
            .collect()
    }

    fn entry_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.info.id == id)
    }

    /// Mục `id` chỉ khi nó thuộc cửa sổ `window`.
    fn find(&self, window: &str, id: &str) -> Option<&DownloadInfo> {
        self.entries
            .iter()
            .find(|e| e.window == window && e.info.id == id)
            .map(|e| &e.info)
    }

    fn remove(&mut self, window: &str, id: &str) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|e| !(e.window == window && e.info.id == id));
        self.entries.len() != before
    }

    /// Xoá mọi mục đã kết thúc của cửa sổ; trả về id đã xoá.
    fn clear_finished(&mut self, window: &str) -> Vec<String> {
        let mut removed = Vec::new();
        self.entries.retain(|e| {
            let finished = e.window == window
                && !matches!(
                    e.info.state,
                    DownloadState::InProgress | DownloadState::Paused
                );
            if finished {
                removed.push(e.info.id.clone());
            }
            !finished
        });
        removed
    }

    /// Đường dẫn đang được một lượt tải chưa xong giữ chỗ (tệp đích chưa có trên đĩa).
    fn is_reserved(&self, path: &Path) -> bool {
        let wanted = path.to_string_lossy().to_lowercase();
        self.entries.iter().any(|e| {
            !matches!(
                e.info.state,
                DownloadState::Completed | DownloadState::Cancelled
            ) && e.info.save_path.to_lowercase() == wanted
        })
    }

    fn state_of(&self, id: &str) -> Option<DownloadState> {
        self.entries
            .iter()
            .find(|e| e.info.id == id)
            .map(|e| e.info.state)
    }

    fn is_active(&self, id: &str) -> bool {
        matches!(
            self.state_of(id),
            Some(DownloadState::InProgress | DownloadState::Paused)
        )
    }

    fn path_of(&self, id: &str) -> Option<PathBuf> {
        self.entries
            .iter()
            .find(|e| e.info.id == id)
            .map(|e| PathBuf::from(&e.info.save_path))
    }

    fn source_of(&self, id: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.info.id == id)
            .map(|e| e.source.clone())
    }

    /// Cập nhật một lượt "mồ côi" (thẻ nguồn đã đóng) theo tệp trên đĩa. `size = None`: tệp
    /// không còn; `writing`: WebView2 còn đang giữ tệp.
    fn follow_file(
        &mut self,
        id: &str,
        size: Option<u64>,
        writing: bool,
        now: u64,
    ) -> Option<String> {
        let entry = self.entry_mut(id)?;
        let (state, total) = (entry.info.state, entry.info.total_bytes);
        let state = match size {
            // Tạm dừng rồi mất thẻ: không còn cách nào tiếp tục.
            _ if state == DownloadState::Paused => DownloadState::Interrupted,
            Some(_) if writing => DownloadState::InProgress,
            Some(size) if total.is_none_or(|total| size >= total) => DownloadState::Completed,
            _ => DownloadState::Interrupted,
        };
        let received = size.unwrap_or(entry.info.received_bytes);
        let progressed = self.progress(id, received, None, now);
        self.set_state(id, state, now).or(progressed)
    }

    /// Ghi tiến độ. Trả về cửa sổ cần phát sự kiện, hoặc `None` nếu chưa cần phát.
    fn progress(
        &mut self,
        id: &str,
        received: u64,
        total: Option<u64>,
        now: u64,
    ) -> Option<String> {
        let entry = self.entry_mut(id)?;
        let changed = entry.info.received_bytes != received;
        entry.info.received_bytes = received;
        if entry.info.total_bytes.is_none() {
            entry.info.total_bytes = total;
        }
        let (last_time, last_bytes) = entry.sample;
        let elapsed = now.saturating_sub(last_time);
        let due = elapsed >= SPEED_INTERVAL_MS && (received != last_bytes || elapsed >= STALL_MS);
        if due && entry.info.state == DownloadState::InProgress {
            entry.sample = (now, received);
            entry.info.speed_bytes_per_second =
                Some(received.saturating_sub(last_bytes).saturating_mul(1000) / elapsed);
        }
        if !(changed || due) || now.saturating_sub(entry.emitted_at) < PROGRESS_INTERVAL_MS {
            return None;
        }
        entry.emitted_at = now;
        Some(entry.window.clone())
    }

    /// Đổi trạng thái. `Cancelled` và `Completed` là trạng thái cuối.
    fn set_state(&mut self, id: &str, state: DownloadState, now: u64) -> Option<String> {
        let entry = self.entry_mut(id)?;
        if matches!(
            entry.info.state,
            DownloadState::Completed | DownloadState::Cancelled
        ) || entry.info.state == state
        {
            return None;
        }
        if state != DownloadState::InProgress {
            entry.info.speed_bytes_per_second = None;
        } else {
            entry.sample = (now, entry.info.received_bytes);
        }
        entry.info.state = state;
        entry.emitted_at = now;
        Some(entry.window.clone())
    }
}

fn lock(app: &AppHandle) -> MutexGuard<'_, Downloads> {
    app.state::<AppState>()
        .inner()
        .downloads
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn emit(app: &AppHandle, window: &str) {
    let list = lock(app).list(window);
    let target = EventTarget::webview(crate::windows::chrome_label(window));
    // Cửa sổ có thể đã đóng; không có ai để báo lỗi.
    let _ = app.emit_to(target, EVENT_DOWNLOADS, list);
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Ký tự đổi chiều chữ: `gpj.exe` có thể hiện thành `exe.jpg`.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

fn is_device_name(stem: &str) -> bool {
    let stem = stem.trim_end().to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    let digit = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    digit.is_some_and(|d| {
        let mut chars = d.chars();
        matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
    })
}

/// `("a.tar", ".gz")`; đuôi quá dài không được coi là đuôi.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 20 => name.split_at(dot),
        _ => (name, ""),
    }
}

fn truncate_units(text: &str, max: usize) -> &str {
    let mut units = 0;
    for (index, c) in text.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &text[..index];
        }
    }
    text
}

/// Tên tệp an toàn: một thành phần đường dẫn duy nhất, hợp lệ trên Windows.
fn sanitize_file_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !is_bidi_control(*c))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trim = |s: &str| {
        s.trim_matches(|c: char| c == '.' || c.is_whitespace())
            .to_string()
    };
    let mut name = trim(&cleaned);
    if name.encode_utf16().count() > MAX_NAME_UNITS {
        let (stem, extension) = split_extension(&name);
        let room = MAX_NAME_UNITS - extension.encode_utf16().count();
        name = trim(&format!("{}{extension}", truncate_units(stem, room)));
    }
    if name.is_empty() {
        return "download".into();
    }
    if is_device_name(name.split('.').next().unwrap_or_default()) {
        name.insert(0, '_');
    }
    name
}

/// `dir/name`, thêm ` (n)` cho tới khi không đè lên tệp nào.
fn unique_path(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let (stem, extension) = split_extension(name);
    let mut path = dir.join(name);
    let mut n = 1;
    while taken(&path) && n < 10_000 {
        path = dir.join(format!("{stem} ({n}){extension}"));
        n += 1;
    }
    path
}

fn is_openable(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        OPENABLE_EXTENSIONS
            .iter()
            .any(|o| e.eq_ignore_ascii_case(o))
    })
}

/// Còn tiến trình khác giữ tệp không (WebView2 giữ tệp đích suốt lúc đang tải).
#[cfg(windows)]
fn is_being_written(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

#[cfg(not(windows))]
fn is_being_written(_path: &Path) -> bool {
    false
}

#[cfg(not(windows))]
fn mark_from_internet(_path: &Path) {}

/// Gắn Mark-of-the-Web (SmartScreen, Protected View) nếu chưa có. WebView2 tự gắn, trừ khi
/// thẻ nguồn đã đóng trước lúc tải xong. Ổ không phải NTFS thì bỏ qua.
#[cfg(windows)]
fn mark_from_internet(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if let Ok(mut file) = std::fs::File::create_new(stream) {
        let _ = std::io::Write::write_all(&mut file, b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

/// Chọn sẵn tệp trong trình quản lý tệp; tệp đã mất thì mở thư mục chứa nó.
fn reveal(path: &Path) -> std::io::Result<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    #[cfg(windows)]
    if path.is_file() {
        use std::os::windows::process::CommandExt;
        // Đường dẫn đầy đủ: không để một `explorer.exe` trong thư mục hiện hành chen vào.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        // `raw_arg`: explorer đòi dấu nháy nằm SAU `/select,`. Tên Windows không chứa được `"`.
        std::process::Command::new(PathBuf::from(root).join("explorer.exe"))
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()?;
        return Ok(());
    }
    open::that_detached(parent)
}

#[cfg(windows)]
mod platform {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use tauri::{AppHandle, Manager, Webview};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
        take_pwstr,
    };
    use windows_core::{BOOL, HSTRING, Interface, PWSTR};

    use super::{
        SPEED_INTERVAL_MS, emit, is_being_written, lock, mark_from_internet, now_ms,
        sanitize_file_name, unique_path,
    };
    use crate::types::{DownloadInfo, DownloadState};

    thread_local! {
        /// Chỉ luồng chính đụng tới. Luôn `clone` ra rồi mới gọi COM (COM có thể gọi ngược lại).
        static OPERATIONS: RefCell<HashMap<String, ICoreWebView2DownloadOperation>> =
            RefCell::default();
    }

    #[derive(Clone, Copy)]
    pub enum Action {
        Pause,
        Resume,
        Cancel,
    }

    pub fn attach(app: &AppHandle, webview: &Webview, incognito: bool) {
        let app = app.clone();
        let window = webview.window().label().to_string();
        let source = webview.label().to_string();
        let result = webview.with_webview(move |platform| {
            let registered =
                unsafe { register(&app, platform.controller(), window, source, incognito) };
            if let Err(error) = registered {
                eprintln!("không gắn được trình tải xuống: {error}");
            }
        });
        if let Err(error) = result {
            eprintln!("không gắn được trình tải xuống: {error}");
        }
    }

    unsafe fn register(
        app: &AppHandle,
        controller: ICoreWebView2Controller,
        window: String,
        source: String,
        incognito: bool,
    ) -> windows_core::Result<()> {
        let webview: ICoreWebView2_4 = unsafe { controller.CoreWebView2()? }.cast()?;
        let app = app.clone();
        let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                unsafe { start(&app, &args, &window, &source, incognito)? };
            }
            Ok(())
        }));
        let mut token = 0;
        unsafe { webview.add_DownloadStarting(&handler, &mut token) }
    }

    fn read_string(
        read: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>,
    ) -> windows_core::Result<String> {
        let mut value = PWSTR::null();
        read(&mut value)?;
        Ok(take_pwstr(value))
    }

    /// (đã nhận, tổng). Tổng `-1`/`0` = máy chủ không gửi Content-Length = không biết.
    unsafe fn bytes(operation: &ICoreWebView2DownloadOperation) -> (u64, Option<u64>) {
        let (mut received, mut total) = (0i64, 0i64);
        unsafe {
            let _ = operation.BytesReceived(&mut received);
            let _ = operation.TotalBytesToReceive(&mut total);
        }
        (
            received.max(0) as u64,
            u64::try_from(total).ok().filter(|&t| t > 0),
        )
    }

    unsafe fn start(
        app: &AppHandle,
        args: &ICoreWebView2DownloadStartingEventArgs,
        window: &str,
        source: &str,
        incognito: bool,
    ) -> windows_core::Result<()> {
        let id_for_watch;
        unsafe {
            let operation = args.DownloadOperation()?;
            let suggested = PathBuf::from(read_string(|p| args.ResultFilePath(p))?);
            let raw_name = suggested
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let directory = app
                .path()
                .download_dir()
                .ok()
                .or_else(|| suggested.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let url = read_string(|p| operation.Uri(p))?;
            let mime_type = read_string(|p| operation.MimeType(p)).unwrap_or_default();
            let (received_bytes, total_bytes) = bytes(&operation);

            let path = {
                let downloads = lock(app);
                unique_path(&directory, &sanitize_file_name(&raw_name), |p| {
                    p.symlink_metadata().is_ok() || downloads.is_reserved(p)
                })
            };
            args.SetResultFilePath(&HSTRING::from(path.as_path()))?;
            // Ẩn hộp tải xuống mặc định của WebView2: giao diện app tự hiện danh sách.
            args.SetHandled(true)?;

            let info = DownloadInfo {
                id: String::new(),
                url,
                file_name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                mime_type,
                save_path: path.to_string_lossy().into_owned(),
                total_bytes,
                received_bytes,
                state: DownloadState::InProgress,
                started_at: now_ms(),
                speed_bytes_per_second: None,
                incognito,
            };
            let id = lock(app).add(window.to_string(), source.to_string(), info);
            OPERATIONS.with_borrow_mut(|ops| ops.insert(id.clone(), operation.clone()));

            id_for_watch = id.clone();
            let (handle, key) = (app.clone(), id.clone());
            let progress = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op {
                    refresh(&handle, &key, &op);
                }
                Ok(())
            }));
            let mut token = 0;
            operation.add_BytesReceivedChanged(&progress, &mut token)?;

            let (handle, key) = (app.clone(), id);
            let changed = StateChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op {
                    refresh(&handle, &key, &op);
                }
                Ok(())
            }));
            operation.add_StateChanged(&changed, &mut token)?;

            emit(app, window);
        }
        watch(app, id_for_watch);
        Ok(())
    }

    /// Đóng thẻ nguồn thì WebView2 vẫn tải tiếp, nhưng operation chết theo webview: không còn
    /// sự kiện, thuộc tính đứng yên, Pause/Cancel báo lỗi. Khi đó chỉ còn cách theo dõi tệp.
    fn watch(app: &AppHandle, id: String) {
        let app = app.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(SPEED_INTERVAL_MS));
                let (active, source) = {
                    let downloads = lock(&app);
                    (downloads.is_active(&id), downloads.source_of(&id))
                };
                let Some(source) = source.filter(|_| active) else {
                    break;
                };
                if app.get_webview(&source).is_none() {
                    follow_file(&app, &id);
                    continue;
                }
                let (handle, key) = (app.clone(), id.clone());
                if app.run_on_main_thread(move || poll(&handle, &key)).is_err() {
                    break;
                }
            }
        });
    }

    fn follow_file(app: &AppHandle, id: &str) {
        let path = lock(app).path_of(id);
        let Some(path) = path else {
            return;
        };
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        let writing = is_being_written(&path);
        let (window, state) = {
            let mut downloads = lock(app);
            let window = downloads.follow_file(id, size, writing, now_ms());
            (window, downloads.state_of(id))
        };
        if state == Some(DownloadState::Completed) {
            mark_from_internet(&path);
        }
        if let Some(window) = window {
            emit(app, &window);
        }
    }

    fn poll(app: &AppHandle, id: &str) {
        let Some(operation) = OPERATIONS.with_borrow(|ops| ops.get(id).cloned()) else {
            return;
        };
        unsafe { refresh(app, id, &operation) };
    }

    unsafe fn can_resume(operation: &ICoreWebView2DownloadOperation) -> bool {
        let mut can = BOOL::default();
        unsafe { operation.CanResume(&mut can).is_ok() && can.as_bool() }
    }

    /// Đọc trạng thái và tiến độ từ operation; phát sự kiện khi có gì đáng báo.
    unsafe fn refresh(app: &AppHandle, id: &str, operation: &ICoreWebView2DownloadOperation) {
        let mut raw = COREWEBVIEW2_DOWNLOAD_STATE::default();
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
        unsafe {
            if operation.State(&mut raw).is_err() {
                return;
            }
            let _ = operation.InterruptReason(&mut reason);
        }
        let state = match raw {
            COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => DownloadState::Completed,
            COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS => DownloadState::InProgress,
            _ => match reason {
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED => DownloadState::Paused,
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => DownloadState::Cancelled,
                _ => DownloadState::Interrupted,
            },
        };
        let (received, total) = unsafe { bytes(operation) };
        let window = {
            let mut downloads = lock(app);
            let progressed = downloads.progress(id, received, total, now_ms());
            downloads.set_state(id, state, now_ms()).or(progressed)
        };
        let finished = match state {
            DownloadState::Completed | DownloadState::Cancelled => true,
            // Còn tiếp tục được thì giữ lại cho nút "Thử lại".
            DownloadState::Interrupted => !unsafe { can_resume(operation) },
            DownloadState::InProgress | DownloadState::Paused => false,
        };
        if finished {
            release(id);
        }
        if let Some(window) = window {
            emit(app, &window);
        }
    }

    fn release(id: &str) {
        let operation = OPERATIONS.with_borrow_mut(|ops| ops.remove(id));
        drop(operation);
    }

    /// Chạy trên luồng chính.
    pub fn control(app: &AppHandle, id: &str, action: Action) {
        let Some(operation) = OPERATIONS.with_borrow(|ops| ops.get(id).cloned()) else {
            return;
        };
        let was_interrupted = lock(app).state_of(id) == Some(DownloadState::Interrupted);
        let (done, state) = unsafe {
            match action {
                Action::Pause => (operation.Pause(), DownloadState::Paused),
                // `Resume` trên một lượt không tiếp tục được không làm gì: kiểm trước.
                Action::Resume if can_resume(&operation) => {
                    (operation.Resume(), DownloadState::InProgress)
                }
                Action::Resume => return,
                Action::Cancel => (operation.Cancel(), DownloadState::Cancelled),
            }
        };
        if done.is_err() {
            return;
        }
        // Huỷ một lượt đang tạm dừng/gián đoạn không đổi `State`, nên không có `StateChanged`.
        let window = lock(app).set_state(id, state, now_ms());
        match action {
            Action::Cancel => release(id),
            // Lượt gián đoạn đã thôi được theo dõi.
            Action::Resume if was_interrupted => watch(app, id.to_string()),
            _ => {}
        }
        if let Some(window) = window {
            emit(app, &window);
        }
    }

    /// Bỏ các mục đã rời danh sách: huỷ lượt còn dở rồi thả đối tượng COM.
    pub fn discard(ids: &[String]) {
        for id in ids {
            let operation = OPERATIONS.with_borrow_mut(|ops| ops.remove(id));
            if let Some(operation) = operation {
                let _ = unsafe { operation.Cancel() };
            }
        }
    }
}

/// `DownloadStarting` và `ICoreWebView2DownloadOperation` chỉ có trên Windows.
#[cfg(not(windows))]
mod platform {
    use tauri::{AppHandle, Webview};

    #[derive(Clone, Copy)]
    pub enum Action {
        Pause,
        Resume,
        Cancel,
    }

    pub fn attach(_app: &AppHandle, _webview: &Webview, _incognito: bool) {}
    pub fn control(_app: &AppHandle, _id: &str, _action: Action) {}
    pub fn discard(_ids: &[String]) {}
}

/// Không đặt `on_download`: handler COM trong `attach` là nơi duy nhất xử lý lượt tải.
pub fn configure_tab(
    builder: WebviewBuilder<Wry>,
    _app: &AppHandle,
    _incognito: bool,
) -> WebviewBuilder<Wry> {
    builder
}

/// Gắn `DownloadStarting` của WebView2 (tiến độ, tạm dừng, huỷ).
pub fn attach(app: &AppHandle, webview: &Webview, incognito: bool) {
    platform::attach(app, webview, incognito);
}

/// Thao tác lên một lượt tải của chính cửa sổ gọi lệnh.
fn control(webview: &Webview, id: String, action: platform::Action) -> Result<(), String> {
    let app = webview.app_handle().clone();
    if lock(&app).find(webview.window().label(), &id).is_none() {
        return Ok(());
    }
    let handle = app.clone();
    app.run_on_main_thread(move || platform::control(&handle, &id, action))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn downloads_list(webview: Webview) -> Result<Vec<DownloadInfo>, String> {
    Ok(lock(webview.app_handle()).list(webview.window().label()))
}

#[tauri::command]
pub async fn downloads_pause(webview: Webview, id: String) -> Result<(), String> {
    control(&webview, id, platform::Action::Pause)
}

#[tauri::command]
pub async fn downloads_resume(webview: Webview, id: String) -> Result<(), String> {
    control(&webview, id, platform::Action::Resume)
}

#[tauri::command]
pub async fn downloads_cancel(webview: Webview, id: String) -> Result<(), String> {
    control(&webview, id, platform::Action::Cancel)
}

/// Chuỗi rỗng = mở được; ngược lại là thông báo lỗi.
///
/// Khác Electron có chủ ý: tệp không thuộc `OPENABLE_EXTENSIONS` không được chạy từ app, chỉ
/// được chỉ ra trong thư mục để người dùng tự quyết.
#[tauri::command]
pub async fn downloads_open(webview: Webview, id: String) -> Result<String, String> {
    let path = lock(webview.app_handle())
        .find(webview.window().label(), &id)
        .filter(|info| info.state == DownloadState::Completed && !info.save_path.is_empty())
        .map(|info| PathBuf::from(&info.save_path));
    let Some(path) = path else {
        return Ok("Tệp chưa tải xong.".into());
    };
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_file() {
            return "Tệp không còn trên đĩa.".to_string();
        }
        if !is_openable(&path) {
            let _ = reveal(&path);
            return "Vì an toàn, trình duyệt không mở trực tiếp loại tệp này. \
                    Hãy kiểm tra rồi mở từ thư mục Tải xuống."
                .to_string();
        }
        match open::that(&path) {
            Ok(()) => String::new(),
            Err(error) => format!("Không mở được tệp: {error}"),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn downloads_show_in_folder(webview: Webview, id: String) -> Result<(), String> {
    let path = lock(webview.app_handle())
        .find(webview.window().label(), &id)
        .filter(|info| !info.save_path.is_empty())
        .map(|info| PathBuf::from(&info.save_path));
    match path {
        Some(path) => reveal(&path).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// Xoá khỏi danh sách, KHÔNG xoá tệp đã tải xong trên đĩa. Lượt còn dở thì bị huỷ.
#[tauri::command]
pub async fn downloads_remove(webview: Webview, id: String) -> Result<(), String> {
    let app = webview.app_handle();
    let window = webview.window().label().to_string();
    if !lock(app).remove(&window, &id) {
        return Ok(());
    }
    emit(app, &window);
    app.run_on_main_thread(move || platform::discard(&[id]))
        .map_err(|e| e.to_string())
}

/// Xoá mọi mục đã kết thúc; mục đang tải hoặc tạm dừng được giữ.
#[tauri::command]
pub async fn downloads_clear_finished(webview: Webview) -> Result<(), String> {
    let app = webview.app_handle();
    let window = webview.window().label().to_string();
    let removed = lock(app).clear_finished(&window);
    emit(app, &window);
    app.run_on_main_thread(move || platform::discard(&removed))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn downloads_default_directory(app: AppHandle) -> Result<String, String> {
    app.path()
        .download_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(path: &str) -> DownloadInfo {
        DownloadInfo {
            id: String::new(),
            url: "https://example.com/a".into(),
            file_name: "a".into(),
            mime_type: String::new(),
            save_path: path.into(),
            total_bytes: None,
            received_bytes: 0,
            state: DownloadState::InProgress,
            started_at: 1_000,
            speed_bytes_per_second: None,
            incognito: false,
        }
    }

    #[test]
    fn sanitize_keeps_ordinary_names() {
        for name in [
            "báo cáo (1).pdf",
            "archive.tar.gz",
            "console.log",
            "com10.txt",
        ] {
            assert_eq!(sanitize_file_name(name), name);
        }
    }

    #[test]
    fn sanitize_removes_path_and_reserved_characters() {
        assert_eq!(sanitize_file_name("..\\..\\evil.exe"), "_.._evil.exe");
        assert_eq!(sanitize_file_name("../etc/passwd"), "_etc_passwd");
        assert_eq!(
            sanitize_file_name("C:\\x\\a<b>|c?*\".txt"),
            "C__x_a_b__c___.txt"
        );
        assert_eq!(sanitize_file_name("a.txt:hidden\u{0}\n"), "a.txt_hidden__");
        assert_eq!(sanitize_file_name("run.exe. . "), "run.exe");
        assert_eq!(sanitize_file_name("photo\u{202e}gpj.exe"), "photogpj.exe");
        assert_eq!(sanitize_file_name(" .. "), "download");
        assert_eq!(sanitize_file_name(""), "download");
    }

    #[test]
    fn sanitize_escapes_device_names_and_limits_length() {
        for name in ["CON", "nul.txt", "Com1.tar.gz", "LPT9", "aux .log"] {
            assert_eq!(sanitize_file_name(name), format!("_{name}"));
        }
        let long = sanitize_file_name(&format!("{}.pdf", "😀".repeat(200)));
        assert!(long.encode_utf16().count() <= MAX_NAME_UNITS);
        assert!(long.ends_with("😀.pdf"));
    }

    #[test]
    fn unique_path_numbers_taken_names() {
        let dir = Path::new("d");
        assert_eq!(unique_path(dir, "a.txt", |_| false), dir.join("a.txt"));
        let taken = [dir.join("a.txt"), dir.join("a (1).txt")];
        assert_eq!(
            unique_path(dir, "a.txt", |p| taken.iter().any(|t| t == p)),
            dir.join("a (2).txt")
        );
    }

    #[test]
    fn only_allowed_types_are_opened() {
        for name in ["a.pdf", "a.JPG", "a.tar.gz"] {
            assert!(is_openable(Path::new(name)), "{name}");
        }
        for name in [
            "a.exe",
            "a.BAT",
            "a.lnk",
            "a.pdf.exe",
            "a.js",
            "a.html",
            "a.svg",
            "a.msi",
            "a.ps1",
            "a",
            ".pdf",
        ] {
            assert!(!is_openable(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn entries_are_scoped_to_their_window_and_newest_first() {
        let mut downloads = Downloads::default();
        let first = downloads.add("win-1".into(), "tab".into(), info("C:\\d\\A.txt"));
        let second = downloads.add("win-1".into(), "tab".into(), info("C:\\d\\b.txt"));
        let other = downloads.add("win-2".into(), "tab".into(), info("C:\\d\\c.txt"));
        let ids: Vec<_> = downloads.list("win-1").into_iter().map(|i| i.id).collect();
        assert_eq!(ids, [second.clone(), first.clone()]);
        assert!(downloads.find("win-2", &first).is_none());
        assert!(!downloads.remove("win-2", &first));
        assert!(downloads.is_reserved(Path::new("c:\\D\\a.txt")));

        downloads.set_state(&first, DownloadState::Completed, 2_000);
        downloads.set_state(&other, DownloadState::Cancelled, 2_000);
        downloads.set_state(&second, DownloadState::Paused, 2_000);
        assert!(!downloads.is_reserved(Path::new("C:\\d\\A.txt")));
        assert_eq!(downloads.clear_finished("win-1"), [first]);
        assert_eq!(downloads.list("win-1").len(), 1);
        assert_eq!(downloads.list("win-2").len(), 1);
    }

    #[test]
    fn speed_is_measured_over_at_least_half_a_second() {
        let mut downloads = Downloads::default();
        let id = downloads.add("win-1".into(), "tab".into(), info("a"));
        let speed = |d: &Downloads| d.list("win-1")[0].speed_bytes_per_second;

        assert_eq!(downloads.progress(&id, 100, None, 1_100), None);
        assert_eq!(speed(&downloads), None);
        assert!(downloads.progress(&id, 1_000, Some(5_000), 1_500).is_some());
        assert_eq!(speed(&downloads), Some(2_000));
        downloads.progress(&id, 1_200, None, 1_800);
        assert_eq!(speed(&downloads), Some(2_000));
        assert_eq!(downloads.list("win-1")[0].total_bytes, Some(5_000));

        downloads.set_state(&id, DownloadState::Paused, 2_000);
        assert_eq!(speed(&downloads), None);
        downloads.set_state(&id, DownloadState::InProgress, 10_000);
        downloads.progress(&id, 2_200, None, 11_000);
        assert_eq!(speed(&downloads), Some(1_000));
    }

    #[test]
    fn orphaned_downloads_follow_the_file() {
        use DownloadState::{Completed, InProgress, Interrupted, Paused};
        for (total, size, writing, before, after) in [
            (Some(10), Some(4), true, InProgress, InProgress),
            (Some(10), Some(10), false, InProgress, Completed),
            (None, Some(4), false, InProgress, Completed),
            (Some(10), Some(4), false, InProgress, Interrupted),
            (Some(10), None, false, InProgress, Interrupted),
            (Some(10), Some(4), true, Paused, Interrupted),
        ] {
            let mut downloads = Downloads::default();
            let id = downloads.add("win-1".into(), "tab".into(), info("a"));
            downloads.entry_mut(&id).unwrap().info.total_bytes = total;
            downloads.set_state(&id, before, 1);
            downloads.follow_file(&id, size, writing, 2_000);
            assert_eq!(downloads.state_of(&id), Some(after), "{total:?} {size:?}");
        }
    }

    #[test]
    fn finished_states_are_final() {
        let mut downloads = Downloads::default();
        let id = downloads.add("win-1".into(), "tab".into(), info("a"));
        assert!(
            downloads
                .set_state(&id, DownloadState::Cancelled, 1)
                .is_some()
        );
        assert!(
            downloads
                .set_state(&id, DownloadState::Interrupted, 2)
                .is_none()
        );
        assert_eq!(downloads.list("win-1")[0].state, DownloadState::Cancelled);
    }
}
