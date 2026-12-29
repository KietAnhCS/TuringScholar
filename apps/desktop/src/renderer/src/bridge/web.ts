// Bản thay thế khi mở giao diện bằng trình duyệt thường (http://localhost:5173):
// không có Rust phía sau nên chỉ có một "thẻ" là chính trang này.
import type { BrowserApi } from './browser'
import type { DownloadsApi } from './downloads'
import type { TabsSnapshot } from './types'
import type { WindowApi } from './win'

export const isWeb = (): boolean => !('__TAURI_INTERNALS__' in window)

const HOME = 'vnsearch://home'
const snapshot: TabsSnapshot = {
  tabs: [{ id: 'web', url: HOME, title: 'TuringScholar', loading: false, nav: { seq: 0, phase: 'done', http: 0, error: '' }, incognito: false }],
  activeTabId: 'web'
}
const none = async (): Promise<void> => undefined
const silent = (): void => undefined
const unsubscribe = (): (() => void) => silent

function openExternal(url?: string): void {
  if (url && /^https?:\/\//i.test(url)) window.open(url, '_blank', 'noopener,noreferrer')
}

export const webBrowserApi: BrowserApi = {
  listTabs: async () => snapshot,
  newTab: async (url) => {
    openExternal(url)
    return 'web'
  },
  closeTab: none,
  switchTab: none,
  navigate: async (_id, url) => openExternal(url),
  reload: async () => window.location.reload(),
  print: async () => window.print(),
  setZoom: none,
  findInPage: none,
  stopFindInPage: none,
  readPage: async () => ({ text: '', links: [] }),
  pageAction: async () => false,
  setPanelWidth: silent,
  setOverlay: silent,
  onTabsChanged: unsubscribe,
  onShortcut: unsubscribe,
  onFoundInPage: unsubscribe
}

export const webDownloadsApi: DownloadsApi = {
  list: async () => [],
  pause: none,
  resume: none,
  cancel: none,
  open: async () => '',
  showInFolder: none,
  remove: none,
  clearFinished: none,
  defaultDirectory: async () => '',
  onChanged: unsubscribe
}

export const webWindowApi: WindowApi = {
  minimize: silent,
  close: silent,
  toggleFullScreen: silent,
  dragStart: silent,
  dragEnd: silent,
  newWindow: silent,
  isMaximized: async () => false,
  toggleMaximize: async () => false,
  onMaximizeChanged: unsubscribe
}
