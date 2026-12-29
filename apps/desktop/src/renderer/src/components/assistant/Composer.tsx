import { useEffect, useRef, useState, type JSX, type KeyboardEvent } from 'react'
import AutocompleteDropdown from '../AutocompleteDropdown'
import { suggest } from '../../lib/searchApi'
import type { Recording } from '../../lib/recordWav'
import { useAssistantStore } from '../../store/assistantStore'
import { useSearchViewStore } from '../../store/searchViewStore'
import {
  ArrowUpIcon,
  CheckIcon,
  CloseIcon,
  MicIcon,
  SearchIcon,
  SparkleIcon,
  SpeakerIcon,
  SpinnerIcon,
  StopIcon
} from '../icons'

const MAX_HEIGHT = 200
const RATES = [1, 1.25, 1.5, 1.75]
const FOCUS = 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand'
const ROUND =
  'press flex h-10 w-10 shrink-0 items-center justify-center rounded-full transition-colors duration-150 ' +
  FOCUS

interface ComposerProps {
  /** `panel`: bảng bên hẹp, luôn hỏi AI. */
  variant?: 'page' | 'panel'
  /** Thấp hơn, cho đầu trang kết quả. */
  compact?: boolean
  /** Gợi ý từ khoá đổ xuống dưới; chỉ hợp khi ô nằm ở nửa trên trang. */
  suggestions?: boolean
  initialText?: string
  autoFocus?: boolean
}

function Composer({
  variant = 'page',
  compact = false,
  suggestions: canSuggest = false,
  initialText = '',
  autoFocus = false
}: ComposerProps): JSX.Element {
  const aiMode = useAssistantStore((s) => s.aiMode) || variant === 'panel'
  const setAiMode = useAssistantStore((s) => s.setAiMode)
  const speak = useAssistantStore((s) => s.speak)
  const setSpeak = useAssistantStore((s) => s.setSpeak)
  const voices = useAssistantStore((s) => s.voices)
  const voice = useAssistantStore((s) => s.voice)
  const setVoice = useAssistantStore((s) => s.setVoice)
  const rate = useAssistantStore((s) => s.rate)
  const setRate = useAssistantStore((s) => s.setRate)
  const busy = useAssistantStore((s) => s.busy)
  const mic = useAssistantStore((s) => s.mic)
  const micError = useAssistantStore((s) => s.micError)
  const recording = useAssistantStore((s) => s.recording)
  const { ask, startMic, stop } = useAssistantStore.getState()
  const runSearch = useSearchViewStore((s) => s.runSearch)
  const clearSearch = useSearchViewStore((s) => s.clear)

  const [text, setText] = useState(initialText)
  const [found, setFound] = useState<{ query: string; items: string[] }>({ query: '', items: [] })
  const [highlighted, setHighlighted] = useState(-1)
  const [focused, setFocused] = useState(false)
  const input = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    const box = input.current
    if (!box) return
    box.style.height = 'auto'
    box.style.height = `${Math.min(box.scrollHeight, MAX_HEIGHT)}px`
  }, [text, mic])

  const wantsSuggestions = canSuggest && !aiMode && focused && text.trim() !== '' && text !== initialText
  useEffect(() => {
    if (!wantsSuggestions) return undefined
    let stale = false
    const timer = window.setTimeout(() => {
      void suggest(text, 8).then((items) => {
        if (!stale) setFound({ query: text, items })
      })
    }, 200)
    return () => {
      stale = true
      window.clearTimeout(timer)
    }
  }, [text, wantsSuggestions])
  const items = wantsSuggestions && found.query === text ? found.items : []

  function submit(value: string): void {
    const query = value.trim()
    if (!query) return
    if (!aiMode) {
      setFocused(false)
      runSearch(query)
      return
    }
    if (busy) return
    setText('')
    if (variant === 'page') clearSearch()
    void ask(query)
  }

  function onKeyDown(e: KeyboardEvent<HTMLTextAreaElement>): void {
    // Đang ghép dấu tiếng Việt bằng bộ gõ: Enter là để chốt chữ, không phải gửi.
    if (e.nativeEvent.isComposing) return
    if (items.length > 0 && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault()
      const step = e.key === 'ArrowDown' ? 1 : -1
      setHighlighted((h) => Math.max(-1, Math.min(h + step, items.length - 1)))
    } else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault()
      submit(items[highlighted] ?? text)
    } else if (e.key === 'Escape') {
      setFocused(false)
    }
  }

  function talk(): void {
    if (aiMode && variant === 'page') clearSearch()
    void startMic(aiMode ? 'ai' : 'search')
  }

  return (
    <div className="w-full">
      <div className="relative">
        <div
          className="rounded-[26px] border border-line bg-raised p-2.5 shadow-omni transition-colors
                     duration-200 focus-within:border-brand/60"
        >
          {mic ? (
            <MicBar phase={mic.phase} recording={recording} />
          ) : (
            <>
              <textarea
                ref={input}
                rows={1}
                value={text}
                onChange={(e) => {
                  setText(e.target.value)
                  setHighlighted(-1)
                  setFocused(true)
                }}
                onKeyDown={onKeyDown}
                onFocus={() => setFocused(true)}
                onBlur={() => setFocused(false)}
                autoFocus={autoFocus}
                spellCheck={false}
                placeholder={aiMode ? 'Hỏi hoặc ra lệnh cho trợ lý…' : 'Tìm trên TuringScholar…'}
                aria-label={aiMode ? 'Câu hỏi cho trợ lý AI' : 'Từ khoá tìm kiếm'}
                className={
                  'block w-full resize-none bg-transparent px-2.5 pb-2 pt-1.5 leading-relaxed text-ink ' +
                  'placeholder:text-muted focus:outline-none ' +
                  (variant === 'panel' ? 'text-[14px]' : compact ? 'text-[16px]' : 'min-h-[52px] text-[16px]')
                }
              />
              <div className="flex items-center gap-2">
                {variant === 'page' && (
                  <Pill
                    on={aiMode}
                    onClick={() => setAiMode(!aiMode)}
                    icon={<SparkleIcon className="h-4 w-4" />}
                    label="Trả lời bằng AI"
                    shortLabel="AI"
                    title={
                      aiMode
                        ? 'Đang bật: AI trả lời và làm theo lệnh. Bấm để chỉ xem kết quả xếp hạng.'
                        : 'Đang tắt: chỉ hiện kết quả xếp hạng. Bấm để AI trả lời.'
                    }
                  />
                )}
                {aiMode && (
                  <Pill
                    on={speak}
                    onClick={() => setSpeak(!speak)}
                    icon={<SpeakerIcon className="h-4 w-4" />}
                    label="Đọc to"
                    title="Đọc câu trả lời thành tiếng"
                  />
                )}
                {aiMode && speak && voices.length > 0 && (
                  <select
                    value={voice}
                    onChange={(e) => setVoice(e.target.value)}
                    aria-label="Giọng đọc"
                    title="Giọng đọc"
                    className={
                      'h-9 min-w-0 max-w-[150px] flex-1 rounded-full bg-transparent px-2 text-[13px] ' +
                      (variant === 'page' ? 'hidden sm:block ' : '') +
                      'text-muted hover:text-ink [&>option]:bg-surface [&>option]:text-ink ' +
                      FOCUS
                    }
                  >
                    {voices.map((v) => (
                      <option key={v.id} value={v.id}>
                        {v.label}
                      </option>
                    ))}
                  </select>
                )}
                {aiMode && speak && (
                  <select
                    value={rate}
                    onChange={(e) => setRate(Number(e.target.value))}
                    aria-label="Tốc độ đọc"
                    title="Tốc độ giọng đọc của trợ lý"
                    className={
                      'h-9 shrink-0 rounded-full bg-transparent px-1 text-[13px] text-muted hover:text-ink ' +
                      '[&>option]:bg-surface [&>option]:text-ink ' +
                      FOCUS
                    }
                  >
                    {RATES.map((r) => (
                      <option key={r} value={r}>
                        {r === 1 ? 'Đọc thường' : `Đọc nhanh ${String(r).replace('.', ',')}×`}
                      </option>
                    ))}
                  </select>
                )}
                <span className="ml-auto" />
                {!busy && (
                  <button
                    onClick={talk}
                    className={ROUND + ' text-muted hover:bg-line hover:text-ink'}
                    aria-label={aiMode ? 'Hỏi bằng giọng nói' : 'Tìm bằng giọng nói'}
                    title={aiMode ? 'Hỏi bằng giọng nói' : 'Tìm bằng giọng nói'}
                  >
                    <MicIcon className="h-5 w-5" />
                  </button>
                )}
                {busy && aiMode ? (
                  <button
                    onClick={stop}
                    className={ROUND + ' bg-ink text-surface'}
                    aria-label="Dừng trả lời"
                    title="Dừng trả lời"
                  >
                    <StopIcon className="h-5 w-5" />
                  </button>
                ) : (
                  <button
                    onClick={() => submit(text)}
                    disabled={!text.trim()}
                    className={
                      ROUND +
                      ' enabled:bg-brand enabled:text-surface enabled:hover:bg-brand-strong ' +
                      'disabled:bg-line disabled:text-faint dark:enabled:text-chrome'
                    }
                    aria-label={aiMode ? 'Gửi câu hỏi' : 'Tìm kiếm'}
                    title={aiMode ? 'Gửi (Enter)' : 'Tìm kiếm (Enter)'}
                  >
                    {aiMode ? (
                      <ArrowUpIcon className="h-5 w-5" strokeWidth={2.2} />
                    ) : (
                      <SearchIcon className="h-5 w-5" strokeWidth={2.2} />
                    )}
                  </button>
                )}
              </div>
            </>
          )}
        </div>
        <AutocompleteDropdown
          suggestions={items}
          highlightedIndex={highlighted}
          query={text}
          onSelect={(value) => {
            setText(value)
            submit(value)
          }}
          onHighlight={setHighlighted}
        />
      </div>
      {micError && (
        <p role="alert" className="mt-2 px-3 text-[13px] text-danger">
          {micError}
        </p>
      )}
    </div>
  )
}

function Pill(props: {
  on: boolean
  onClick: () => void
  icon: JSX.Element
  label: string
  /** Thay cho `label` khi màn hình hẹp. */
  shortLabel?: string
  title: string
}): JSX.Element {
  return (
    <button
      onClick={props.onClick}
      aria-pressed={props.on}
      aria-label={props.label}
      title={props.title}
      className={
        'press flex h-9 shrink-0 items-center gap-1.5 rounded-full border px-3 text-[13px] font-medium ' +
        'transition-colors duration-150 ' +
        FOCUS +
        ' ' +
        (props.on
          ? 'border-brand/50 bg-brand-soft text-brand-strong'
          : 'border-line text-muted hover:bg-line hover:text-ink')
      }
    >
      {props.icon}
      {props.shortLabel && <span className="sm:hidden">{props.shortLabel}</span>}
      <span className={props.shortLabel ? 'hidden sm:inline' : ''}>{props.label}</span>
    </button>
  )
}

/** Thay chỗ ô nhập trong lúc ghi âm: sóng âm thật, đồng hồ, huỷ và xong. */
function MicBar({
  phase,
  recording
}: {
  phase: 'starting' | 'listening' | 'transcribing'
  recording: Recording | null
}): JSX.Element {
  const { finishMic, cancelMic } = useAssistantStore.getState()

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent): void => {
      if (e.key === 'Escape') cancelMic()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [cancelMic])

  const label = {
    starting: 'Đang mở micro…',
    listening: 'Đang nghe…',
    transcribing: 'Đang xử lý giọng nói…'
  }[phase]

  return (
    <div className="flex min-h-[60px] items-center gap-3 px-1">
      <button
        onClick={cancelMic}
        className={ROUND + ' text-muted hover:bg-line hover:text-ink'}
        aria-label="Huỷ ghi âm"
        title="Huỷ (Esc)"
      >
        <CloseIcon className="h-5 w-5" />
      </button>
      <div className="min-w-0 flex-1">
        <p role="status" className="text-[14px] font-medium text-ink">
          {label}
        </p>
        <p className="truncate text-[13px] text-muted">
          {phase === 'listening' ? 'Nói xong cứ im lặng, mình tự hiểu.' : 'Chờ một chút nhé.'}
        </p>
      </div>
      {recording ? <Waveform recording={recording} /> : null}
      {phase === 'listening' ? (
        <button
          onClick={() => void finishMic()}
          autoFocus
          className={ROUND + ' bg-brand text-surface hover:bg-brand-strong dark:text-chrome'}
          aria-label="Nói xong"
          title="Nói xong"
        >
          <CheckIcon className="h-5 w-5" strokeWidth={2.4} />
        </button>
      ) : (
        <span className="flex h-10 w-10 items-center justify-center text-brand">
          <SpinnerIcon className="h-5 w-5" />
        </span>
      )}
    </div>
  )
}

const BARS = 24

/** Vẽ thẳng vào DOM mỗi khung hình, không qua state: 60 lần render một giây là quá phí. */
function Waveform({ recording }: { recording: Recording }): JSX.Element {
  const bars = useRef<HTMLDivElement>(null)
  const clock = useRef<HTMLSpanElement>(null)

  useEffect(() => {
    const history = new Array<number>(BARS).fill(0)
    let frame = 0
    let last = 0
    const draw = (now: number): void => {
      frame = requestAnimationFrame(draw)
      if (now - last < 60) return
      last = now
      history.push(recording.level())
      history.shift()
      Array.from(bars.current?.children ?? []).forEach((bar, i) => {
        const height = Math.max(0.1, Math.min(1, Math.sqrt(history[i]) * 2.4))
        ;(bar as HTMLElement).style.transform = `scaleY(${height})`
      })
      if (clock.current) {
        const seconds = Math.floor((now - recording.startedAt) / 1000)
        clock.current.textContent = `0:${String(Math.max(0, seconds)).padStart(2, '0')}`
      }
    }
    frame = requestAnimationFrame(draw)
    return () => cancelAnimationFrame(frame)
  }, [recording])

  return (
    <div className="flex shrink-0 items-center gap-3" aria-hidden="true">
      <div ref={bars} className="hidden h-8 items-center gap-[3px] sm:flex">
        {Array.from({ length: BARS }, (_, i) => (
          <span key={i} className="h-full w-[3px] scale-y-10 rounded-full bg-brand" />
        ))}
      </div>
      <span ref={clock} className="w-9 text-right text-[13px] tabular-nums text-muted">
        0:00
      </span>
    </div>
  )
}

export default Composer
