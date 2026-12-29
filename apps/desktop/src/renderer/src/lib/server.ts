import { useSettingsStore } from '../store/settingsStore'

/**
 * Nơi chạy máy tìm kiếm và trợ lý AI. Để trống trong Cài đặt: chạy trên chính máy này (start.bat).
 * Có địa chỉ: cả hai nằm sau một cổng của máy chủ đó, mỗi lần gọi kèm mã truy cập (services/assistant/Caddyfile).
 */
export interface Server {
  search: string
  assistant: string
  headers: Record<string, string>
}

const ON_THIS_PC: Server = {
  search: 'http://localhost:8080',
  assistant: 'http://127.0.0.1:8090',
  headers: {}
}

/** Địa chỉ gốc đã chuẩn hoá; `null` khi không dùng được. Http trần sẽ lộ mã và giọng nói nên chỉ cho máy này. */
export function serverOrigin(text: string): string | null {
  const typed = text.trim()
  try {
    const url = new URL(/^[a-z][a-z\d+.-]*:\/\//i.test(typed) ? typed : `https://${typed}`)
    const local = url.hostname === 'localhost' || url.hostname === '127.0.0.1'
    return url.protocol === 'https:' || (url.protocol === 'http:' && local) ? url.origin : null
  } catch {
    return null
  }
}

export function currentServer(): Server {
  const { mayChu, maTruyCap } = useSettingsStore.getState().tuyChon
  const origin = mayChu.trim() && serverOrigin(mayChu)
  // Mã có chữ ngoài ASCII sẽ làm fetch ném lỗi khó hiểu; bỏ đi thì máy chủ trả 403 và người dùng thấy lý do.
  const key = maTruyCap.trim().replace(/[^\x21-\x7e]/g, '')
  return origin
    ? { search: origin, assistant: origin, headers: { 'X-Assistant-Key': key } }
    : ON_THIS_PC
}

export const WRONG_KEY = 'Mã truy cập máy chủ chưa đúng. Vào Cài đặt → Máy chủ để nhập lại.'

/** Nói cho người dùng biết phải kiểm tra gì khi không gọi được máy tìm kiếm. */
export function searchHelp(): string {
  const { search } = currentServer()
  return search === ON_THIS_PC.search
    ? 'Không thể kết nối tới máy tìm kiếm trên máy này. Hãy chạy start.bat, hoặc nhập địa chỉ máy chủ trong Cài đặt.'
    : `Không thể kết nối tới máy chủ ${new URL(search).host}. Hãy kiểm tra mạng, địa chỉ và mã truy cập trong Cài đặt.`
}
