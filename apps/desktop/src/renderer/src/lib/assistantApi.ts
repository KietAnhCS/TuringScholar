import type { Citation } from './citations'
import type { SearchFilters, SearchResultDto } from './searchApi'
import { currentServer, WRONG_KEY } from './server'
import type { SessionState } from './sessionState'

export interface Voice {
  id: string
  label: string
}

/** Danh sách giọng VieNeu-TTS: rỗng khi không nạp được TTS, `null` khi trợ lý chưa chạy. */
export async function listVoices(): Promise<Voice[] | null> {
  try {
    const { assistant, headers } = currentServer()
    const response = await fetch(`${assistant}/voices`, {
      headers,
      signal: AbortSignal.timeout(5_000)
    })
    if (!response.ok) return null
    return ((await response.json()) as { voices?: Voice[] }).voices ?? []
  } catch {
    return null
  }
}

export type AssistantInput = { text: string } | { audio: string }

/** Các bước máy chủ báo về; `listening`, `reading` và `acting` do giao diện tự thêm. */
export type Stage =
  | 'listening'
  | 'transcribing'
  | 'thinking'
  | 'searching'
  | 'reading'
  | 'writing'
  | 'speaking'
  | 'acting'

export type AssistantEvent =
  | { type: 'stage'; stage: Stage; query?: string }
  | { type: 'transcript'; transcript: string }
  | { type: 'results'; query: string; results: SearchResultDto[]; filters?: SearchFilters }
  /** Một mẩu chữ của câu trả lời đang viết; `reply` ở cuối là bản đầy đủ. */
  | { type: 'delta'; text: string }
  /** Đoạn gốc cho các dấu [n] của mẩu chữ tới ngay sau đó. */
  | { type: 'cite'; citations: Citation[] }
  /** `say`: câu báo, chỉ được dùng SAU khi lệnh đã làm xong thật. */
  | { type: 'action'; name: string; args: Record<string, unknown>; say?: string }
  /** `then`: lệnh làm tiếp sau khi đã trả lời, ví dụ mở nguồn và tô sáng. */
  | {
      type: 'reply'
      reply: string
      asking: boolean
      then?: { name: string; args: Record<string, unknown> }
    }
  | { type: 'audio'; audio: string }
  | { type: 'error'; error: string }

export interface AskOptions {
  history?: { role: string; content: string }[]
  speak?: boolean
  voice?: string
  /** `transcribe`: chỉ chép lời; `speak`: chỉ đọc to `text`. Cả hai không gọi AI. */
  mode?: 'transcribe' | 'speak'
  /** Trang web đang mở, để trợ lý hiểu "trang này". */
  tab?: { title: string; url: string } | null
  /** Các bài đã nhắc, để trợ lý hiểu "bài đó", "cái thứ hai". */
  state?: SessionState
  /** Nội dung trang để trả lời câu hỏi về nó. */
  page?: { title: string; url: string; text: string }
  /** Ẩn danh hoặc đã tắt lưu lịch sử: trợ lý không ghi nhật ký. */
  private?: boolean
}

/** Gửi một lượt hỏi và gọi `onEvent` cho từng bước. Ném lỗi khi máy chủ báo lỗi. */
export async function askAssistant(
  input: AssistantInput,
  options: AskOptions,
  onEvent: (event: AssistantEvent) => void,
  signal: AbortSignal
): Promise<void> {
  const server = currentServer()
  let response: Response
  try {
    response = await fetch(`${server.assistant}/chat/stream`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', ...server.headers },
      body: JSON.stringify({ ...input, ...options }),
      signal: AbortSignal.any([signal, AbortSignal.timeout(180_000)])
    })
  } catch (error) {
    if (signal.aborted) throw error
    throw new Error('Trợ lý AI chưa sẵn sàng. Nếu vừa mở ứng dụng, chờ 1–2 phút rồi thử lại.')
  }
  if (response.status === 403) throw new Error(WRONG_KEY)
  if (!response.ok || !response.body) {
    const body = (await response.json().catch(() => ({}))) as { error?: string }
    throw new Error(body.error ?? `${response.status} ${response.statusText}`)
  }
  for await (const line of readLines(response.body)) {
    const event = JSON.parse(line) as AssistantEvent
    if (event.type === 'error') throw new Error(event.error)
    onEvent(event)
  }
}

export async function* readLines(body: ReadableStream<Uint8Array>): AsyncGenerator<string> {
  const reader = body.getReader()
  const decoder = new TextDecoder()
  let buffer = ''
  for (;;) {
    const { done, value } = await reader.read()
    buffer += decoder.decode(value, { stream: !done })
    const lines = buffer.split('\n')
    buffer = lines.pop() ?? ''
    for (const line of lines) if (line.trim()) yield line
    if (done) break
  }
  if (buffer.trim()) yield buffer
}
