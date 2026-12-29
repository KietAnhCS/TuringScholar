/** Đoạn gốc trong bài báo làm chứng cho một câu trả lời; mỗi dấu [n] trong câu trả lời có một mục, cùng thứ tự. */
export interface Citation {
  /** Số n hiện trong câu trả lời, trùng số trong danh sách trang web. */
  source: number
  title: string
  url: string
  /** dd/mm/yyyy, rỗng khi bài không ghi. */
  date: string
  /** Có hai dòng khi câu trả lời ghép từ hai chỗ trong bài. */
  quote: string
  /** Tên và số trong đoạn gốc khớp với câu trả lời. */
  terms: string[]
}

/** Bỏ dấu nguồn để đọc thành tiếng. */
export const withoutMarks = (text: string): string => text.replace(/\s*\[\d+\]/g, '')

/** Liên kết mở bài báo, cuộn tới đúng đoạn và tô sáng nó (text fragment của Chromium). */
export function linkToQuote({ url, quote }: Citation): string {
  const words = quote.split('\n')[0].trim().split(/\s+/)
  // Dấu "-" có nghĩa riêng trong text fragment mà encodeURIComponent không đổi.
  const encode = (part: string[]): string => encodeURIComponent(part.join(' ')).replace(/-/g, '%2D')
  const text =
    words.length <= 12 ? encode(words) : `${encode(words.slice(0, 6))},${encode(words.slice(-6))}`
  return `${url}${url.includes('#') ? '' : '#'}:~:text=${text}`
}

const wordsOf = (text: string): string[] =>
  text.normalize('NFC').toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? []

const shared = (text: string, about: string): number => {
  const have = new Set(wordsOf(text))
  return new Set(wordsOf(about).filter((word) => have.has(word))).size
}

/** Đoạn gốc hợp nhất với điều người dùng muốn xem; không nói rõ thì lấy đoạn đầu. */
export function pickCitation(citations: Citation[], about: string): Citation | undefined {
  return [...citations].sort((a, b) => shared(b.quote, about) - shared(a.quote, about))[0]
}

/**
 * Những chuỗi để tìm trên trang, từ rõ nhất tới ngắn nhất: cả câu, vài chữ quanh con số, rồi riêng con số.
 * Trang thật có thể ngắt dòng hoặc sửa chữ khác bản đã đọc, nên cần nhiều nấc.
 */
export function phrases({ quote, terms }: Citation, about: string): string[] {
  const lines = quote
    .split('\n')
    .map((line) => line.trim().replace(/\s+/g, ' '))
    .filter(Boolean)
    .sort((a, b) => shared(b, about) - shared(a, about))
  const keys = [...terms].filter(Boolean).sort((a, b) => Number(/\d/.test(b)) - Number(/\d/.test(a)))
  // Hết cách với câu này mới sang câu sau: hỏi vàng miếng thì không được tô câu vàng nhẫn.
  const tries = lines.flatMap((line) => {
    const words = line.split(' ')
    const near = keys.flatMap((key) => {
      const at = words.findIndex((word) => word.includes(key.split(' ')[0]))
      return at < 0 ? [] : [words.slice(Math.max(0, at - 3), at + 4).join(' ')]
    })
    return [line, ...near]
  })
  return [...new Set([...tries, ...keys.filter((key) => /\d/.test(key) && key.length > 1)])]
}

/** Cắt đoạn gốc thành các mẩu; `hit` là mẩu cần tô đậm. */
export function highlight(quote: string, terms: string[]): { text: string; hit: boolean }[] {
  const escaped = [...terms]
    .filter(Boolean)
    .sort((a, b) => b.length - a.length)
    .map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
  if (escaped.length === 0) return [{ text: quote, hit: false }]
  // Không tô "20" nằm trong "2026".
  const pattern = new RegExp(`(?<![\\p{L}\\d])(${escaped.join('|')})(?![\\p{L}\\d])`, 'gu')
  return quote
    .split(pattern)
    .map((text, i) => ({ text, hit: i % 2 === 1 }))
    .filter((part) => part.text)
}
