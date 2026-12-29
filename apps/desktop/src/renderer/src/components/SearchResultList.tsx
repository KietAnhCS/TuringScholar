import { useEffect, useRef, useState, type JSX } from 'react'
import { useSearchViewStore } from '../store/searchViewStore'
import { useTabStore } from '../store/tabStore'
import ScholarResults from './ScholarResults'
import VenueTable from './VenueTable'
import ConferenceTable from './ConferenceTable'
import Composer from './assistant/Composer'
import {
  ClockIcon,
  DatabaseIcon,
  TrophyIcon,
  SearchIcon,
  SlidersIcon,
  SpinnerIcon
} from './icons'

/**
 * Một tab chế độ xem, kiểu gạch chân — quy ước mà Google, Bing và Cốc Cốc
 * đều dùng cho hàng "Tất cả / Hình ảnh / Video".
 *
 * Gạch chân chứ không phải viên thuốc bo tròn: hàng này nằm ngay dưới thanh
 * tìm kiếm, nơi đã có sẵn nút bo tròn "Điểm số". Dùng hai hình dạng khác nhau
 * cho hai loại điều khiển khác nhau giúp mắt phân biệt được "đổi chế độ xem"
 * với "bật một tuỳ chọn".
 *
 * Gạch chân là một phần tử RIÊNG được co giãn theo trục ngang, không phải
 * `border-bottom` bật/tắt. Viền thì chỉ có hai trạng thái, còn phần tử riêng
 * thì chuyển được — nó mọc ra từ giữa tab vừa chọn, nên mắt bám theo được
 * việc "chế độ xem vừa đổi" thay vì phải phát hiện ra màu đã khác.
 */
function ModeTab({
  active,
  onClick,
  icon,
  label
}: {
  active: boolean
  onClick: () => void
  icon: JSX.Element
  label: string
}): JSX.Element {
  return (
    <button
      onClick={onClick}
      // aria-current: trình đọc màn hình cần biết tab nào đang mở. Chỉ đổi màu
      // thì người dùng bàn phím và trình đọc màn hình không nhận ra trạng thái.
      aria-current={active ? 'page' : undefined}
      className={
        'relative flex items-center gap-1.5 px-3 pb-2.5 pt-2 text-[13px] transition-colors ' +
        'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50 ' +
        (active ? 'font-medium text-brand' : 'text-muted hover:text-ink')
      }
    >
      <span
        className={
          'transition-transform duration-300 ' + (active ? 'scale-110' : 'group-hover:scale-105')
        }
      >
        {icon}
      </span>
      {label}
      <span
        aria-hidden="true"
        className={
          'absolute inset-x-1.5 bottom-0 h-[2px] rounded-full bg-linear-to-r from-brand to-accent ' +
          'transition-transform duration-300 ease-out ' +
          (active ? 'scale-x-100' : 'scale-x-0')
        }
      />
    </button>
  )
}

function SearchResultList(): JSX.Element | null {
  const query = useSearchViewStore((state) => state.query)
  const mode = useSearchViewStore((state) => state.mode)
  const setMode = useSearchViewStore((state) => state.setMode)
  const clearSearch = useSearchViewStore((state) => state.clear)
  const navigate = useTabStore((state) => state.navigate)
  const newTab = useTabStore((state) => state.newTab)
  const filters = useSearchViewStore((state) => state.filters)
  const setFilters = useSearchViewStore((state) => state.setFilters)

  const [searching, setSearching] = useState(false)
  const [debugMode, setDebugMode] = useState(false)
  const scrollRef = useRef<HTMLDivElement>(null)

  // Hai tab đầu là cùng một tìm kiếm, khác nhau ở loại kết quả.
  const listMode = mode === 'web' || mode === 'papers'
  const kind = mode === 'papers' ? 'paper' : undefined

  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 })
  }, [query, mode])

  if (!query) {
    return null
  }

  const loading = listMode && searching
  const containerWidth = listMode ? 'max-w-5xl' : 'max-w-3xl'

  const metaLine = (): string => {
    if (mode === 'events') return 'Hội nghị theo dõi, hạn nộp bài gần nhất đứng trước'
    if (mode === 'venues') return 'Xếp hạng tạp chí (Q1–Q4, SCImago) và hội nghị (A*–C, CORE)'
    return ''
  }

  return (
    <div ref={scrollRef} className="h-full overflow-y-auto bg-surface">
      <div className="sticky top-0 z-10 border-b border-line bg-surface/85 backdrop-blur-xl">
        <div className={`mx-auto ${containerWidth} px-6 pt-4`}>
          <Composer initialText={query} suggestions compact />
        </div>
        <div className={`mx-auto flex ${containerWidth} items-center gap-3 px-6 pb-1 pt-3`}>
          {!listMode && (
            <span
              className={
                'flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-brand-soft ' +
                'text-brand transition-shadow duration-300 ' +
                (loading ? 'ring-4 ring-brand/15' : '')
              }
            >
              {loading ? <SpinnerIcon className="h-4 w-4" /> : <SearchIcon className="h-4 w-4" />}
            </span>
          )}
          <div className="min-w-0 flex-1">
            <h1 className="sr-only">Kết quả cho {query}</h1>
            <p className="text-[13px] text-muted">{metaLine()}</p>
          </div>
          {listMode && (
            <button
              onClick={() => setDebugMode((d) => !d)}
              aria-pressed={debugMode}
              className={
                'press flex shrink-0 items-center gap-1.5 rounded-full border px-3 py-1.5 text-[12px] ' +
                'transition-all duration-200 ' +
                (debugMode
                  ? 'border-brand/45 bg-brand-soft text-brand'
                  : 'border-line text-muted hover:border-brand/35 hover:bg-raised hover:text-ink')
              }
              title="Hiện điểm BM25 / PageRank của từng kết quả"
            >
              <SlidersIcon
                className={
                  'h-3.5 w-3.5 transition-transform duration-300 ' + (debugMode ? 'rotate-90' : '')
                }
              />
              Điểm tìm kiếm
            </button>
          )}
        </div>

        {/* Các tab, ngay dưới thanh tìm kiếm — đúng chỗ mọi trình duyệt đặt. */}
        <div className={`mx-auto flex ${containerWidth} items-center gap-1 px-6`}>
          {(
            [
              ['web', 'Tất cả', SearchIcon],
              ['papers', 'Bài báo', DatabaseIcon],
              ['events', 'Hội nghị', ClockIcon],
              ['venues', 'Xếp hạng', TrophyIcon]
            ] as const
          ).map(([id, label, Icon]) => (
            <ModeTab
              key={id}
              active={mode === id}
              onClick={() => setMode(id)}
              icon={<Icon className="h-3.5 w-3.5" />}
              label={label}
            />
          ))}
        </div>

        {/*
          Thanh tiến trình VÔ ĐỊNH, nằm đúng trên đường viền dưới của thanh
          tiêu đề. Không hứa hẹn phần trăm nào vì máy chủ cũng không báo tiến
          độ — nó chỉ trả lời một câu: "còn đang chạy". Đặt ở đây thay vì trên
          đỉnh trang để nó dính liền vào khối đang thay đổi nội dung.
        */}
        <div className="absolute inset-x-0 -bottom-px h-[2px] overflow-hidden">
          {loading && (
            <div className="h-full w-1/3 animate-progress rounded-full bg-linear-to-r from-transparent via-brand to-accent" />
          )}
        </div>
      </div>

      <div className={`mx-auto ${containerWidth} px-6 pb-16 pt-5`}>
        {mode === 'events' && <ConferenceTable key={query} query={query} />}
        {mode === 'venues' && <VenueTable key={query} query={query} />}
        {listMode && (
          <ScholarResults
            query={query}
            // "Theo hạng" là thứ tự mặc định; máy chủ xếp A*, Q1… lên đầu.
            filters={{ sort: 'rank', ...filters, kind }}
            onFilters={setFilters}
            onLoading={setSearching}
            showScores={debugMode}
            onOpen={(url) => {
              navigate(url)
              clearSearch()
            }}
            // PDF mở ở thẻ mới để danh sách kết quả vẫn còn đó.
            onOpenPdf={(url) => void newTab(url)}
          />
        )}
      </div>
    </div>
  )
}

export default SearchResultList
