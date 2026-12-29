import type { BrowserApi } from '../bridge/browser'
import type { TabState, TabsSnapshot } from '../bridge/types'

/** Trang hỏng theo cách nào; không ghi gì là mở được. */
export type Fault = 'network' | 'hang' | 'slow' | 'download' | 'deaf' | number

export interface Entry {
  url: string
  ok: boolean
}

const HOME = 'vnsearch://home'

/**
 * Trình duyệt giả thay cho phần Rust, để chạy code thật của ứng dụng và biết trang
 * nào THẬT SỰ đã mở. `deaf`: nhận lệnh mà không làm gì, đúng kiểu lỗi cần bắt.
 */
export function fakeBrowser(faults: Record<string, Fault> = {}): {
  api: BrowserApi
  log: Entry[]
  actions: string[]
  active: () => TabState
  page: { links: { text: string; url: string }[]; hasVideo: boolean; plays: boolean }
} {
  const log: Entry[] = []
  const actions: string[] = []
  const page = { links: [] as { text: string; url: string }[], hasVideo: true, plays: true }
  const listeners = new Set<(snapshot: TabsSnapshot) => void>()
  let count = 0
  const make = (incognito: boolean): TabState => ({
    id: `t${++count}`, url: HOME, title: 'Tab mới', loading: false, incognito,
    nav: { seq: 0, phase: 'done', http: 0, error: '' }
  })
  let tabs = [make(false)]
  let activeTabId = tabs[0].id
  const snapshot = (): TabsSnapshot => structuredClone({ tabs, activeTabId })
  const emit = (): void => listeners.forEach((listener) => listener(snapshot()))
  const change = (id: string, next: Partial<TabState>, nav: Partial<TabState['nav']>): void => {
    tabs = tabs.map((t) => (t.id === id ? { ...t, ...next, nav: { ...t.nav, ...nav } } : t))
    emit()
  }

  const visit = (id: string, url: string): void => {
    const fault = faults[url]
    if (fault === 'deaf') return
    const seq = (tabs.find((t) => t.id === id)?.nav.seq ?? 0) + 1
    if (url === HOME) return change(id, { url, title: 'Tab mới', loading: false }, { seq, phase: 'done', http: 0, error: '' })
    change(id, { url, loading: true }, { seq, phase: 'started', http: 0, error: '' }) // địa chỉ đổi TRƯỚC khi tải
    if (fault === 'hang') return
    if (fault === 'slow') return change(id, { title: url }, { phase: 'shown' })
    setTimeout(() => {
      if (tabs.find((t) => t.id === id)?.nav.seq !== seq) return
      const http = typeof fault === 'number' ? fault : 200
      const dead = fault === 'network' || fault === 'download'
      log.push({ url, ok: !dead && (http < 400 || http === 403) })
      change(id, { loading: false, title: `Tiêu đề ${url}` },
        dead ? { phase: 'failed', error: fault === 'download' ? 'aborted' : 'load_failed' } : { phase: 'done', http })
    }, 5)
  }

  const none = async (): Promise<void> => undefined
  const api: BrowserApi = {
    listTabs: async () => snapshot(),
    newTab: async (url, incognito = false) => {
      const tab = make(incognito)
      tabs = [...tabs, tab]
      activeTabId = tab.id
      emit()
      if (url && url !== HOME) visit(tab.id, url)
      return tab.id
    },
    closeTab: async (id) => {
      tabs = tabs.filter((t) => t.id !== id)
      if (activeTabId === id) activeTabId = tabs[0].id
      emit()
    },
    switchTab: async (id) => {
      activeTabId = id
      emit()
    },
    navigate: async (id, url) => visit(id, url),
    reload: async (id) => visit(id, tabs.find((t) => t.id === id)?.url ?? HOME),
    pageAction: async (_id, action) => {
      actions.push(action)
      if (action === 'media_playing') return page.plays
      return action.startsWith('media') ? page.hasVideo : true
    },
    readPage: async () => ({ text: 'nội dung '.repeat(60), links: page.links }),
    print: none, setZoom: none, findInPage: none, stopFindInPage: none,
    setPanelWidth: () => undefined, setOverlay: () => undefined,
    onTabsChanged: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    onShortcut: () => () => undefined,
    onFoundInPage: () => () => undefined
  }
  return { api, log, actions, page, active: () => tabs.find((t) => t.id === activeTabId) as TabState }
}
