import type { ChatMessage } from '../store/assistantStore'
import type { Citation } from './citations'

export interface PageRef {
  title: string
  url: string
}

/** Những thứ "đó", "cái thứ hai", "cái khác" có thể trỏ tới. */
export interface SessionState {
  /** Bài vừa được nhắc, mới nhất trước. */
  named: PageRef[]
  /** Danh sách của lần tìm gần nhất, kể cả khi rỗng. */
  list: PageRef[]
  /** Địa chỉ các bài đã mở trong cuộc trò chuyện. */
  opened: string[]
  /** Các bài được trích trong câu trả lời gần nhất. */
  cited: (PageRef & { quote: string })[]
}

/** Quá lâu thì "bài đó" không còn rõ là bài nào. */
const NAMED_MS = 30 * 60_000

/** Đoạn gốc của câu trả lời gần nhất có trích nguồn. */
export function lastCitations(messages: ChatMessage[], now: number): Citation[] {
  const answer = [...messages].reverse().find((m) => !m.pending && !m.failed && m.citations?.length)
  return answer && now - (answer.at ?? 0) <= NAMED_MS ? (answer.citations ?? []) : []
}

/** Tính ra từ các tin nhắn, không lưu riêng: xoá hay mở lại cuộc trò chuyện là tự đúng. */
export function sessionState(messages: ChatMessage[], now: number): SessionState {
  const answers = messages.filter((m) => m.role === 'assistant' && !m.pending && !m.failed).reverse()
  const ref = ({ title, url }: PageRef): PageRef => ({ title, url })
  const list = (answers.find((m) => m.results !== undefined)?.results ?? []).map(ref)

  const named: PageRef[] = []
  for (const answer of answers) {
    if (now - (answer.at ?? 0) > NAMED_MS) break
    if (answer.opened) named.push(ref(answer.opened))
    named.push(...(answer.citations ?? []).map(ref))
    // Lệnh như "cuộn xuống" không đổi chuyện đang nói; một câu trả lời thì có.
    if (!answer.acted) {
      if (!answer.citations?.length) named.push(...(answer.results ?? []).slice(0, 1).map(ref))
      break
    }
  }
  return {
    named: named.filter((page, i) => named.findIndex((other) => other.url === page.url) === i),
    list,
    opened: answers.flatMap((m) => (m.opened ? [m.opened.url] : [])),
    cited: lastCitations(messages, now).map((c) => ({ ...ref(c), quote: c.quote.slice(0, 800) }))
  }
}
