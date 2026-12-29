import { Fragment, useState, type JSX, type ReactNode } from 'react'
import type { Citation } from '../../lib/citations'
import CitationCard from './CitationCard'

/** Phần Markdown mà mô hình hay dùng: tiêu đề, danh sách, đậm, code. Dựng bằng React, không chèn HTML. */
function Markdown({ text, citations = [] }: { text: string; citations?: Citation[] }): JSX.Element {
  const [open, setOpen] = useState<number | null>(null)
  const blocks: JSX.Element[] = []
  let marks = 0
  let shown = false

  /** Dấu [n] thứ k ứng với nguồn thứ k; chữ [n] không có nguồn thì để nguyên. */
  const cite = (mark: string, key: number): ReactNode => {
    const citation = citations[marks]
    if (!citation || mark !== `[${citation.source}]`) return <Fragment key={key}>{mark}</Fragment>
    const index = marks++
    return (
      <button
        key={key}
        onClick={() => setOpen(open === index ? null : index)}
        aria-expanded={open === index}
        aria-label={`Xem nguồn ${citation.source}: ${citation.title}`}
        title={citation.title}
        className={
          'mx-0.5 inline-flex h-6 min-w-6 items-center justify-center rounded-md px-1.5 align-middle text-[12px] ' +
          'font-semibold tabular-nums transition-colors focus-visible:outline-none focus-visible:ring-2 ' +
          'focus-visible:ring-brand ' +
          (open === index ? 'bg-brand text-surface' : 'bg-brand-soft text-brand-strong hover:bg-raised')
        }
      >
        {citation.source}
      </button>
    )
  }
  const inline = (part: string): ReactNode => inlineWith(part, cite)
  /** Đoạn gốc hiện ngay dưới đoạn văn có dấu vừa bấm. */
  const addCard = (): void => {
    if (shown || open === null || open >= marks) return
    shown = true
    blocks.push(
      <CitationCard key="citation" citation={citations[open]} onClose={() => setOpen(null)} />
    )
  }

  const lines = text.split('\n')
  for (let i = 0; i < lines.length; ) {
    const line = lines[i]
    if (line.trimStart().startsWith('```')) {
      const code: string[] = []
      for (i++; i < lines.length && !lines[i].trimStart().startsWith('```'); i++) code.push(lines[i])
      i++
      blocks.push(
        <pre
          key={i}
          className="overflow-x-auto rounded-xl border border-line bg-raised p-3.5 font-mono text-[13.5px] leading-relaxed"
        >
          <code>{code.join('\n')}</code>
        </pre>
      )
      continue
    }
    const marker = /^\s*(?:[-*•]|(\d+)[.)])\s+/.exec(line)
    if (marker) {
      const start = marker[1] ? Number(marker[1]) : undefined
      const pattern = start === undefined ? /^\s*[-*•]\s+/ : /^\s*\d+[.)]\s+/
      const items: string[] = []
      for (; i < lines.length && pattern.test(lines[i]); i++) items.push(lines[i].replace(pattern, ''))
      const children = items.map((item, n) => <li key={n}>{inline(item)}</li>)
      blocks.push(
        start === undefined ? (
          <ul key={i} className="list-disc space-y-1 pl-6">{children}</ul>
        ) : (
          <ol key={i} start={start} className="list-decimal space-y-1 pl-6">{children}</ol>
        )
      )
      addCard()
      continue
    }
    const heading = /^#{1,6}\s+(.*)/.exec(line)
    if (heading) blocks.push(<p key={i} className="pt-1 font-semibold">{inline(heading[1])}</p>)
    else if (line.trim()) blocks.push(<p key={i}>{inline(line)}</p>)
    addCard()
    i++
  }
  return <div className="selectable space-y-3 break-words text-[16px] leading-[1.7] text-ink">{blocks}</div>
}

function inlineWith(text: string, cite: (mark: string, key: number) => ReactNode): ReactNode {
  return text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[\d+\])/g).map((part, i) => {
    if (part.startsWith('**') && part.length > 4) return <strong key={i}>{part.slice(2, -2)}</strong>
    if (part.startsWith('`') && part.length > 2) {
      return (
        <code key={i} className="rounded bg-raised px-1.5 py-0.5 font-mono text-[0.88em]">
          {part.slice(1, -1)}
        </code>
      )
    }
    if (/^\[\d+\]$/.test(part)) return cite(part, i)
    return <Fragment key={i}>{part}</Fragment>
  })
}

export default Markdown
