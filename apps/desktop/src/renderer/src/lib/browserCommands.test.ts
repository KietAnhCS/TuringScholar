import { beforeEach, describe, expect, it, vi } from 'vitest'

const tabs = vi.hoisted(() => ({
  tabs: [{ id: 't1', url: 'https://a.vn/', title: 'A', loading: false, incognito: false, nav: { seq: 1, phase: 'done', http: 200, error: '' } }],
  activeTabId: 't1',
  newTab: vi.fn(async () => undefined),
  closeTab: vi.fn(async () => undefined),
  goBack: vi.fn(async () => tabs.load()),
  /** Một lượt tải xong ngay. */
  load: (): void => void (tabs.tabs[0].nav.seq += 1),
  canGoBack: vi.fn(() => true)
}))
vi.mock('../store/tabStore', () => ({
  HOME_URL: 'vnsearch://home',
  useTabStore: { getState: () => tabs, subscribe: () => () => undefined }
}))
vi.mock('../store/searchViewStore', () => ({ useSearchViewStore: { getState: () => ({ clear: vi.fn() }) } }))
vi.mock('../store/zoomStore', () => ({ useZoomStore: { getState: () => ({}) } }))
vi.mock('../store/bookmarkStore', () => ({ useBookmarkStore: { getState: () => ({}) } }))
vi.mock('../store/sidePanelStore', () => ({
  useSidePanelStore: { getState: () => ({ open: null, openPanel: vi.fn(), closePanel: vi.fn() }) }
}))
vi.mock('../bridge/web', () => ({ isWeb: () => false }))

import { bestLink, runCommand, videosOf } from './browserCommands'

const context = { results: [{ title: 'x', url: 'https://ket-qua.vn/1' } as never], remind: vi.fn(), signal: new AbortController().signal }
const navigate = vi.fn(async (_id: string, _url: string) => tabs.load())
/** Câu giải thích khi không làm được, `null` khi xong. */
const run = async (name: string, args: Record<string, unknown> = {}): Promise<string | null> => {
  const { status, say } = await runCommand({ name, args }, context)
  return status === 'done' ? null : say
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.stubGlobal('window', { setTimeout, browser: { navigate, pageAction: vi.fn(async () => true) } })
})

describe('assistant browser commands', () => {
  it('opens only http pages', async () => {
    expect(await run('open_url', { url: 'https://vnexpress.net/' })).toBeNull()
    expect(navigate).toHaveBeenCalledWith('t1', 'https://vnexpress.net/')
    expect(await run('open_url', { url: 'javascript:alert(1)' })).toContain('không hợp lệ')
    expect(await run('open_url', { url: 'file:///C:/Windows/win.ini' })).toContain('không hợp lệ')
    expect(navigate).toHaveBeenCalledTimes(1)
  })

  it('opens a numbered result and says when there is none', async () => {
    expect(await run('open_result', { number: 1 })).toBeNull()
    expect(navigate).toHaveBeenCalledWith('t1', 'https://ket-qua.vn/1')
    expect(await run('open_result', { number: 5 })).toContain('chỉ có 1')
  })

  it('goes back only when there is a page to go back to', async () => {
    expect(await run('back')).toBeNull()
    tabs.canGoBack.mockReturnValueOnce(false)
    expect(await run('back')).toContain('Không còn')
    expect(tabs.goBack).toHaveBeenCalledTimes(1)
  })

  it('never closes the last tab', async () => {
    expect(await run('close_tab')).toContain('tab cuối cùng')
    expect(tabs.closeTab).not.toHaveBeenCalled()
  })

  it('refuses commands it does not know', async () => {
    expect(await run('delete_everything')).toContain('chưa làm được')
  })
})

it('picks the link that matches what was said', () => {
  const links = [
    { text: 'Tỷ giá USD hôm nay tăng mạnh', url: 'https://a.vn/1' },
    { text: 'Tỷ giá', url: 'https://a.vn/2' },
    { text: 'Bóng đá', url: 'https://a.vn/3' }
  ]
  expect(bestLink(links, 'tỷ giá')?.url).toBe('https://a.vn/2')
  expect(bestLink(links, 'tỷ giá usd hôm nay')?.url).toBe('https://a.vn/1')
  expect(bestLink(links, 'thời tiết đà lạt')).toBeNull()
})

it('lists each YouTube video once, by its title', () => {
  const links = [
    { text: 'Trang chủ', url: 'https://www.youtube.com/' },
    { text: '3:45', url: 'https://www.youtube.com/watch?v=a&t=1' },
    { text: 'Sóng Gió', url: 'https://www.youtube.com/watch?v=a' },
    { text: 'Hồng Nhan', url: 'https://www.youtube.com/watch?v=b&list=x' },
    { text: 'giả', url: 'https://evil.vn/watch?v=c' }
  ]
  expect(videosOf(links)).toEqual([
    { text: 'Sóng Gió', url: 'https://www.youtube.com/watch?v=a' },
    { text: 'Hồng Nhan', url: 'https://www.youtube.com/watch?v=b' }
  ])
})
