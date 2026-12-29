import { currentServer } from './server'

const REQUEST_TIMEOUT_MS = 8000

/** What the engine knows about a paper or a conference. */
export interface DocInfo {
  kind: 'paper' | 'event'
  authors?: string[]
  venue?: string
  citations?: number
  pdfUrl?: string
  /** A*, A, B, C (hội nghị) hoặc Q1..Q4 (tạp chí). */
  rank?: string
  rankBy?: string
  score?: number
  scoreName?: string
  /** Chỉ hội nghị: hạn nộp (yyyy-mm-dd), nơi và ngày tổ chức. */
  deadline?: string
  location?: string
  eventDates?: string
}

export type SortOrder = 'relevance' | 'rank' | 'date' | 'citations'

export interface SearchFilters {
  kind?: 'paper' | 'event'
  yearFrom?: number
  /** A* 8, Q1 7, A 6, Q2 5, B 4, Q3 3, C 2, Q4 1. */
  minTier?: number
  /** Đúng một hạng: "Q1" không kèm A*. */
  rank?: string
  pdf?: boolean
  sort?: SortOrder
}

export interface SearchResultDto {
  title: string
  url: string
  snippet: string
  score: number
  pageRankScore: number
  crawledAt: string
  publishedAt?: string
  info?: DocInfo
}

export interface SearchResponseDto {
  query: string
  results: SearchResultDto[]
  totalResults: number
  page: number
  pageSize: number
  timeTakenMs: number
  droppedTerms: string[]
}

export async function getJson<T>(
  path: string,
  params: Record<string, string | number>
): Promise<T> {
  const server = currentServer()
  const url = new URL(path, server.search)
  for (const [key, value] of Object.entries(params)) {
    url.searchParams.set(key, String(value))
  }

  const response = await fetch(url, {
    headers: { Accept: 'application/json', ...server.headers },
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS)
  })

  if (!response.ok) {
    throw new Error(`${response.status} ${response.statusText}`)
  }
  return (await response.json()) as T
}

function normalizeResult(raw: Partial<SearchResultDto>): SearchResultDto {
  return {
    title: raw.title ?? raw.url ?? '',
    url: raw.url ?? '',
    snippet: raw.snippet ?? '',
    score: raw.score ?? 0,
    pageRankScore: raw.pageRankScore ?? 0,
    crawledAt: raw.crawledAt ?? '',
    publishedAt: raw.publishedAt,
    info: raw.info
  }
}

export async function search(
  query: string,
  page = 1,
  pageSize = 10,
  filters: SearchFilters = {}
): Promise<SearchResponseDto> {
  const params: Record<string, string | number> = { q: query, page, size: pageSize }
  // Only what was chosen is sent, so an unfiltered search is the same request as before.
  if (filters.kind) params.kind = filters.kind
  if (filters.yearFrom) params.yearFrom = filters.yearFrom
  if (filters.minTier) params.minTier = filters.minTier
  if (filters.rank) params.rank = filters.rank
  if (filters.pdf) params.pdf = 'true'
  if (filters.sort && filters.sort !== 'relevance') params.sort = filters.sort
  const raw = await getJson<Partial<SearchResponseDto>>('/api/search', params)

  const results = (raw.results ?? []).map(normalizeResult)

  return {
    query: raw.query ?? query,
    results,
    totalResults: raw.totalResults ?? results.length,
    page: raw.page ?? page,
    // Máy chủ trả về `pageSize` ĐÃ ÁP DỤNG, có thể khác giá trị vừa gửi lên:
    // một `size` ngoài khoảng 1..100 bị thay bằng mặc định 20. Vì vậy giá trị
    // của máy chủ mới là giá trị đúng, và `?? pageSize` chỉ còn là lối lùi cho
    // máy chủ đời cũ chưa có trường này.
    pageSize: raw.pageSize ?? pageSize,
    timeTakenMs: raw.timeTakenMs ?? 0,
    droppedTerms: raw.droppedTerms ?? []
  }
}

export async function suggest(query: string, limit = 8): Promise<string[]> {
  const trimmed = query.trim()
  if (!trimmed) {
    return []
  }

  try {
    const raw = await getJson<unknown>('/api/suggest', { q: trimmed, limit })
    const list = Array.isArray(raw) ? raw : ((raw as { suggestions?: unknown })?.suggestions ?? [])
    return Array.isArray(list)
      ? list.filter((item): item is string => typeof item === 'string')
      : []
  } catch {
    return []
  }
}

export interface VenueDto {
  name: string
  acronym?: string
  type: 'journal' | 'conference'
  rank: string
  rankBy: string
  score?: number
  scoreName?: string
}

/** Tra hạng tạp chí và hội nghị; kết quả đã xếp A* trước. */
export async function searchVenues(q: string, rank = '', limit = 50): Promise<{ results: VenueDto[]; totalResults: number }> {
  const raw = await getJson<{ results?: VenueDto[]; totalResults?: number }>('/api/venues', { q, rank, limit })
  return { results: raw.results ?? [], totalResults: raw.totalResults ?? 0 }
}

export interface ConferenceDto {
  name: string
  link: string
  year?: number
  acronym?: string
  rank?: string
  coreRank?: string
  place?: string
  deadline?: string
  dates?: string
  checkDeadline?: boolean
}

/** Hội nghị nhóm theo dõi, hạn nộp gần nhất đứng trước. */
export async function listConferences(): Promise<ConferenceDto[]> {
  const raw = await getJson<{ results?: ConferenceDto[] }>('/api/conferences', {})
  return raw.results ?? []
}
