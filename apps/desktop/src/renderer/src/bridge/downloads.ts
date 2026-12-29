import { invoke, read, subscribe } from './ipc'
import type { DownloadInfo } from './types'

export const downloadsApi = {
  list: (): Promise<DownloadInfo[]> => read('downloads_list'),
  pause: (id: string): Promise<void> => invoke('downloads_pause', { id }),
  resume: (id: string): Promise<void> => invoke('downloads_resume', { id }),
  cancel: (id: string): Promise<void> => invoke('downloads_cancel', { id }),
  /** @returns chuỗi rỗng khi mở được; thông báo lỗi khi không. */
  open: (id: string): Promise<string> => invoke('downloads_open', { id }),
  showInFolder: (id: string): Promise<void> => invoke('downloads_show_in_folder', { id }),
  remove: (id: string): Promise<void> => invoke('downloads_remove', { id }),
  clearFinished: (): Promise<void> => invoke('downloads_clear_finished'),
  defaultDirectory: (): Promise<string> => invoke('downloads_default_directory'),
  onChanged: (callback: (items: DownloadInfo[]) => void): (() => void) =>
    subscribe('downloads:changed', callback)
}

export type DownloadsApi = typeof downloadsApi
