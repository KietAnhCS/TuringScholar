import type { SearchResultDto } from './searchApi'

/** Trích dẫn dạng APA rút gọn: Tác giả (năm). Tiêu đề. Nơi đăng. Đường dẫn. */
export function citationOf(result: SearchResultDto): string {
  const authors = result.info?.authors ?? []
  const names = authors.length > 7 ? [...authors.slice(0, 6), '… ' + authors.at(-1)] : authors
  const year = result.publishedAt?.slice(0, 4)
  const title = result.title.replace(/[.\s]+$/, '')
  return [
    [names.join(', '), year && `(${year})`].filter(Boolean).join(' '),
    title,
    result.info?.venue,
    result.url
  ]
    .filter(Boolean)
    .map((part, i, all) => (i < all.length - 1 ? `${part!.replace(/\.$/, '')}.` : part))
    .join(' ')
}
