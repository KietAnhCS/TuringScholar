import { create } from 'zustand'
import { persist } from 'zustand/middleware'
import {
  askAssistant,
  listVoices,
  type AssistantEvent,
  type AssistantInput,
  type Stage,
  type Voice
} from '../lib/assistantApi'
import { beep, openPage, readPage, runCommand } from '../lib/browserCommands'
import { lastCitations, sessionState, type PageRef } from '../lib/sessionState'
import { recordWav, type Recording } from '../lib/recordWav'
import { withoutMarks, type Citation } from '../lib/citations'
import type { SearchFilters, SearchResultDto } from '../lib/searchApi'
import { useSearchViewStore } from './searchViewStore'
import { useSettingsStore } from './settingsStore'
import { useSidePanelStore } from './sidePanelStore'
import { useTabStore } from './tabStore'

const MAX_CHATS = 30

export interface Step {
  stage: Stage
  startedAt: number
  /** Thời gian đã chạy; chưa có nghĩa là bước đang chạy. */
  ms?: number
}

export interface ChatMessage {
  id: string
  role: 'user' | 'assistant'
  content: string
  query?: string
  results?: SearchResultDto[]
  /** Bộ lọc của lần tìm đó, để khung kết quả tìm lại đúng như vậy. */
  filters?: SearchFilters
  /** Mỗi dấu [n] trong `content` một mục, cùng thứ tự. */
  citations?: Citation[]
  steps?: Step[]
  pending?: boolean
  failed?: boolean
  /** Lúc trả lời xong. */
  at?: number
  /** Lượt này là lệnh trình duyệt, không phải câu trả lời. */
  acted?: boolean
  /** Trang mà lượt này đã mở được thật. */
  opened?: PageRef
  /** Có tiếng đọc trong bộ nhớ; không được lưu lại giữa các lần mở app. */
  hasAudio?: boolean
}

export interface Chat {
  id: string
  title: string
  messages: ChatMessage[]
  incognito: boolean
  /** Người dùng tắt lưu lịch sử hoặc đang ẩn danh thì không ghi xuống đĩa. */
  save: boolean
}

/** Trạng thái micro. `target` cho biết nói xong thì hỏi AI hay tìm thường. */
export interface Mic {
  phase: 'starting' | 'listening' | 'transcribing'
  target: 'ai' | 'search'
}

interface AssistantState {
  chats: Chat[]
  activeId: string | null
  view: 'chat' | 'explore'
  busy: boolean
  aiMode: boolean
  speak: boolean
  voices: Voice[]
  voice: string
  /** Tốc độ đọc: 1 là tốc độ gốc của giọng. */
  rate: number
  online: boolean | null
  mic: Mic | null
  micError: string
  recording: Recording | null
  playingId: string | null

  checkOnline: () => Promise<void>
  setAiMode: (on: boolean) => void
  setSpeak: (on: boolean) => void
  setVoice: (voice: string) => void
  setRate: (rate: number) => void
  setView: (view: 'chat' | 'explore') => void
  newChat: () => void
  ask: (text: string) => Promise<void>
  startMic: (target: Mic['target']) => Promise<void>
  finishMic: () => Promise<void>
  cancelMic: () => void
  stop: () => void
  play: (message: ChatMessage) => void
  stopPlaying: () => void
}

const closeStep = (steps: Step[], now: number): Step[] =>
  steps.map((step) => (step.ms === undefined ? { ...step, ms: now - step.startedAt } : step))

/** Áp một sự kiện của máy chủ vào tin nhắn đang chờ. */
export function applyEvent(message: ChatMessage, event: AssistantEvent, now: number): ChatMessage {
  switch (event.type) {
    case 'stage':
      return {
        ...message,
        query: event.query ?? message.query,
        steps: [...closeStep(message.steps ?? [], now), { stage: event.stage, startedAt: now }]
      }
    case 'results':
      return { ...message, query: event.query, results: event.results, filters: event.filters }
    case 'cite':
      return { ...message, citations: [...(message.citations ?? []), ...event.citations] }
    case 'delta':
      return { ...message, content: message.content + event.text }
    case 'reply':
      return { ...message, content: event.reply }
    case 'audio':
      return { ...message, hasAudio: true }
    default:
      return message
  }
}

export function finish(message: ChatMessage, now: number, error?: string): ChatMessage {
  const done = { ...message, pending: false, at: now, steps: closeStep(message.steps ?? [], now) }
  // Đã có câu trả lời thì lỗi ở bước sau (đọc to) không được xoá mất nó.
  return error && !message.content ? { ...done, content: error, failed: true } : done
}

export function isIncognito(): boolean {
  const { tabs, activeTabId } = useTabStore.getState()
  return tabs.find((tab) => tab.id === activeTabId)?.incognito ?? false
}

/** Cuộc trò chuyện đang mở; thẻ thường không được thấy cuộc trò chuyện ẩn danh và ngược lại. */
export function visibleChat(state: AssistantState, incognito: boolean): Chat | null {
  const chat = state.chats.find((c) => c.id === state.activeId)
  return chat && chat.incognito === incognito ? chat : null
}

/** Tiếng đọc của từng câu trả lời, mỗi phần là một câu, tới dần trong lúc AI còn đang viết. */
const audioById = new Map<string, string[]>()
let player: HTMLAudioElement | null = null
let request: AbortController | null = null
/** Tăng mỗi lần mở/huỷ micro, để lượt xin quyền về muộn biết mình đã bị huỷ. */
let micTurn = 0

const newId = (): string => crypto.randomUUID()

export const useAssistantStore = create<AssistantState>()(
  persist(
    (set, get) => {
      const patchMessage = (
        chatId: string,
        messageId: string,
        change: (message: ChatMessage) => ChatMessage
      ): void =>
        void set((s) => ({
          chats: s.chats.map((chat) =>
            chat.id !== chatId
              ? chat
              : {
                  ...chat,
                  messages: chat.messages.map((m) => (m.id === messageId ? change(m) : m))
                }
          )
        }))

      /** Thêm tin nhắn vào cuộc trò chuyện đang mở, chưa có thì tạo. */
      const append = (messages: ChatMessage[], title: string): string => {
        const incognito = isIncognito()
        const current = visibleChat(get(), incognito)
        if (current) {
          const next = { ...current, messages: [...current.messages, ...messages] }
          set((s) => ({ chats: [next, ...s.chats.filter((c) => c.id !== current.id)] }))
          return current.id
        }
        const save = !incognito && useSettingsStore.getState().tuyChon.luuLichSu
        const chat: Chat = { id: newId(), title, messages, incognito, save }
        set((s) => ({ chats: [chat, ...s.chats].slice(0, MAX_CHATS), activeId: chat.id }))
        return chat.id
      }

      const removeMessage = (chatId: string, messageId: string): void =>
        void set((s) => {
          const chats = s.chats
            .map((c) =>
              c.id === chatId ? { ...c, messages: c.messages.filter((m) => m.id !== messageId) } : c
            )
            .filter((c) => c.messages.length > 0)
          return { chats, activeId: chats.some((c) => c.id === s.activeId) ? s.activeId : null }
        })

      const insertUserMessage = (chatId: string, beforeId: string, content: string): void =>
        void set((s) => ({
          chats: s.chats.map((chat) => {
            if (chat.id !== chatId) return chat
            const at = chat.messages.findIndex((m) => m.id === beforeId)
            const user: ChatMessage = { id: newId(), role: 'user', content }
            return {
              ...chat,
              title: chat.title || content,
              messages: [...chat.messages.slice(0, at), user, ...chat.messages.slice(at)]
            }
          })
        }))

      const run = async (input: AssistantInput, chatId: string, messageId: string): Promise<void> => {
        const controller = new AbortController()
        request = controller
        set({ busy: true })
        const chat = get().chats.find((c) => c.id === chatId)
        const history = (chat?.messages ?? [])
          .filter((m) => !m.pending && !m.failed && m.content)
          .map(({ role, content }) => ({ role, content }))
        // Câu đang gõ được gửi riêng trong `text`, không lặp lại trong lịch sử.
        if ('text' in input) history.pop()
        const { speak, voice } = get()
        const isPrivate = !chat?.save
        const state = sessionState(chat?.messages ?? [], Date.now())
        // Lệnh trình duyệt chạy lần lượt theo thứ tự nhận; hỏng một lệnh thì bỏ các lệnh sau.
        let commands: Promise<void> = Promise.resolve()
        let halted = false
        const told: string[] = []
        let pageQuestion = ''
        let acted = false
        let then: { name: string; args: Record<string, unknown> } | undefined
        /** Ghi lại đúng những gì đã xảy ra, thay cho câu soạn sẵn. */
        const tellWhatHappened = (stopped: boolean): string => {
          const did = told.join(' ')
          const content = stopped ? `Đã dừng.${did && ` Trước đó: ${did}`}` : did
          patchMessage(chatId, messageId, (m) => ({ ...m, content }))
          return content
        }
        const onEvent = (event: AssistantEvent): void => {
          if (event.type === 'transcript') {
            if ('audio' in input) insertUserMessage(chatId, messageId, event.transcript)
            return
          }
          if (event.type === 'action') {
            if (event.name === 'read_page') {
              pageQuestion = String(event.args.question ?? '')
              return
            }
            if (!acted) onEvent({ type: 'stage', stage: 'acting' })
            acted = true
            patchMessage(chatId, messageId, (m) => ({ ...m, acted: true }))
            commands = commands.then(async () => {
              if (halted || controller.signal.aborted) return
              const { status, say, page } = await runCommand(event, {
                results: state.list,
                citations: lastCitations(chat?.messages ?? [], Date.now()),
                remind,
                signal: controller.signal
              }).catch(() => ({
                status: 'failed' as const,
                say: 'Trình duyệt không thực hiện được lệnh này.',
                page: undefined
              }))
              halted = status === 'failed' || status === 'cancelled'
              if (say) told.push(say)
              if (page && !halted) patchMessage(chatId, messageId, (m) => ({ ...m, opened: page }))
            })
            return
          }
          if (event.type === 'reply') then = event.then
          // Có lệnh thì chỉ kết quả thật mới được nói ra, không phải câu máy chủ soạn trước.
          if (acted && (event.type === 'reply' || event.type === 'delta')) return
          patchMessage(chatId, messageId, (m) => applyEvent(m, event, Date.now()))
          if (event.type !== 'audio') return
          const parts = audioById.get(messageId) ?? []
          audioById.set(messageId, [...parts, event.audio])
          // Đọc ngay câu đầu, không đợi viết xong.
          if (parts.length === 0 && get().speak && !get().mic) playMessage(messageId)
        }
        try {
          await askAssistant(
            input,
            { history, speak, voice, tab: openPage(), state, private: isPrivate },
            onEvent,
            controller.signal
          )
          await commands
          controller.signal.throwIfAborted()
          if (acted && (halted || !pageQuestion)) {
            const content = tellWhatHappened(false)
            if (speak && content) {
              await askAssistant(
                { text: content },
                { mode: 'speak', speak, voice, private: true },
                (event) => (event.type === 'audio' || event.type === 'stage') && onEvent(event),
                controller.signal
              ).catch(() => undefined) // việc đã làm xong; không đọc được thì thôi
            }
          } else if (pageQuestion) {
            acted = false
            onEvent({ type: 'stage', stage: 'reading' })
            const page = await readPage(controller.signal)
            controller.signal.throwIfAborted()
            await askAssistant(
              { text: pageQuestion },
              { speak, voice, page, private: isPrivate },
              (event) => event.type !== 'action' && event.type !== 'transcript' && onEvent(event),
              controller.signal
            )
          }
          const answer = get().chats.find((c) => c.id === chatId)?.messages.find((m) => m.id === messageId)
          if (then && !acted && answer?.citations?.length) {
            onEvent({ type: 'stage', stage: 'acting' })
            const { say, page } = await runCommand(then, {
              results: [],
              citations: answer.citations,
              remind,
              signal: controller.signal
            }).catch(() => ({ say: 'Trình duyệt không mở được nguồn.', page: undefined }))
            // Câu trả lời vẫn giữ nguyên, chỉ thêm việc vừa làm.
            patchMessage(chatId, messageId, (m) => ({
              ...m,
              content: say ? `${m.content}\n\n${say}` : m.content,
              ...(page ? { opened: page } : {})
            }))
          }
          patchMessage(chatId, messageId, (m) => finish(m, Date.now()))
          set({ online: true })
        } catch (error) {
          const text = controller.signal.aborted
            ? 'Đã dừng.'
            : error instanceof Error
              ? error.message
              : 'Trợ lý gặp lỗi.'
          await commands // lệnh đang chạy tự dừng ngay khi bấm Dừng
          if (acted && told.length > 0) tellWhatHappened(controller.signal.aborted)
          patchMessage(chatId, messageId, (m) => finish(m, Date.now(), text))
          if (!controller.signal.aborted) void get().checkOnline()
        } finally {
          if (request === controller) request = null
          set({ busy: false })
        }
      }

      const isPending = (messageId: string): boolean =>
        get().chats.some((c) => c.messages.some((m) => m.id === messageId && m.pending))

      /** Câu trả lời cũ đang được tạo giọng đọc. */
      let fetching: { messageId: string; controller: AbortController } | null = null

      /** Phát lần lượt các câu; câu sau chưa có mà AI còn đang viết thì đợi. */
      const playMessage = (messageId: string): void => {
        set({ playingId: messageId })
        const next = (index: number): void => {
          if (get().playingId !== messageId) return
          const part = audioById.get(messageId)?.[index]
          if (!part) {
            if (isPending(messageId) || fetching?.messageId === messageId) window.setTimeout(() => next(index), 100)
            else set({ playingId: null })
            return
          }
          player = new Audio(`data:audio/wav;base64,${part}`)
          player.defaultPlaybackRate = get().rate // giữ nguyên khi tệp nạp xong
          player.playbackRate = get().rate
          player.onended = () => next(index + 1)
          player.play().catch(() => set((s) => (s.playingId === messageId ? { playingId: null } : {})))
        }
        next(0)
      }

      /** Hẹn giờ đã tới. Chỉ chạy khi ứng dụng còn mở. */
      const remind = (label: string): void => {
        const content = label ? `Đến giờ rồi: ${label}.` : 'Đã hết giờ hẹn.'
        const message: ChatMessage = { id: newId(), role: 'assistant', content }
        append([message], content)
        if (openPage()) useSidePanelStore.getState().openPanel('ai')
        beep()
        if (get().speak && !get().mic && !get().playingId) window.setTimeout(() => get().play(message), 900)
      }

      /** Tin nhắn "Đang nghe…" của lượt nói hiện tại. */
      let heard: { chatId: string; messageId: string } | null = null

      return {
        chats: [],
        activeId: null,
        view: 'chat',
        busy: false,
        aiMode: true,
        speak: true,
        voices: [],
        voice: '',
        rate: 1.25,
        online: null,
        mic: null,
        micError: '',
        recording: null,
        playingId: null,

        checkOnline: async () => {
          if (get().busy) return // máy chủ xử lý từng yêu cầu một, hỏi lúc này sẽ hết giờ
          const voices = await listVoices()
          if (get().busy) return
          if (!voices) return void set({ online: false })
          set((s) => ({
            online: true,
            voices,
            voice: voices.some((v) => v.id === s.voice) ? s.voice : (voices[0]?.id ?? '')
          }))
        },

        setAiMode: (aiMode) => set({ aiMode }),
        setSpeak: (speak) => {
          if (!speak) get().stopPlaying()
          set({ speak })
        },
        setVoice: (voice) => set({ voice }),
        setRate: (rate) => {
          set({ rate })
          if (player) player.playbackRate = rate
        },
        setView: (view) => set({ view }),

        newChat: () => {
          get().cancelMic()
          get().stopPlaying()
          set({ activeId: null, view: 'chat', micError: '' })
        },
        ask: async (text) => {
          const content = text.trim()
          if (!content || get().busy || get().mic) return
          get().stopPlaying()
          set({ view: 'chat', micError: '' })
          const messageId = newId()
          const chatId = append(
            [
              { id: newId(), role: 'user', content },
              { id: messageId, role: 'assistant', content: '', pending: true, steps: [] }
            ],
            content
          )
          await run({ text: content }, chatId, messageId)
        },

        startMic: async (target) => {
          if (get().busy || get().mic) return
          get().stopPlaying() // đang đọc thì im, kẻo micro thu lại tiếng máy
          const turn = ++micTurn
          set({ mic: { phase: 'starting', target }, micError: '' })
          try {
            const recording = await recordWav(() => {
              if (turn === micTurn) void get().finishMic()
            })
            if (turn !== micTurn) return recording.cancel()
            if (target === 'ai') {
              const messageId = newId()
              const step: Step = { stage: 'listening', startedAt: Date.now() }
              const chatId = append(
                [{ id: messageId, role: 'assistant', content: '', pending: true, steps: [step] }],
                ''
              )
              heard = { chatId, messageId }
              set({ view: 'chat' })
            }
            set({ recording, mic: { phase: 'listening', target } })
          } catch (error) {
            if (turn !== micTurn) return
            const denied = error instanceof DOMException && error.name === 'NotAllowedError'
            set({
              mic: null,
              micError: denied
                ? 'Micro đang bị chặn. Hãy cho phép micro trong Cài đặt Windows → Quyền riêng tư → Micro.'
                : 'Không mở được micro. Kiểm tra xem micro đã cắm và không bị ứng dụng khác chiếm.'
            })
          }
        },

        finishMic: async () => {
          const { recording, mic } = get()
          if (!recording || mic?.phase !== 'listening') return
          const turn = micTurn
          const target = heard
          heard = null
          set({ recording: null, mic: { ...mic, phase: 'transcribing' } })
          let audio: string
          try {
            audio = await recording.stop()
          } catch {
            if (target) removeMessage(target.chatId, target.messageId)
            if (turn === micTurn) set({ mic: null, micError: 'Không đọc được đoạn ghi âm.' })
            return
          }
          if (turn !== micTurn) {
            if (target) removeMessage(target.chatId, target.messageId)
            return
          }
          if (target) {
            set({ mic: null })
            return run({ audio }, target.chatId, target.messageId)
          }

          const controller = new AbortController()
          request = controller
          let spoken = ''
          try {
            await askAssistant(
              { audio },
              { mode: 'transcribe' },
              (event) => {
                if (event.type === 'transcript') spoken = event.transcript
              },
              controller.signal
            )
            if (turn !== micTurn) return
            set({ mic: null })
            useSearchViewStore.getState().runSearch(spoken)
          } catch (error) {
            if (turn !== micTurn) return
            set({ mic: null, micError: error instanceof Error ? error.message : 'Trợ lý gặp lỗi.' })
          } finally {
            if (request === controller) request = null
          }
        },

        cancelMic: () => {
          const { recording, mic } = get()
          if (!mic) return
          micTurn++
          recording?.cancel()
          if (mic.phase === 'transcribing') request?.abort()
          if (heard) removeMessage(heard.chatId, heard.messageId)
          heard = null
          set({ mic: null, recording: null })
        },

        stop: () => request?.abort(),

        play: (message) => {
          get().stopPlaying()
          const done = (): void =>
            void set((s) => (s.playingId === message.id ? { playingId: null } : {}))
          if (audioById.has(message.id)) return playMessage(message.id)
          // Câu trả lời khi "Đọc to" đang tắt thì chưa có giọng: nhờ trợ lý đọc.
          if (get().voices.length > 0 && !get().busy) {
            const job = { messageId: message.id, controller: new AbortController() }
            fetching = job
            playMessage(message.id)
            void askAssistant(
              { text: message.content },
              { mode: 'speak', speak: true, voice: get().voice, private: true },
              (event) => {
                if (event.type !== 'audio' || job.controller.signal.aborted) return
                audioById.set(message.id, [...(audioById.get(message.id) ?? []), event.audio])
              },
              job.controller.signal
            )
              .catch(() => undefined)
              .finally(() => {
                // Đọc dở thì lần sau tạo lại từ đầu.
                if (job.controller.signal.aborted) audioById.delete(message.id)
                if (fetching === job) fetching = null
              })
            return
          }
          // Không có giọng tiếng Việt thì im lặng còn hơn đọc bằng giọng tiếng Anh.
          const systemVoice = window.speechSynthesis
            ?.getVoices()
            .find((v) => v.lang.startsWith('vi'))
          if (!systemVoice) return
          const utterance = new SpeechSynthesisUtterance(withoutMarks(message.content))
          utterance.lang = 'vi-VN'
          utterance.voice = systemVoice
          utterance.rate = get().rate
          utterance.onend = done
          utterance.onerror = done
          set({ playingId: message.id })
          window.speechSynthesis.speak(utterance)
        },

        stopPlaying: () => {
          if (!get().playingId) return
          fetching?.controller.abort()
          fetching = null
          player?.pause()
          player = null
          window.speechSynthesis?.cancel()
          set({ playingId: null })
        }
      }
    },
    {
      name: 'vnsearch-assistant',
      // Không giữ lịch sử trò chuyện: chỉ lưu tuỳ chọn, và xoá lịch sử mà bản trước đã ghi.
      version: 1,
      migrate: (stored) => {
        const { chats: _, ...options } = stored as Record<string, unknown>
        return options
      },
      partialize: (s) => ({
        aiMode: s.aiMode,
        speak: s.speak,
        voice: s.voice,
        rate: s.rate
      })
    }
  )
)
