import { describe, expect, it, vi } from 'vitest'
import { applyEvent, finish, useAssistantStore, type ChatMessage } from './assistantStore'
import { readLines, type AssistantEvent } from '../lib/assistantApi'
import { SilenceDetector } from '../lib/silence'

// persist chỉ gắn vào store khi có localStorage, và phải có trước lúc nạp store.
vi.hoisted(() => {
  const disk = new Map<string, string>()
  globalThis.localStorage = {
    getItem: (key: string) => disk.get(key) ?? null,
    setItem: (key: string, value: string) => void disk.set(key, value),
    removeItem: (key: string) => void disk.delete(key)
  } as Storage
  // Môi trường node không có window, persist đọc window.localStorage.
  Object.assign(globalThis, { window: globalThis })
})
vi.mock('./tabStore', () => ({ useTabStore: { getState: () => ({ tabs: [], activeTabId: null }) } }))
vi.mock('./searchViewStore', () => ({ useSearchViewStore: {} }))
vi.mock('./settingsStore', () => ({ useSettingsStore: {} }))

const pending: ChatMessage = { id: 'm', role: 'assistant', content: '', pending: true, steps: [] }

describe('voice turn progress', () => {
  it('times each step and keeps the search query', () => {
    let m = applyEvent(pending, { type: 'stage', stage: 'thinking' }, 1000)
    m = applyEvent(m, { type: 'stage', stage: 'searching', query: 'giá vàng' }, 3000)
    expect(m.steps).toEqual([
      { stage: 'thinking', startedAt: 1000, ms: 2000 },
      { stage: 'searching', startedAt: 3000 }
    ])
    expect(m.query).toBe('giá vàng')
    expect(finish(m, 3500).steps?.[1].ms).toBe(500)
  })

  it('collects the passages behind each mark', () => {
    const cited = (source: number): AssistantEvent => ({
      type: 'cite',
      citations: [{ source, title: 't', url: 'https://a.vn', date: '', quote: 'q', terms: [] }]
    })
    let m = applyEvent(pending, cited(2), 1)
    m = applyEvent(m, { type: 'delta', text: 'Có. [2]' }, 1)
    m = applyEvent(m, cited(1), 1)
    m = applyEvent(m, { type: 'reply', reply: 'Có. [2] Hết. [1]', asking: false }, 1)
    expect(m.citations?.map((c) => c.source)).toEqual([2, 1])
  })

  it('keeps a finished answer when a later step fails', () => {
    const answered = applyEvent(pending, { type: 'reply', reply: 'Có.', asking: false }, 1)
    expect(finish(answered, 2, 'lỗi')).toMatchObject({ content: 'Có.', pending: false })
    expect(finish(pending, 2, 'lỗi')).toMatchObject({ content: 'lỗi', failed: true })
  })
})

it('keeps no chat history, and drops what an older version saved', () => {
  const { partialize, migrate } = useAssistantStore.persist.getOptions()
  expect(partialize?.(useAssistantStore.getState())).not.toHaveProperty('chats')
  expect(migrate?.({ chats: [{ id: 'old' }], aiMode: true }, 0)).toEqual({ aiMode: true })
})

it('joins stream lines split in the middle of a Vietnamese character', async () => {
  const bytes = new TextEncoder().encode('{"a":"ế"}\n{"b":1}')
  const body = new ReadableStream<Uint8Array>({
    start(c) {
      c.enqueue(bytes.slice(0, 7))
      c.enqueue(bytes.slice(7))
      c.close()
    }
  })
  const lines: string[] = []
  for await (const line of readLines(body)) lines.push(line)
  expect(lines).toEqual(['{"a":"ế"}', '{"b":1}'])
})

describe('silence detection', () => {
  const feed = (detector: SilenceDetector, level: number, from: number, to: number): number | null => {
    for (let t = from; t < to; t += 50) if (detector.push(level, t)) return t
    return null
  }
  it('waits for speech, then stops after a pause', () => {
    const d = new SilenceDetector()
    expect(feed(d, 0.002, 0, 5000)).toBeNull()
    expect(feed(d, 0.1, 5000, 7000)).toBeNull()
    expect(feed(d, 0.002, 7000, 7800)).toBeNull()
    expect(feed(d, 0.1, 7800, 8500)).toBeNull()
    expect(feed(d, 0.002, 8500, 12000)).toBeGreaterThanOrEqual(9500)
  })
})
