import type { ConferenceDto } from './searchApi'

/** Số ngày từ hôm nay tới hạn nộp; âm là đã qua, null là chưa có hạn. */
export function daysLeft(deadline: string | undefined, today = new Date()): number | null {
  if (!deadline) return null
  const [year, month, day] = deadline.split('-').map(Number)
  const from = Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())
  return Math.round((Date.UTC(year, month - 1, day) - from) / 86_400_000)
}

/** Mọi chữ đã gõ đều nằm trong tên, tên viết tắt hoặc nơi tổ chức. */
export function matches(conference: ConferenceDto, text: string): boolean {
  const have = `${conference.name} ${conference.acronym ?? ''} ${conference.place ?? ''}`.toLowerCase()
  return text
    .toLowerCase()
    .split(/\s+/)
    .every((word) => have.includes(word))
}
