import { useEffect, useRef, useState, type JSX } from 'react'
import type { SearchFilters } from '../../lib/searchApi'
import type { Stage } from '../../lib/assistantApi'
import {
  useAssistantStore,
  type Chat,
  type ChatMessage,
  type Step
} from '../../store/assistantStore'
import { useSearchViewStore } from '../../store/searchViewStore'
import { useTabStore } from '../../store/tabStore'
import ScholarResults from '../ScholarResults'
import Markdown from './Markdown'
import {
  AlertIcon,
  CheckIcon,
  ChevronDownIcon,
  SearchIcon,
  SpeakerIcon,
  SpinnerIcon,
  StopIcon,
  TuringMark
} from '../icons'

const LABELS: Record<Stage, { doing: string; done: string }> = {
  listening: { doing: 'Đang nghe…', done: 'Đã nghe xong' },
  transcribing: { doing: 'Đang xử lý giọng nói…', done: 'Đã nhận ra lời nói' },
  thinking: { doing: 'Đang hiểu câu hỏi…', done: 'Đã hiểu câu hỏi' },
  searching: { doing: 'Đang tìm kiếm…', done: 'Đã tìm kiếm' },
  reading: { doing: 'Đang đọc trang web…', done: 'Đã đọc trang web' },
  writing: { doing: 'Đang viết câu trả lời…', done: 'Đã viết câu trả lời' },
  acting: { doing: 'Đang thực hiện…', done: 'Đã thực hiện xong bước này' },
  speaking: { doing: 'Đang tạo giọng đọc…', done: 'Đã có giọng đọc' }
}

const LINK = 'rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand'
const seconds = (ms: number): string => `${(ms / 1000).toFixed(1).replace('.', ',')} giây`

function ChatThread({ chat, narrow = false }: { chat: Chat; narrow?: boolean }): JSX.Element {
  const bottom = useRef<HTMLDivElement>(null)
  const question = useRef<HTMLDivElement>(null)
  const last = chat.messages[chat.messages.length - 1]
  const asked = [...chat.messages].reverse().find((m) => m.role === 'user')?.id
  // Có danh sách kết quả thì giữ câu hỏi ở đầu màn hình: cuộn xuống đáy sẽ đẩy câu trả lời ra ngoài.
  const listed = last?.results?.length ?? 0
  const progress = listed
    ? `${chat.messages.length}|${listed}`
    : `${chat.messages.length}|${last?.steps?.length}|${last?.content.length}`

  useEffect(() => {
    if (listed) question.current?.scrollIntoView({ block: 'start', behavior: 'smooth' })
    else bottom.current?.scrollIntoView({ block: 'end', behavior: 'smooth' })
  }, [progress, chat.id])

  return (
    <div
      className={
        'mx-auto w-full space-y-7 ' +
        (narrow ? 'px-3 py-4' : 'px-6 py-8') +
        // Khung kết quả có cột lọc và cột PDF nên cần rộng hơn một đoạn chữ.
        (chat.messages.some((m) => m.results?.length) ? ' max-w-5xl' : ' max-w-3xl')
      }
    >
      {chat.messages.map((message) =>
        message.role === 'user' ? (
          <div
            key={message.id}
            ref={message.id === asked ? question : undefined}
            className="flex scroll-mt-4 justify-end"
          >
            <p
              className="selectable max-w-[85%] whitespace-pre-wrap rounded-3xl bg-raised px-4 py-2.5
                         text-[15px] leading-relaxed text-ink"
            >
              {message.content}
            </p>
          </div>
        ) : (
          <Answer key={message.id} message={message} narrow={narrow} />
        )
      )}
      <div ref={bottom} />
    </div>
  )
}

function Answer({ message, narrow }: { message: ChatMessage; narrow: boolean }): JSX.Element {
  const steps = message.steps ?? []
  const results = message.results ?? []
  const searched = steps.some((s) => s.stage === 'searching' && s.ms !== undefined)
  const pendingText = message.pending && !message.content && searched

  return (
    <div className="flex gap-3">
      {!narrow && <TuringMark className="mt-0.5 h-7 w-7 shrink-0 text-muted" />}
      <div className="min-w-0 flex-1 space-y-4">
        {steps.length > 0 && <Progress message={message} steps={steps} />}

        {pendingText && (
          <div className="space-y-2.5" aria-hidden="true">
            <div className="skeleton h-4 w-11/12" />
            <div className="skeleton h-4 w-2/3" />
          </div>
        )}

        {message.failed ? (
          <Failure message={message} />
        ) : (
          message.content && (
            <div aria-live="polite" aria-busy={message.pending}>
              <Markdown text={message.content} citations={message.citations} />
              {!message.pending && <PlayButton message={message} />}
            </div>
          )
        )}

        {results.length > 0 && message.query && <Sources message={message} />}
      </div>
    </div>
  )
}

function Progress({ message, steps }: { message: ChatMessage; steps: Step[] }): JSX.Element {
  if (message.pending) return <StepList message={message} steps={steps} />

  const total = steps.reduce((sum, s) => sum + (s.stage === 'listening' ? 0 : (s.ms ?? 0)), 0)
  const pages = message.results?.length ?? 0
  return (
    <details className="group">
      <summary
        className={
          'inline-flex cursor-pointer list-none items-center gap-1.5 text-[13px] text-muted ' +
          'transition-colors hover:text-ink [&::-webkit-details-marker]:hidden ' +
          LINK
        }
      >
        {pages > 0 ? `Đã tìm ${pages} kết quả` : 'Các bước đã làm'} · {seconds(total)}
        <ChevronDownIcon className="h-4 w-4 transition-transform duration-200 group-open:rotate-180" />
      </summary>
      <div className="mt-3">
        <StepList message={message} steps={steps} />
      </div>
    </details>
  )
}

function StepList({ message, steps }: { message: ChatMessage; steps: Step[] }): JSX.Element {
  return (
    <ol className="space-y-2.5 text-[14px]">
      {steps.map((step) => {
        const running = step.ms === undefined
        const found = step.stage === 'searching' && !running && message.results
        return (
          <li key={step.stage} className="flex items-start gap-2.5" aria-current={running ? 'step' : undefined}>
            <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center text-brand">
              {running ? (
                <SpinnerIcon className="h-4 w-4" />
              ) : (
                <CheckIcon className="h-4 w-4" strokeWidth={2.4} />
              )}
            </span>
            <span className="min-w-0 flex-1" role={running ? 'status' : undefined}>
              <span className={running ? 'font-medium text-ink' : 'text-muted'}>
                {running
                  ? LABELS[step.stage].doing
                  : found
                    ? found.length > 0
                      ? `Đã tìm thấy ${found.length} kết quả`
                      : 'Không thấy kết quả nào phù hợp'
                    : LABELS[step.stage].done}
              </span>
              {step.stage === 'searching' && message.query && (
                <span className="block break-words text-[13px] text-muted">“{message.query}”</span>
              )}
            </span>
            {!running && (
              <span className="shrink-0 text-[13px] tabular-nums text-muted">
                {seconds(step.ms ?? 0)}
              </span>
            )}
          </li>
        )
      })}
    </ol>
  )
}

function PlayButton({ message }: { message: ChatMessage }): JSX.Element | null {
  const playing = useAssistantStore((s) => s.playingId === message.id)
  const { play, stopPlaying } = useAssistantStore.getState()
  if (!message.hasAudio) return null
  return (
    <button
      onClick={() => (playing ? stopPlaying() : play(message))}
      aria-pressed={playing}
      className={
        'press mt-3 flex h-9 items-center gap-2 rounded-full border px-3.5 text-[13px] font-medium ' +
        'transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand ' +
        (playing
          ? 'border-brand/50 bg-brand-soft text-brand-strong'
          : 'border-line text-muted hover:bg-raised hover:text-ink')
      }
    >
      {playing ? <StopIcon className="h-4 w-4" /> : <SpeakerIcon className="h-4 w-4" />}
      {playing ? 'Đang đọc, bấm để dừng' : 'Nghe lại'}
    </button>
  )
}

function Failure({ message }: { message: ChatMessage }): JSX.Element {
  const chats = useAssistantStore((s) => s.chats)
  const runSearch = useSearchViewStore((s) => s.runSearch)
  const messages = chats.find((c) => c.messages.some((m) => m.id === message.id))?.messages ?? []
  const before = messages[messages.findIndex((m) => m.id === message.id) - 1]
  const question = before?.role === 'user' ? before.content : ''
  return (
    <div className="space-y-3">
      <p role="alert" className="flex items-start gap-2 text-[15px] leading-relaxed text-ink">
        <AlertIcon className="mt-0.5 h-5 w-5 shrink-0 text-warn" />
        {message.content}
      </p>
      {question && (
        <button
          onClick={() => runSearch(question)}
          className="press flex h-9 items-center gap-2 rounded-full border border-line px-3.5 text-[13px]
                     font-medium text-ink transition-colors hover:bg-raised focus-visible:outline-none
                     focus-visible:ring-2 focus-visible:ring-brand"
        >
          <SearchIcon className="h-4 w-4" />
          Xem kết quả tìm kiếm thường
        </button>
      )}
    </div>
  )
}

function Sources({ message }: { message: ChatMessage }): JSX.Element {
  const newTab = useTabStore((s) => s.newTab)
  const [filters, setFilters] = useState<SearchFilters>(message.filters ?? { sort: 'rank' })
  const open = (url: string): void => void newTab(url)
  return (
    <section aria-label="Kết quả tìm được">
      <ScholarResults
        query={message.query ?? ''}
        filters={filters}
        onFilters={(changed) => setFilters((now) => ({ ...now, ...changed }))}
        onOpen={open}
        onOpenPdf={open}
      />
    </section>
  )
}

export default ChatThread
