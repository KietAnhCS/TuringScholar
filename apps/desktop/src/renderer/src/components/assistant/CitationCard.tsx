import type { JSX } from 'react'
import { highlight, linkToQuote, type Citation } from '../../lib/citations'
import { hostOf } from '../../lib/site'
import { useTabStore } from '../../store/tabStore'
import { CloseIcon, ExternalLinkIcon } from '../icons'

/** Đoạn gốc của bài báo, hiện ngay dưới câu trả lời khi bấm vào [n]. */
function CitationCard({ citation, onClose }: { citation: Citation; onClose: () => void }): JSX.Element {
  const newTab = useTabStore((s) => s.newTab)
  return (
    <section
      aria-label={`Nguồn ${citation.source}`}
      className="rounded-2xl border border-line bg-surface p-4 text-[14px] leading-relaxed"
    >
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <p className="font-medium text-ink">
            [{citation.source}] {citation.title}
          </p>
          <p className="mt-0.5 text-[13px] text-muted">
            {hostOf(citation.url)} ·{' '}
            {citation.date ? `Đăng ngày ${citation.date}` : 'Trang không ghi ngày đăng'}
          </p>
        </div>
        <button onClick={onClose} className="icon-btn" aria-label="Đóng nguồn" title="Đóng">
          <CloseIcon className="h-4 w-4" />
        </button>
      </div>
      <blockquote className="selectable mt-3 whitespace-pre-line border-l-2 border-brand pl-3 text-ink">
        {highlight(citation.quote, citation.terms).map((part, i) =>
          part.hit ? (
            <mark key={i} className="rounded bg-brand-soft px-0.5 font-semibold text-brand-strong">
              {part.text}
            </mark>
          ) : (
            part.text
          )
        )}
      </blockquote>
      <button
        onClick={() => void newTab(linkToQuote(citation))}
        className="press mt-3 flex h-9 items-center gap-2 rounded-full border border-line px-3.5 text-[13px]
                   font-medium text-ink transition-colors hover:bg-raised focus-visible:outline-none
                   focus-visible:ring-2 focus-visible:ring-brand"
      >
        <ExternalLinkIcon className="h-4 w-4" />
        Mở bài báo tại đoạn này
      </button>
    </section>
  )
}

export default CitationCard
