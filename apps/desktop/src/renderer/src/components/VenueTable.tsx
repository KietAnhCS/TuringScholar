import { useEffect, useState, type JSX } from 'react'
import { searchVenues, type VenueDto } from '../lib/searchApi'
import { searchHelp } from '../lib/server'
import RankBadge from './RankBadge'

const RANKS = ['', 'A*', 'Q1', 'A', 'Q2', 'B', 'Q3', 'C', 'Q4']

/** Tra hạng tạp chí và hội nghị, A* đứng đầu. */
function VenueTable({ query }: { query: string }): JSX.Element {
  const [rank, setRank] = useState('')
  // Câu đang tìm thường là một chủ đề, không phải tên nơi đăng: khi đó hiện cả bảng.
  const [name, setName] = useState(query)
  const [typed, setTyped] = useState(false)
  const [found, setFound] = useState<{ key: string; venues: VenueDto[]; total: number; error?: string }>()
  const key = `${rank}|${name}`

  useEffect(() => {
    let cancelled = false
    searchVenues(name, rank, 100)
      .then(({ results, totalResults }) => {
        if (cancelled) return
        if (totalResults === 0 && !typed && name) setName('')
        else setFound({ key, venues: results, total: totalResults })
      })
      .catch(() => !cancelled && setFound({ key, venues: [], total: 0, error: searchHelp() }))
    return () => {
      cancelled = true
    }
  }, [name, typed, rank, key])

  const current = found?.key === key ? found : undefined

  return (
    <div className="flex flex-col gap-3">
      <input
        type="search"
        value={name}
        onChange={(event) => {
          setName(event.target.value)
          setTyped(true)
        }}
        placeholder="Tên hoặc tên viết tắt: CVPR, software engineering…"
        aria-label="Tìm tạp chí hoặc hội nghị"
        className="rounded-xl border border-line bg-surface px-3 py-2 text-[13px] text-ink
                   focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50"
      />
      <div className="flex flex-wrap gap-1.5" role="group" aria-label="Lọc theo hạng">
        {RANKS.map((value) => (
          <button
            key={value}
            onClick={() => setRank(value)}
            aria-pressed={rank === value}
            className={
              'press rounded-full border px-3 py-1 text-[12px] ' +
              (rank === value ? 'border-brand bg-brand text-surface' : 'border-line text-muted hover:bg-raised')
            }
          >
            {value || 'Tất cả'}
          </button>
        ))}
      </div>

      {!current && <p className="text-[13px] text-muted">Đang tra bảng xếp hạng…</p>}
      {current?.error && <p className="text-sm text-danger">{current.error}</p>}
      {current && !current.error && current.total === 0 && (
        <p className="text-[13px] leading-relaxed text-muted">
          Không có tạp chí hay hội nghị nào khớp “{name}”
          {rank.startsWith('Q') &&
            '. Hạng Q1–Q4 cần file SCImago: tải ở scimagojr.com/journalrank.php (nút Download data), để trong thư mục Downloads rồi chạy scholar.bat rank'}
          .
        </p>
      )}
      {current && current.total > 0 && (
        <>
          <p className="text-[12px] text-faint">{current.total.toLocaleString('vi-VN')} nơi đăng</p>
          <table className="w-full text-left text-[13px]">
            <thead>
              <tr className="border-b border-line text-muted">
                <th className="py-2 pr-3 font-medium">Hạng</th>
                <th className="py-2 pr-3 font-medium">Tên</th>
                <th className="py-2 pr-3 font-medium">Điểm</th>
                <th className="py-2 font-medium">Nguồn</th>
              </tr>
            </thead>
            <tbody>
              {current.venues.map((venue) => (
                <tr key={`${venue.type}|${venue.name}`} className="border-b border-line/60">
                  <td className="py-2 pr-3">
                    <RankBadge rank={venue.rank} by={venue.rankBy} />
                  </td>
                  <td className="selectable py-2 pr-3 text-ink">
                    {venue.acronym && <strong className="mr-1.5">{venue.acronym}</strong>}
                    {venue.name}
                  </td>
                  <td className="py-2 pr-3 text-muted">
                    {venue.score?.toLocaleString('vi-VN', { maximumFractionDigits: 2 }) ?? '—'}
                  </td>
                  <td className="py-2 text-faint">{venue.rankBy}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </div>
  )
}

export default VenueTable
