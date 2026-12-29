/** Kiểu đi qua IPC. Phải khớp `src-tauri/src/types.rs` (serde camelCase). */

/** Kết quả thật của lượt tải gần nhất; xem `src-tauri/src/nav.rs`. */
export interface NavState {
  /** Tăng mỗi lượt tải. */
  seq: number
  phase: 'started' | 'shown' | 'done' | 'failed'
  /** 0: không có phản hồi HTTP. */
  http: number
  error: string
}

export interface TabState {
  id: string
  url: string
  title: string
  loading: boolean
  nav: NavState
  incognito: boolean
}

export interface TabsSnapshot {
  tabs: TabState[]
  activeTabId: string | null
}

export interface FindResult {
  tabId: string
  activeMatchOrdinal: number
  matches: number
}

/** Chữ và liên kết của trang đang mở. Do trang web quyết định nên KHÔNG đáng tin: chỉ để đọc. */
export interface PageContent {
  text: string
  links: { text: string; url: string }[]
}

export type PageAction =
  | 'scroll_down'
  | 'scroll_up'
  | 'scroll_top'
  | 'scroll_bottom'
  | 'media_play'
  | 'media_playing'
  | 'media_pause'
  | `media_speed_${number}`

export type DownloadState = 'IN_PROGRESS' | 'PAUSED' | 'COMPLETED' | 'CANCELLED' | 'INTERRUPTED'

export interface DownloadInfo {
  id: string
  url: string
  fileName: string
  mimeType: string
  savePath: string
  totalBytes: number | null
  receivedBytes: number
  state: DownloadState
  startedAt: number
  speedBytesPerSecond: number | null
  incognito: boolean
}
