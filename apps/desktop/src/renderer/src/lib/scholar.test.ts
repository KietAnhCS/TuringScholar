import { describe, expect, it } from 'vitest'
import { pageNumbers, toTable } from './scholar'

const result = {
  title: 'A\tpaper',
  url: 'https://a.org',
  snippet: '',
  score: 0,
  pageRankScore: 0,
  crawledAt: '',
  publishedAt: '2023-05-01',
  info: { kind: 'paper' as const, authors: ['An', 'Bình'], rank: 'Q1', citations: 3 }
}

describe('kết quả kiểu Scholar', () => {
  it('chép ra bảng mỗi bài một dòng, mỗi trường một cột', () => {
    const [head, row] = toTable([result]).split('\n')
    expect(head.split('\t')).toHaveLength(8)
    expect(row.split('\t')).toEqual(['A paper', 'An, Bình', '', '2023', 'Q1', '3', 'https://a.org', ''])
  })

  it('hiện tối đa mười số trang quanh trang đang xem', () => {
    expect(pageNumbers(1, 3)).toEqual([1, 2, 3])
    expect(pageNumbers(1, 40)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
    expect(pageNumbers(20, 40)[0]).toBe(15)
    expect(pageNumbers(40, 40).at(-1)).toBe(40)
  })
})
