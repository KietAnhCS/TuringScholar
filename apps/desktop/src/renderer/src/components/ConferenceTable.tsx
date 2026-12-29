import { useEffect, useState, type JSX } from 'react'
import { listConferences, type ConferenceDto } from '../lib/searchApi'
import { daysLeft, matches } from '../lib/conferences'
import { searchHelp } from '../lib/server'
import { useTabStore } from '../store/tabStore'
import RankBadge from './RankBadge'

const RANKS = ['', 'A*', 'A', 'B', 'C']
const dayOf = (iso: string): string => iso.split('-').reverse().join('/')

const chip = (on: boolean): string =>
  'press rounded-full border px-3 py-1 text-[12px] ' +
  (on ? 'border-brand bg-brand text-surface' : 'border-line text-muted hover:bg-raised')

/** Hội nghị nhóm theo dõi, hạn nộp gần nhất đứng trước. */
function ConferenceTable({ query }: { query: string }): JSX.Element {
  const newTab = useTabStore((state) => state.newTab)
  const [all, setAll] = useState<ConferenceDto[]>()
  const [error, setError] = useState('')
  const [rank, setRank] = useState('')
  const [open, setOpen] = useState(true)
  // Câu đang tìm thường là một chủ đề, không phải tên hội nghị: chỉ lọc theo nó khi có cái khớp.
  const [typed, setTyped] = useState<string>()

  useEffect(() => {
    let cancelled = false
    listConferences()
      .then((list) => !cancelled && setAll(list))
      .catch(() => !cancelled && setError(searchHelp()))
    return () => {
      cancelled = true
    }
  }, [])

  const text = typed ?? (all?.some((c) => matches(c, query)) ? query : '')
  const shown = (all ?? []).filter(
    (c) => matches(c, text) && (!rank || c.rank === rank) && (!open || (daysLeft(c.deadline) ?? -1) >= 0)
  )

  return (
    <div className="flex flex-col gap-3">
      <input
        type="search"
        value={text}
        onChange={(event) => setTyped(event.target.value)}
        placeholder="Tên, tên viết tắt hoặc nơi tổ chức: SIGIR, Hà Nội…"
        aria-label="Tìm hội nghị"
        className="rounded-xl border border-line bg-surface px-3 py-2 text-[13px] text-ink
                   focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50"
      />
      <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Lọc hội nghị">
        {RANKS.map((value) => (
          <button key={value} onClick={() => setRank(value)} aria-pressed={rank === value} className={chip(rank === value)}>
            {value || 'Mọi hạng'}
          </button>
        ))}
        <button onClick={() => setOpen(!open)} aria-pressed={open} className={'ml-auto ' + chip(open)}>
          Còn hạn nộp
        </button>
      </div>

      {error && <p className="text-sm text-danger">{error}</p>}
      {!all && !error && <p className="text-[13px] text-muted">Đang lấy danh sách hội nghị…</p>}
      {all && <p className="text-[12px] text-faint">{shown.length} hội nghị</p>}

      <ul className="flex flex-col divide-y divide-line">
        {shown.map((c) => {
          const left = daysLeft(c.deadline)
          return (
            <li key={`${c.link}|${c.year}`} className="flex gap-4 py-3">
              <div className="w-28 shrink-0 text-[12px]">
                <p className="font-semibold text-ink">{c.deadline ? dayOf(c.deadline) : 'Chưa có hạn'}</p>
                {left !== null && (
                  <p className={left < 0 ? 'text-faint' : left <= 14 ? 'font-semibold text-danger' : 'text-muted'}>
                    {left < 0 ? 'đã hết hạn' : left === 0 ? 'hết hạn hôm nay' : `còn ${left} ngày`}
                  </p>
                )}
                {c.checkDeadline && <p className="text-warn">cần kiểm tra lại</p>}
              </div>
              <div className="min-w-0 flex-1">
                <button
                  onClick={() => void newTab(c.link)}
                  className="block text-left text-[15px] leading-snug text-link hover:underline"
                >
                  {c.rank && (
                    <span className="mr-2 align-middle">
                      <RankBadge rank={c.rank} by="danh sách hội nghị" />
                    </span>
                  )}
                  {c.name}
                </button>
                <p className="selectable break-all text-[12px] text-faint">{c.link}</p>
                <p className="mt-0.5 text-[13px] text-muted">
                  {[c.place, c.dates, c.coreRank && c.coreRank !== c.rank ? `CORE xếp ${c.coreRank}` : '']
                    .filter(Boolean)
                    .join(' · ')}
                </p>
              </div>
            </li>
          )
        })}
      </ul>
    </div>
  )
}

export default ConferenceTable
