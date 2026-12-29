//! Trạng thái dùng chung (đóng băng). Mỗi chủ mô-đun định nghĩa kiểu của mình.
//!
//! QUY TẮC: KHÔNG giữ khoá khi gọi API webview/cửa sổ. `add_child`, `set_bounds`…
//! chạy trên luồng chính và chờ; giữ khoá lúc đó là deadlock.
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;

#[derive(Default)]
pub struct AppState {
    /// Khoá = label cửa sổ `win-<n>`.
    pub windows: Mutex<HashMap<String, crate::tabs::WindowTabs>>,
    pub downloads: Mutex<crate::downloads::Downloads>,
    pub next_window: AtomicU32,
}
