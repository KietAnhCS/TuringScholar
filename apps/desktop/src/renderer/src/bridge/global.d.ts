import type { BrowserApi } from './browser'
import type { DownloadsApi } from './downloads'
import type { WindowApi } from './win'

declare global {
  interface Window {
    browser: BrowserApi
    downloads: DownloadsApi
    win: WindowApi
  }
}

export {}
