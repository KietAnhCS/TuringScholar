import { useState, type JSX, type ReactNode } from 'react'
import type { SearchResultDto } from '../lib/searchApi'
import { citationOf } from '../lib/citation'
import { relativeTime } from '../lib/format'
import { hostOf } from '../lib/site'
import { useBookmarkStore } from '../store/bookmarkStore'
import { useSearchViewStore } from '../store/searchViewStore'
import RankBadge from './RankBadge'
import { StarIcon } from './icons'

const actionClass =
  'press flex items-center gap-1 rounded text-[12px] text-muted hover:text-link hover:underline ' +
  'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50'

const linkClass =
  'text-left hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50'

/** Tác giả đầu dòng; danh sách dài thì cắt bớt để dòng nguồn còn chỗ cho nơi đăng và năm. */
const names = (authors: string[]): string =>
  authors.length > 4 ? `${authors.slice(0, 4).join(', ')}…` : authors.join(', ')

/**
 * Một kết quả bố cục như Google Scholar: tiêu đề, dòng tác giả - nơi đăng, năm - trang,
 * đoạn trích, hàng thao tác; link PDF đứng riêng ở cột phải.
 */
function ScholarResult({
  result,
  onOpen,
  onOpenPdf,
  scores
}: {
  result: SearchResultDto
  onOpen: (url: string) => void
  onOpenPdf: (url: string) => void
  scores?: ReactNode
}): JSX.Element {
  const info = result.info
  const paper = info?.kind === 'paper'
  const event = info?.kind === 'event'
  const saved = useBookmarkStore((state) => state.isBookmarked(result.url))
  const toggleBookmark = useBookmarkStore((state) => state.toggleBookmark)
  const runSearch = useSearchViewStore((state) => state.runSearch)
  const [copied, setCopied] = useState(false)

  const host = hostOf(result.url)
  const byline = (
    event
      ? [
          info.deadline && `Hạn nộp ${info.deadline.split('-').reverse().join('/')}`,
          info.location,
          info.eventDates
        ]
      : [
          names(info?.authors ?? []),
          paper
            ? [info.venue, result.publishedAt?.slice(0, 4)].filter(Boolean).join(', ')
            : relativeTime(result.publishedAt ?? result.crawledAt),
          host
        ]
  )
    .filter(Boolean)
    .join(' - ')

  function copy(): void {
    void navigator.clipboard.writeText(citationOf(result)).then(() => {
      setCopied(true)
      setTimeout(() => setCopied(false), 2000)
    })
  }

  return (
    <li className="grid gap-x-6 sm:grid-cols-[minmax(0,1fr)_10.5rem]">
      <div className="min-w-0">
        <h3 className="text-[16px] leading-snug">
          {info?.pdfUrl && <span className="mr-1 text-[11px] font-bold text-muted">[PDF]</span>}
          <a
            href={result.url}
            onClick={(clicked) => {
              clicked.preventDefault()
              onOpen(result.url)
            }}
            className={'text-link ' + linkClass}
          >
            {result.title}
          </a>
        </h3>
        <p className="text-[13px] leading-snug text-success">{byline}</p>
        {/* Đường dẫn hiện đầy đủ, không cần rê chuột mới biết bấm vào sẽ tới đâu. */}
        <p className="selectable truncate text-[11px] text-faint" title={result.url}>
          {result.url}
        </p>
        <p
          className="selectable mt-0.5 line-clamp-3 text-[13px] leading-relaxed text-muted
                     [&_mark]:bg-transparent [&_mark]:font-semibold [&_mark]:text-ink"
          dangerouslySetInnerHTML={{ __html: result.snippet }}
        />
        <div className="mt-1 flex flex-wrap items-center gap-x-4 gap-y-1">
          <button onClick={() => toggleBookmark(result.url, result.title)} aria-pressed={saved} className={actionClass}>
            <StarIcon filled={saved} className="h-3.5 w-3.5" />
            {saved ? 'Đã lưu' : 'Lưu'}
          </button>
          {paper && (
            <button onClick={copy} className={actionClass}>
              <span aria-hidden="true">❞</span>
              {copied ? 'Đã chép' : 'Trích dẫn'}
            </button>
          )}
          {paper && info.citations !== undefined && (
            <span className="text-[12px] text-muted">Trích dẫn {info.citations.toLocaleString('vi-VN')} bài viết</span>
          )}
          {!event && (
            <button onClick={() => runSearch(result.title)} className={actionClass}>
              Bài viết có liên quan
            </button>
          )}
          {info?.rank && <RankBadge rank={info.rank} by={info.rankBy} />}
          {info?.score !== undefined && (
            <span className="text-[12px] text-muted" title={info.rankBy ?? info.scoreName}>
              {info.scoreName}: {info.score.toLocaleString('vi-VN', { maximumFractionDigits: 2 })}
            </span>
          )}
        </div>
        {scores}
      </div>

      {info?.pdfUrl && (
        <div className="order-first min-w-0 sm:order-none">
          <button
            onClick={() => onOpenPdf(info.pdfUrl!)}
            title={info.pdfUrl}
            className={'block max-w-full truncate text-[13px] font-semibold text-link ' + linkClass}
          >
            [PDF] {hostOf(info.pdfUrl)}
          </button>
        </div>
      )}
    </li>
  )
}

export default ScholarResult
