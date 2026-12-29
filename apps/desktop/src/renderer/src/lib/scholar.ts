import type { SearchResultDto } from './searchApi'

const cell = (value: unknown): string => String(value ?? '').replace(/[\t\r\n]+/g, ' ')

/** Bảng phân cách bằng tab: dán thẳng vào Excel là mỗi trường một cột. */
export function toTable(results: SearchResultDto[]): string {
  const head = ['Tiêu đề', 'Tác giả', 'Nơi đăng', 'Năm', 'Hạng', 'Trích dẫn', 'Link', 'PDF']
  const rows = results.map((r) => [
    r.title,
    r.info?.authors?.join(', '),
    r.info?.venue,
    r.publishedAt?.slice(0, 4),
    r.info?.rank,
    r.info?.citations,
    r.url,
    r.info?.pdfUrl
  ])
  return [head, ...rows].map((row) => row.map(cell).join('\t')).join('\n')
}

/** Các số trang hiện ra: tối đa mười, trang đang xem nằm gần giữa. */
export function pageNumbers(page: number, total: number, shown = 10): number[] {
  const start = Math.max(1, Math.min(page - Math.floor(shown / 2), total - shown + 1))
  return Array.from({ length: Math.min(shown, total) }, (_, i) => start + i)
}
