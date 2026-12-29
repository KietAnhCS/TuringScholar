import type { JSX } from 'react'

/** A* đứng đầu, rồi Q1, A, Q2, B, Q3, C, Q4: màu đậm dần theo hạng. */
const STYLE: Record<string, string> = {
  'A*': 'border-transparent bg-brand text-surface',
  Q1: 'border-transparent bg-brand text-surface',
  A: 'border-brand/50 bg-brand-soft text-brand',
  Q2: 'border-brand/50 bg-brand-soft text-brand',
  B: 'border-line bg-raised text-ink',
  Q3: 'border-line bg-raised text-ink',
  C: 'border-line bg-raised text-muted',
  Q4: 'border-line bg-raised text-muted'
}

function RankBadge({ rank, by }: { rank: string; by?: string }): JSX.Element {
  return (
    <span
      title={by ? `Hạng ${rank} theo ${by}` : `Hạng ${rank}`}
      className={`inline-flex min-w-7 justify-center rounded-md border px-1.5 py-px text-[11px] font-bold ${STYLE[rank] ?? STYLE.C}`}
    >
      {rank}
    </span>
  )
}

export default RankBadge
