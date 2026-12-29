import { useEffect, useRef, useState, type JSX, type ReactNode } from 'react'
import { search, type SearchFilters, type SearchResponseDto } from '../lib/searchApi'
import { pageNumbers, toTable } from '../lib/scholar'
import { searchHelp } from '../lib/server'
import ScholarResult from './ScholarResult'
import { AlertIcon, ChevronLeftIcon, ChevronRightIcon } from './icons'

const PAGE_SIZE = 10
const RANKS = ['A*', 'Q1', 'A', 'Q2', 'B', 'Q3']

const focus = 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50'

function Choice({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }): JSX.Element {
  return (
    <button
      onClick={onClick}
      aria-pressed={on}
      className={`rounded text-left text-[13px] ${focus} ` + (on ? 'font-semibold text-brand' : 'text-muted hover:text-ink')}
    >
      {children}
    </button>
  )
}

const Group = ({ label, children }: { label: string; children: ReactNode }): JSX.Element => (
  <div role="group" aria-label={label} className="flex flex-col items-start gap-1.5">
    {children}
  </div>
)

/**
 * Trang kết quả bố cục như Google Scholar: cột lọc bên trái, danh sách mười bài một trang, số trang ở cuối.
 * Dùng chung cho trang tìm kiếm và câu trả lời của trợ lý.
 */
function ScholarResults({
  query,
  filters,
  onFilters,
  onOpen,
  onOpenPdf,
  onLoading,
  showScores = false
}: {
  query: string
  filters: SearchFilters
  onFilters: (changed: Partial<SearchFilters>) => void
  onOpen: (url: string) => void
  onOpenPdf: (url: string) => void
  onLoading?: (loading: boolean) => void
  showScores?: boolean
}): JSX.Element {
  const [page, setPage] = useState(1)
  const [outcome, setOutcome] = useState<{ key: string; response?: SearchResponseDto; error?: string }>()
  const [copied, setCopied] = useState(false)
  const top = useRef<HTMLDivElement>(null)

  const filterKey = JSON.stringify(filters)
  const key = `${page}|${filterKey}|${query}`
  const loading = outcome?.key !== key
  const response = outcome?.response
  const error = loading ? undefined : outcome?.error
  const totalPages = response ? Math.max(1, Math.ceil(response.totalResults / PAGE_SIZE)) : 1
  const year = new Date().getFullYear()

  // Đổi bộ lọc hay câu tìm thì quay về trang đầu, ngay trong lần vẽ này để không gọi thừa một lần.
  const [shownFor, setShownFor] = useState(`${filterKey}|${query}`)
  if (shownFor !== `${filterKey}|${query}`) {
    setShownFor(`${filterKey}|${query}`)
    setPage(1)
  }

  useEffect(() => {
    let cancelled = false
    search(query, page, PAGE_SIZE, JSON.parse(filterKey))
      .then((found) => !cancelled && setOutcome({ key, response: found }))
      .catch(() => !cancelled && setOutcome({ key, error: searchHelp() }))
    return () => {
      cancelled = true
    }
  }, [query, page, key, filterKey])

  useEffect(() => onLoading?.(loading), [loading, onLoading])

  function goTo(next: number): void {
    setPage(next)
    top.current?.scrollIntoView({ block: 'start' })
  }

  async function copyTable(): Promise<void> {
    const all = await search(query, 1, 100, filters)
    await navigator.clipboard.writeText(toTable(all.results))
    setCopied(true)
    setTimeout(() => setCopied(false), 3000)
  }

  return (
    <div ref={top} className="flex scroll-mt-40 flex-col gap-5 md:flex-row md:gap-8">
      <aside aria-label="Bộ lọc" className="flex shrink-0 flex-row flex-wrap gap-x-8 gap-y-4 md:w-36 md:flex-col">
        <Group label="Sắp xếp">
          {(
            [
              ['rank', 'Theo hạng'],
              ['relevance', 'Theo độ liên quan'],
              ['citations', 'Theo trích dẫn'],
              ['date', 'Theo ngày']
            ] as const
          ).map(([sort, label]) => (
            <Choice key={sort} on={(filters.sort ?? 'relevance') === sort} onClick={() => onFilters({ sort })}>
              {label}
            </Choice>
          ))}
        </Group>
        <Group label="Thời gian">
          <Choice on={!filters.yearFrom} onClick={() => onFilters({ yearFrom: undefined })}>
            Mọi lúc
          </Choice>
          {[year, year - 1, year - 4].map((from) => (
            <Choice key={from} on={filters.yearFrom === from} onClick={() => onFilters({ yearFrom: from })}>
              Từ {from}
            </Choice>
          ))}
          <form
            onSubmit={(event) => {
              event.preventDefault()
              const from = Number(new FormData(event.currentTarget).get('from'))
              onFilters({ yearFrom: from >= 1900 ? from : undefined })
            }}
          >
            <input
              name="from"
              inputMode="numeric"
              maxLength={4}
              placeholder="Từ năm…"
              aria-label="Từ năm tuỳ chọn"
              className={`w-24 rounded border border-line bg-surface px-2 py-0.5 text-[12px] text-ink ${focus}`}
            />
          </form>
        </Group>
        <Group label="Hạng">
          <Choice on={!filters.rank && !filters.minTier} onClick={() => onFilters({ rank: undefined, minTier: undefined })}>
            Mọi hạng
          </Choice>
          {RANKS.map((rank) => (
            <Choice key={rank} on={filters.rank === rank} onClick={() => onFilters({ rank, minTier: undefined })}>
              Chỉ {rank}
            </Choice>
          ))}
        </Group>
        <Group label="Khác">
          <label className="flex items-center gap-1.5 text-[13px] text-muted">
            <input
              type="checkbox"
              checked={filters.pdf ?? false}
              onChange={(event) => onFilters({ pdf: event.target.checked || undefined })}
            />
            Chỉ bài có PDF
          </label>
          <Choice on={false} onClick={() => void copyTable()}>
            {copied ? 'Đã chép, dán vào Excel' : 'Chép bảng cho Excel'}
          </Choice>
        </Group>
      </aside>

      <div className="min-w-0 flex-1">
        <p role="status" className="mb-3 text-[12px] text-muted">
          {response
            ? `Khoảng ${response.totalResults.toLocaleString('vi-VN')} kết quả (${(response.timeTakenMs / 1000)
                .toFixed(2)
                .replace('.', ',')} giây)`
            : 'Đang tìm kiếm…'}
        </p>
        {error && (
          <p className="flex items-start gap-2 text-sm text-danger">
            <AlertIcon className="mt-0.5 h-5 w-5 shrink-0" />
            {error}
          </p>
        )}
        {response && response.droppedTerms.length > 0 && (
          <p className="mb-3 text-[13px] text-warn">
            Không có kết quả chứa đủ mọi từ khoá. Đã bỏ qua:{' '}
            {response.droppedTerms.map((term) => term.replace(/_/g, ' ')).join(', ')}
          </p>
        )}
        <ol className={'flex flex-col gap-5 ' + (loading && response ? 'opacity-50' : '')}>
          {response?.results.map((result) => (
            <ScholarResult
              key={result.url}
              result={result}
              onOpen={onOpen}
              onOpenPdf={onOpenPdf}
              scores={
                showScores && (
                  <p className="mt-1 font-mono text-[11px] text-faint">
                    score {result.score.toFixed(4)} · pageRank {result.pageRankScore.toFixed(6)}
                  </p>
                )
              }
            />
          ))}
        </ol>
        {response && response.results.length === 0 && !loading && (
          <p className="py-10 text-[14px] text-muted">Không tìm thấy kết quả nào. Thử bỏ bớt bộ lọc.</p>
        )}
        {response && totalPages > 1 && (
          <nav aria-label="Phân trang" className="mt-8 flex flex-wrap items-center justify-center gap-1 text-[13px]">
            <button
              disabled={page <= 1}
              onClick={() => goTo(page - 1)}
              className={`flex items-center gap-1 rounded px-2 py-1 text-link disabled:opacity-40 ${focus}`}
            >
              <ChevronLeftIcon className="h-4 w-4" />
              Trước
            </button>
            {pageNumbers(page, totalPages).map((number) => (
              <button
                key={number}
                onClick={() => goTo(number)}
                aria-current={number === page ? 'page' : undefined}
                className={`h-7 min-w-7 rounded px-1.5 ${focus} ` + (number === page ? 'bg-brand text-surface' : 'text-link hover:underline')}
              >
                {number}
              </button>
            ))}
            <button
              disabled={page >= totalPages}
              onClick={() => goTo(page + 1)}
              className={`flex items-center gap-1 rounded px-2 py-1 text-link disabled:opacity-40 ${focus}`}
            >
              Tiếp
              <ChevronRightIcon className="h-4 w-4" />
            </button>
          </nav>
        )}
      </div>
    </div>
  )
}

export default ScholarResults
