import { invoke } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'

export { invoke }

/** Lệnh "gửi rồi quên" (ipcRenderer.send cũ). */
export function send(command: string, args?: Record<string, unknown>): void {
  void invoke(command, args).catch((error: unknown) => console.error(`[ipc] ${command}:`, error))
}

// Các lần đăng ký nghe đang chờ phía Rust xác nhận.
const pending = new Set<Promise<unknown>>()

/**
 * Đọc ảnh chụp trạng thái. `ipcRenderer.on` đăng ký ngay còn `listen` của Tauri thì
 * bất đồng bộ: chờ đăng ký xong rồi mới đọc để không lọt thay đổi ở giữa.
 */
export function read<T>(command: string): Promise<T> {
  if (pending.size === 0) return invoke<T>(command)
  return Promise.allSettled([...pending]).then(() => invoke<T>(command))
}

/** Nghe sự kiện gửi riêng cho webview này; trả về hàm huỷ ĐỒNG BỘ như Electron. */
export function subscribe<T>(event: string, callback: (payload: T) => void): () => void {
  let disposed = false
  const unlisten = getCurrentWebview().listen<T>(event, (message) => {
    if (!disposed) callback(message.payload)
  })
  pending.add(unlisten)
  unlisten
    .catch((error: unknown) => console.error(`[ipc] listen ${event}:`, error))
    .finally(() => pending.delete(unlisten))
  return () => {
    if (disposed) return
    disposed = true
    void unlisten.then((stop) => stop()).catch(() => undefined)
  }
}
