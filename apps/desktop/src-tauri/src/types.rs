//! Kiểu đi qua IPC (đóng băng). Khớp `src/renderer/src/bridge/types.ts`.
use serde::Serialize;

pub const EVENT_TABS: &str = "browser:tabs";
pub const EVENT_SHORTCUT: &str = "browser:shortcut";
pub const EVENT_FOUND_IN_PAGE: &str = "browser:foundInPage";
pub const EVENT_DOWNLOADS: &str = "downloads:changed";
pub const EVENT_MAXIMIZE: &str = "win:maximizeChanged";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabState {
    /// Cũng là label của webview thẻ: `tab-<số cửa sổ>-<số thẻ>`.
    pub id: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub nav: crate::nav::Nav,
    pub incognito: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsSnapshot {
    pub tabs: Vec<TabState>,
    pub active_tab_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindResult {
    pub tab_id: String,
    pub active_match_ordinal: i32,
    pub matches: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DownloadState {
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Interrupted,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadInfo {
    pub id: String,
    pub url: String,
    pub file_name: String,
    pub mime_type: String,
    pub save_path: String,
    pub total_bytes: Option<u64>,
    pub received_bytes: u64,
    pub state: DownloadState,
    /// Mili giây từ epoch.
    pub started_at: u64,
    pub speed_bytes_per_second: Option<u64>,
    pub incognito: bool,
}
