import { expect, it } from 'vitest'
import { highlight, linkToQuote, withoutMarks, type Citation, phrases } from './citations'

const citation: Citation = {
  source: 1, title: 't', url: 'https://a.vn/bai', date: '', quote: 'Giá 20-30 triệu, tăng', terms: []
}

it('links to the passage, escaping what a text fragment reserves', () => {
  expect(linkToQuote(citation)).toBe(
    `https://a.vn/bai#:~:text=${encodeURIComponent('Giá 20')}%2D${encodeURIComponent('30 triệu, tăng')}`
  )
  const long = linkToQuote({ ...citation, url: 'https://a.vn/#x', quote: 'a b c d e f g h i j k l m n' })
  expect(long).toBe('https://a.vn/#x:~:text=a%20b%20c%20d%20e%20f,i%20j%20k%20l%20m%20n')
})

it('highlights whole names and numbers only', () => {
  expect(highlight('Năm 2026 có 20 người ở Huế.', ['20', 'Huế'])).toEqual([
    { text: 'Năm 2026 có ', hit: false },
    { text: '20', hit: true },
    { text: ' người ở ', hit: false },
    { text: 'Huế', hit: true },
    { text: '.', hit: false }
  ])
  expect(highlight('abc', [])).toEqual([{ text: 'abc', hit: false }])
})

it('does not read source marks aloud', () => {
  expect(withoutMarks('Có 5 người. [1] [2] Hết. [1]')).toBe('Có 5 người. Hết.')
})

it('tries everything for the sentence asked about before the next one', () => {
  const quote = 'VOV.VN - Vàng miếng bán ra 135,5 triệu đồng.\nVàng nhẫn bán ra 135,3 triệu đồng.'
  const cite = { source: 1, title: '', url: '', date: '', quote, terms: ['SJC', '135,5', '135,3'] }
  expect(phrases(cite, '')[1]).toBe('miếng bán ra 135,5 triệu đồng.')
  expect(phrases(cite, 'vàng nhẫn')[0]).toBe('Vàng nhẫn bán ra 135,3 triệu đồng.')
})
