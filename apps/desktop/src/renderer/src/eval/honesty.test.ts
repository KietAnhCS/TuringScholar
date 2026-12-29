/** Chạy code thật của ứng dụng trên trình duyệt giả: nói "đã" thì phải đã làm. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { AssistantEvent } from '../lib/assistantApi'
import type { ChatMessage } from '../store/assistantStore'
import { fakeBrowser, type Fault } from './fakeBrowser'

const A = 'https://a.vn/1'
const B = 'https://b.vn/2'
const GOOGLE = 'https://www.google.com/search?q=x'

let events: AssistantEvent[] = []
let requests: Record<string, unknown>[] = []

/** Máy chủ giả: trả các sự kiện đã soạn; đọc to thì trả một tiếng rỗng. */
const server = async (_url: string, init?: RequestInit): Promise<Response> => {
  if (!init?.body) return new Response('{"voices":[]}')
  const body = JSON.parse(String(init.body)) as Record<string, unknown>
  requests.push(body)
  const reply = body.mode === 'speak' ? [{ type: 'audio', audio: 'AA==' }] : events
  return new Response(reply.map((e) => JSON.stringify(e)).join('\n'))
}

async function start(faults: Record<string, Fault> = {}) {
  vi.resetModules()
  requests = []
  const browser = fakeBrowser(faults)
  const kept = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => void kept.set(k, v),
    removeItem: (k: string) => void kept.delete(k)
  })
  vi.stubGlobal('navigator', { onLine: true })
  vi.stubGlobal('fetch', vi.fn(server))
  vi.stubGlobal('Audio', class {
    onended = (): void => undefined
    pause = (): void => undefined
    play = async (): Promise<void> => this.onended()
  })
  vi.stubGlobal('window', Object.assign(globalThis, { __TAURI_INTERNALS__: {}, browser: browser.api, win: {} }))
  const { useTabStore } = await import('../store/tabStore')
  const { useAssistantStore } = await import('../store/assistantStore')
  useTabStore.getState().init()
  await Promise.resolve()
  const last = (): ChatMessage => useAssistantStore.getState().chats[0].messages.at(-1) as ChatMessage
  const ask = async (...given: AssistantEvent[]): Promise<ChatMessage> => {
    events = given
    await useAssistantStore.getState().ask('câu lệnh')
    return last()
  }
  return { browser, ask, last, store: useAssistantStore }
}

const open = (url: string, others: { url: string; say: string }[] = []): AssistantEvent => ({
  type: 'action', name: 'open_url', args: { url, others }, say: `Đã mở ${url}.`
})
const act = (name: string, say = '', args = {}): AssistantEvent => ({ type: 'action', name, args, say })

beforeEach(() => void vi.useRealTimers())

describe('a report is only made from what happened', () => {
  it('says so after the page has loaded, and reads that sentence aloud', async () => {
    const { ask, browser } = await start()
    const m = await ask(open(A))
    expect(browser.log).toEqual([{ url: A, ok: true }])
    expect(m.content).toBe(`Đã mở ${A}.`)
    expect(m.opened?.url).toBe(A)
    expect(requests.at(-1)).toMatchObject({ mode: 'speak', text: m.content, private: true })
  })

  it('never shows the sentence before the page is there', async () => {
    const { ask, store } = await start({ [A]: 'network' })
    const seen: string[] = []
    store.subscribe((s) => seen.push(s.chats[0]?.messages.at(-1)?.content ?? ''))
    // Máy chủ cũ còn gửi kèm câu soạn sẵn: cũng không được hiện.
    await ask(open(A), { type: 'reply', reply: `Đã mở ${A}.`, asking: false })
    expect(seen.filter((text) => text.includes('Đã mở'))).toEqual([])
  })

  it.each<[Fault, string]>([
    ['network', 'chưa mở được'], [404, '404'], [503, '503'], ['download', 'tệp tải về']
  ])('admits that a page failed: %s', async (fault, words) => {
    const { ask } = await start({ [A]: fault })
    const m = await ask(open(A), act('scroll_down', 'Đã cuộn xuống.'))
    expect(m.content).toContain(words)
    expect(m.content).not.toContain('Đã')
    expect(m.opened).toBeUndefined()
  })

  it.each<[Fault, string]>([['deaf', 'chưa mở được'], ['hang', 'chưa mở được'], ['slow', 'tải chậm']])(
    'does not trust an address that merely changed: %s',
    async (fault, words) => {
      const { ask } = await start({ [A]: fault })
      vi.useFakeTimers()
      const answer = ask(open(A))
      await vi.advanceTimersByTimeAsync(11_000)
      const m = await answer
      expect(m.content).toContain(words)
      expect(m.content).not.toContain('Đã mở')
    }
  )

  it('goes on to the next page, then to Google', async () => {
    const others = [{ url: B, say: 'Đã mở bài B.' }, { url: GOOGLE, say: 'Mình tìm trên Google.' }]
    const first = await start({ [A]: 404 })
    expect((await first.ask(open(A, others))).content).toBe('Đã mở bài B.')
    expect(first.browser.active().url).toBe(B)
    const second = await start({ [A]: 'network', [B]: 500 })
    expect((await second.ask(open(A, others))).content).toBe('Mình tìm trên Google.')
    const none = await start({ [A]: 'network', [B]: 500, [GOOGLE]: 'network' })
    expect((await none.ask(open(A, others))).content).toContain('không trang nào mở được')
  })

  it('stops at once when the machine is offline', async () => {
    const { ask, browser } = await start({ [A]: 'network' })
    vi.stubGlobal('navigator', { onLine: false })
    expect((await ask(open(A, [{ url: B, say: '' }]))).content).toContain('mất mạng')
    expect(browser.log).toHaveLength(1)
  })

  it('waits for the page before playing, and tells both halves apart', async () => {
    const { ask, browser } = await start()
    browser.page.hasVideo = false
    const m = await ask(open(A), act('media_play', 'Đã phát.'))
    expect(browser.log[0].ok).toBe(true)
    expect(m.content).toBe(`Đã mở ${A}. Trang này không có video hay nhạc nào.`)
  })

  it('tells what was done before Stop', async () => {
    const { ask, last, store } = await start({ [B]: 'hang' })
    const answer = ask(open(A), open(B))
    await vi.waitFor(() => expect(last().opened?.url).toBe(A))
    store.getState().stop()
    await answer
    expect(last().content).toBe(`Đã dừng. Trước đó: Đã mở ${A}.`)
  })

  it('checks tabs as well', async () => {
    const { ask, browser } = await start()
    expect((await ask(act('new_tab', 'Đã mở tab mới.'))).content).toBe('Đã mở tab mới.')
    browser.api.closeTab = async () => undefined
    vi.useFakeTimers()
    const answer = ask(act('close_tab', 'Đã đóng tab.'))
    await vi.advanceTimersByTimeAsync(3000)
    expect((await answer).content).toContain('chưa thấy tab thay đổi')
  })
})

describe('shows where the answer comes from', () => {
  const VANG = 'https://vov.vn/gia-vang'
  const cite = (quote: string, terms: string[]) => ({ source: 1, title: 'Giá vàng', url: VANG, date: '', quote, terms })
  const answer: AssistantEvent[] = [
    { type: 'cite', citations: [cite('Vàng miếng SJC bán ra 135,5 triệu đồng/lượng.', ['135,5']), cite('Vàng nhẫn bán ra 135,3 triệu đồng/lượng.', ['135,3'])] },
    { type: 'reply', reply: 'Vàng miếng 135,5; nhẫn 135,3. [1] [1]', asking: false }
  ]
  /** Trang thật chỉ có chữ `text`. */
  const withText = async (text: string) => {
    const app = await start()
    const { useFindStore } = await import('../store/findStore')
    app.browser.api.findInPage = async (_id, wanted) =>
      void setTimeout(() => useFindStore.getState().nhanKetQua(1, text.includes(wanted) ? 1 : 0), 5)
    return { ...app, find: useFindStore }
  }

  it('opens that very article and marks the part asked for', async () => {
    const { ask, browser, find } = await withText('Vàng miếng SJC bán ra 135,5 triệu đồng/lượng. Vàng nhẫn bán ra 135,3 triệu đồng/lượng.')
    await ask(...answer)
    expect((await ask(act('show_source'))).content).toContain('tô sáng “Vàng miếng SJC')
    expect(browser.active().url).toBe(VANG)
    expect((await ask(act('show_source', '', { about: 'vàng nhẫn' }))).content).toContain('tô sáng “Vàng nhẫn')
    expect(find.getState()).toMatchObject({ open: true, matches: 1 })
    expect(browser.log).toHaveLength(1) // đã ở đúng bài thì không tải lại
  })

  it('answers and shows in one turn, falling back to the number', async () => {
    const { ask, browser } = await withText('SJC: 135,5')
    const m = await ask(answer[0], { ...answer[1], then: { name: 'show_source', args: { about: '' } } } as AssistantEvent)
    expect(m.content).toContain('nhẫn 135,3. [1] [1]')
    expect(m.content).toContain('tô sáng “135,5”')
    expect(m.opened?.url).toBe(VANG)
    expect(browser.active().url).toBe(VANG)
  })

  it('admits it when the page no longer has the passage', async () => {
    const { ask, find } = await withText('trang đã đổi')
    await ask(...answer)
    expect((await ask(act('show_source'))).content).toContain('không thấy đúng đoạn đó')
    expect(find.getState().open).toBe(false)
  }, 20_000)
})

it('sends what "that article" means', async () => {
  const { ask } = await start()
  const page = (url: string) => ({ title: url, url }) as never
  const cite = { source: 2, title: 'B', url: B, date: '', quote: '', terms: [] }
  await ask(
    { type: 'results', query: 'x', results: [page(A), page(B)] },
    { type: 'cite', citations: [cite] },
    { type: 'reply', reply: 'Có. [2]', asking: false }
  )
  await ask(act('scroll_down', 'x'))
  const state = (): Record<string, { url: string }[]> => requests.filter((r) => r.state).at(-1)?.state as never
  await ask({ type: 'results', query: 'y', results: [] }, { type: 'reply', reply: 'Không có.', asking: false })
  expect(state().named.map((p) => p.url)).toEqual([B]) // "cuộn xuống" không làm quên bài đang nói
  expect(state().list.map((p) => p.url)).toEqual([A, B])
  await ask({ type: 'reply', reply: 'Chào.', asking: false })
  expect(state()).toMatchObject({ named: [], list: [], opened: [] }) // lần tìm rỗng xoá danh sách cũ
})
