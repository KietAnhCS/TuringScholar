import { describe, expect, it } from 'vitest'
import { citationOf } from './citation'

const paper = {
  title: 'Active Retrieval Augmented Generation.',
  url: 'https://doi.org/10.18653/v1/2023.emnlp-main.495',
  snippet: '',
  score: 0,
  pageRankScore: 0,
  crawledAt: '',
  publishedAt: '2023-12-01T00:00:00Z',
  info: { kind: 'paper' as const, authors: ['Z. Jiang', 'F. Xu'], venue: 'EMNLP' }
}

describe('citationOf', () => {
  it('writes authors, year, title, venue and link', () => {
    expect(citationOf(paper)).toBe(
      'Z. Jiang, F. Xu (2023). Active Retrieval Augmented Generation. EMNLP. https://doi.org/10.18653/v1/2023.emnlp-main.495'
    )
  })
  it('leaves out what is unknown', () => {
    expect(citationOf({ ...paper, info: undefined, publishedAt: undefined })).toBe(
      'Active Retrieval Augmented Generation. https://doi.org/10.18653/v1/2023.emnlp-main.495'
    )
  })
})
