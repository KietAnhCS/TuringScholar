import type { PageAction, PageContent } from '../bridge/types'
import { isWeb } from '../bridge/web'
import { useBookmarkStore } from '../store/bookmarkStore'
import { useFindStore } from '../store/findStore'
import { usePagesStore } from '../store/pagesStore'
import { useSidePanelStore } from '../store/sidePanelStore'
import { useSearchViewStore } from '../store/searchViewStore'
import { HOME_URL, useTabStore, type TabInfo } from '../store/tabStore'
import { useZoomStore } from '../store/zoomStore'
import { load, openFirst, until, type Outcome } from './execute'
import { hostOf } from './site'
import { linkToQuote, phrases, pickCitation, type Citation } from './citations'
import type { PageRef } from './sessionState'

/** Lệnh do máy chủ trợ lý gửi về. Tên khớp `services/assistant/laptop/commands.py`. */
export interface BrowserCommand {
  name: string
  args: Record<string, unknown>
  /** Câu báo khi đã làm xong. */
  say?: string
}

/** Việc đã xảy ra thật, và câu nói đúng về nó. */
export interface Report {
  status: Outcome['status']
  say: string
  /** Trang vừa mở. */
  page?: { title: string; url: string }
}

const PAGE_ACTIONS = new Set([
  'scroll_down', 'scroll_up', 'scroll_top', 'scroll_bottom', 'media_play', 'media_pause'
])
const MAX_TIMER_SECONDS = 24 * 3600
const NO_PAGE = 'Bạn chưa mở trang web nào.'

const sleep = (ms: number): Promise<void> => new Promise((done) => window.setTimeout(done, ms))

function activeTab(): TabInfo | undefined {
  const { tabs, activeTabId } = useTabStore.getState()
  return tabs.find((tab) => tab.id === activeTabId)
}

/** Trang web đang xem; `null` khi đang ở trang chủ. */
export function openPage(): { title: string; url: string } | null {
  const tab = activeTab()
  return tab && tab.url !== HOME_URL ? { title: tab.title, url: tab.url } : null
}

function safeUrl(value: unknown): string | null {
  try {
    const url = new URL(String(value))
    return url.protocol === 'https:' || url.protocol === 'http:' ? url.href : null
  } catch {
    return null
  }
}

const words = (text: string): string[] =>
  text.normalize('NFC').toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? []

/** Liên kết có nhiều chữ trùng nhất với điều người dùng nói; không đủ giống thì `null`. */
export function bestLink(
  links: PageContent['links'],
  wanted: string
): PageContent['links'][number] | null {
  const target = new Set(words(wanted))
  if (target.size === 0) return null
  let best: PageContent['links'][number] | null = null
  let bestScore = 0
  for (const link of links) {
    const have = new Set(words(link.text))
    const shared = [...target].filter((word) => have.has(word)).length
    // Cùng số chữ trùng thì ưu tiên liên kết ngắn hơn, tức là sát ý hơn.
    const score = shared / target.size - have.size * 0.001
    if (shared / target.size >= 0.6 && score > bestScore) {
      best = link
      bestScore = score
    }
  }
  return best
}

/** Các video trên trang kết quả YouTube, đúng thứ tự hiện, mỗi video một lần. */
export function videosOf(links: PageContent['links']): PageContent['links'] {
  const videos = new Map<string, PageContent['links'][number]>()
  for (const link of links) {
    const url = URL.canParse(link.url) ? new URL(link.url) : null
    const id = url?.hostname.endsWith('youtube.com') && url.pathname === '/watch' ? url.searchParams.get('v') : null
    if (!id) continue
    const known = videos.get(id)
    // Ảnh bìa chỉ mang chữ "3:45"; tên video nằm ở liên kết sau.
    if (!known || /^[\d:\s]*$/.test(known.text)) videos.set(id, { text: link.text, url: `https://www.youtube.com/watch?v=${id}` })
  }
  return [...videos.values()]
}

const failed = (say: string): Report => ({ status: 'failed', say })

/** Câu nói đúng với điều đã thấy, thay cho "Đã mở". */
function explain(outcome: Outcome, url: string): string {
  const site = hostOf(url) || 'trang này'
  switch (outcome.code) {
    case 'offline':
      return 'Máy đang mất mạng nên mình chưa mở được trang.'
    case 'timeout':
      return outcome.status === 'unknown'
        ? `${site} đang tải chậm, mình chưa thấy tải xong.`
        : `Mình chờ mãi mà ${site} chưa hiện gì nên chưa mở được.`
    case 'not_found':
      return `${site} báo lỗi ${outcome.http}: trang này không còn nữa.`
    case 'server':
      return `${site} đang bị lỗi máy chủ (mã ${outcome.http}) nên chưa mở được.`
    case 'aborted':
      return `${site} dừng tải giữa chừng, có thể đó là một tệp tải về.`
    case 'blocked_url':
      return 'Địa chỉ này không được phép mở.'
    case 'closed':
      return 'Tab đã bị đóng trước khi trang tải xong.'
    default:
      return `Mình chưa mở được ${site}.`
  }
}

function report(outcome: Outcome, url: string, say: string): Report {
  const { status, code, http, page } = outcome
  if (status === 'cancelled') return { status, say: '' }
  if (status !== 'done') return { status, say: explain(outcome, url), page }
  const note = code === 'restricted' ? ` Nhưng trang đang chặn hoặc đòi đăng nhập (mã ${http}).` : ''
  return { status, say: say + note, page }
}

interface Candidate {
  url: string
  say: string
}

/**
 * Mở ở thẻ đang xem để "quay lại" đưa về đúng chỗ cũ, và giữ cuộc trò chuyện ở bảng bên.
 * Có nhiều địa chỉ thì trang hỏng sẽ nhường cho trang kế.
 */
async function open(pages: Candidate[], signal: AbortSignal, newTab = false): Promise<Report> {
  const tabs = useTabStore.getState()
  usePagesStore.getState().dong()
  if (isWeb()) {
    // Trình duyệt thường không cho biết tab kia có mở được không.
    await tabs.navigate(pages[0].url)
    return { status: 'unknown', say: `Mình đã gửi lệnh mở ${hostOf(pages[0].url)} ở tab khác của trình duyệt.` }
  }
  let id = newTab ? undefined : activeTab()?.id
  const outcome = await openFirst(
    pages.map((page) => page.url),
    async (url) => {
      if (id) {
        const target = id
        return { id, start: () => window.browser.navigate(target, url) }
      }
      id = await tabs.newTab(url, activeTab()?.incognito)
      return { id, start: async () => undefined, before: 0 }
    },
    signal
  )
  useSidePanelStore.getState().openPanel('ai')
  const used = pages[outcome.at]
  const result = report(outcome, used.url, used.say)
  return result.status === 'failed' && outcome.at > 0 && outcome.code !== 'offline'
    ? { ...result, say: `Mình đã thử ${outcome.at + 1} trang mà không trang nào mở được.` }
    : result
}

/** Các trang thay thế máy chủ gửi kèm; bỏ địa chỉ lạ và địa chỉ trùng. */
function candidates(first: string, say: string, others: unknown): Candidate[] {
  const pages = [{ url: first, say }]
  for (const other of Array.isArray(others) ? others.slice(0, 3) : []) {
    const url = safeUrl(other?.url)
    if (url && !pages.some((page) => page.url === url)) pages.push({ url, say: String(other.say ?? '') })
  }
  return pages
}

async function waitForPage(signal: AbortSignal): Promise<void> {
  await sleep(500)
  for (let i = 0; i < 60 && activeTab()?.loading && !signal.aborted; i++) await sleep(250)
  await sleep(500)
}

/** Chữ của trang đang mở, đợi trang tải xong. */
export async function readPage(
  signal: AbortSignal
): Promise<{ title: string; url: string; text: string }> {
  if (isWeb()) throw new Error('Đọc trang chỉ dùng được trong ứng dụng, không dùng được trên trình duyệt.')
  await waitForPage(signal)
  let tab = activeTab()
  if (!tab || tab.url === HOME_URL) throw new Error(NO_PAGE)
  let page = await window.browser.readPage(tab.id)
  if (page.text.length < 200) {
    await sleep(1500) // trang vẽ bằng JavaScript thường hiện chữ muộn
    tab = activeTab() ?? tab
    page = await window.browser.readPage(tab.id)
  }
  return { title: tab.title, url: tab.url, text: page.text }
}

/** Tô sáng chuỗi đầu tiên tìm thấy trên trang và cuộn tới đó. Trả về chuỗi ấy, hoặc `null`. */
async function mark(tabId: string, wanted: string[], signal: AbortSignal): Promise<string | null> {
  const find = useFindStore.getState()
  // Nhiều trang vẽ chữ muộn, nên thử lại vài lượt.
  for (let round = 0; round < 3 && !signal.aborted; round++) {
    for (const text of wanted) {
      find.datLai()
      find.datTuKhoa(tabId, text)
      for (let i = 0; i < 5 && !signal.aborted; i++) {
        await sleep(100)
        if (useFindStore.getState().matches > 0) {
          find.moO() // có ô tìm thì người dùng bấm X là hết tô sáng
          return text
        }
      }
    }
    await sleep(700)
  }
  find.dongO(tabId)
  return null
}

const withoutHash = (url: string): string => url.split('#')[0].replace(/\/$/, '')

interface Context {
  /** Danh sách của lần tìm gần nhất trong cuộc trò chuyện. */
  results: PageRef[]
  /** Đoạn gốc của câu trả lời đang được nhắc tới. */
  citations?: Citation[]
  remind: (label: string) => void
  signal: AbortSignal
}

/** Thực hiện một lệnh và chỉ báo xong khi đã thấy kết quả. */
export async function runCommand(
  { name, args, say = '' }: BrowserCommand,
  { results, citations = [], remind, signal }: Context
): Promise<Report> {
  const store = useTabStore.getState()
  const tab = activeTab()
  const page = openPage()
  const done: Report = { status: 'done', say }

  if (PAGE_ACTIONS.has(name)) {
    if (!tab || !page) return failed(NO_PAGE)
    const worked = await window.browser.pageAction(tab.id, name as PageAction)
    if (name === 'media_play' && worked) return (await isPlaying(tab.id, signal)) ? done : failed('Mình đã bấm phát nhưng trang chưa chịu phát.')
    if (worked) return done
    return failed(name.startsWith('media') ? 'Trang này không có video hay nhạc nào.' : 'Trang không cuộn thêm được nữa.')
  }

  /** Lệnh làm thẻ đang xem tải một trang khác. */
  const reloadWith = async (start: () => Promise<unknown>): Promise<Report> => {
    if (!tab) return failed(NO_PAGE)
    if (isWeb()) {
      await start()
      return done // trình duyệt thường không báo lượt tải
    }
    const outcome = await load(tab.id, start, signal)
    return report(outcome, activeTab()?.url ?? '', say)
  }

  switch (name) {
    case 'tell':
      return done
    case 'open_url': {
      const url = safeUrl(args.url)
      if (!url) return failed('Địa chỉ trang web không hợp lệ.')
      return open(candidates(url, say, args.others), signal, args.new_tab === true)
    }
    case 'open_result': {
      const url = safeUrl(results[Number(args.number) - 1]?.url)
      if (!url) {
        return failed(
          results.length > 0
            ? `Lần tìm gần nhất chỉ có ${results.length} kết quả.`
            : 'Chưa có kết quả tìm kiếm nào để mở.'
        )
      }
      return open([{ url, say }], signal)
    }
    case 'show_source': {
      const about = String(args.about ?? '')
      const citation = pickCitation(citations, about)
      if (!citation) {
        if (!tab || !page || !about) return failed('Mình chưa trích bài nào để tô sáng.')
        const found = await mark(tab.id, [about], signal)
        return found ? { ...done, say: `Đã tô sáng “${found}” trên trang.` } : failed(`Mình không thấy “${about}” trên trang này.`)
      }
      const url = safeUrl(citation.url)
      if (!url) return failed('Địa chỉ bài báo không hợp lệ.')
      if (isWeb()) return open([{ url: linkToQuote(citation), say: '' }], signal)
      const title = `bài “${citation.title}”`
      let result: Report = { status: 'done', say: '', page: { title: citation.title, url } }
      if (!page || withoutHash(page.url) !== withoutHash(url)) {
        result = await open([{ url, say: '' }], signal)
        if (result.status === 'failed' || result.status === 'cancelled') return result
      }
      const id = activeTab()?.id
      const found = id ? await mark(id, phrases(citation, about), signal) : null
      if (signal.aborted) return { status: 'cancelled', say: '' }
      const short = found && found.length > 90 ? `${found.slice(0, 90)}…` : found
      return {
        ...result,
        say: short
          ? `Đã mở ${title} và tô sáng “${short}”.`
          : `Đã mở ${title}, nhưng mình không thấy đúng đoạn đó trên trang để tô sáng.`
      }
    }
    case 'media_speed': {
      if (!tab || !page) return failed(NO_PAGE)
      const worked = await window.browser.pageAction(tab.id, `media_speed_${Number(args.rate)}`)
      return worked ? done : failed('Trang này không có video hay nhạc nào.')
    }
    case 'open_video': {
      if (!tab || !page) return failed(NO_PAGE)
      let videos: PageContent['links'] = []
      // Danh sách hiện dần sau khi trang tải xong.
      for (let i = 0; i < 8 && videos.length < Number(args.number) && !signal.aborted; i++) {
        if (i > 0) await sleep(700)
        videos = videosOf((await window.browser.readPage(tab.id)).links)
      }
      if (signal.aborted) return { status: 'cancelled', say: '' }
      const video = videos[Number(args.number) - 1]
      if (!video) return failed(videos.length ? `Trang này chỉ có ${videos.length} video.` : 'Mình không thấy danh sách video nào trên trang này.')
      return open([{ url: video.url, say: `Đã mở video “${video.text.slice(0, 120)}”.` }], signal)
    }
    case 'open_link': {
      if (!tab || !page) return failed(NO_PAGE)
      const link = bestLink((await window.browser.readPage(tab.id)).links, String(args.text ?? ''))
      const url = safeUrl(link?.url)
      if (!link || !url) return failed(`Mình không thấy liên kết nào giống “${String(args.text ?? '')}” trên trang này.`)
      return open([{ url, say: `Đã mở “${link.text.slice(0, 120)}”.` }], signal)
    }
    case 'back':
      if (!store.canGoBack()) return failed('Không còn trang nào trước đó.')
      return leaveHomePanel(await reloadWith(store.goBack))
    case 'forward':
      if (!store.canGoForward()) return failed('Không có trang nào phía sau.')
      return leaveHomePanel(await reloadWith(store.goForward))
    case 'home':
      useSearchViewStore.getState().clear()
      usePagesStore.getState().dong()
      return leaveHomePanel(await reloadWith(() => store.navigate(HOME_URL)))
    case 'reload':
      if (!page) return failed(NO_PAGE)
      return reloadWith(async () => store.reload())
    case 'new_tab': {
      // Không qua `store.newTab()`: hàm đó mở cuộc trò chuyện mới, làm mất câu trả lời đang hiện.
      const id = await window.browser.newTab(HOME_URL, tab?.incognito)
      return leaveHomePanel(await seen(() => useTabStore.getState().activeTabId === id))
    }
    case 'close_tab':
      if (!tab || store.tabs.length < 2) return failed('Đây là tab cuối cùng, đóng nó là tắt luôn ứng dụng nên mình giữ lại.')
      await store.closeTab(tab.id)
      return seen(() => !useTabStore.getState().tabs.some((t) => t.id === tab.id))
    case 'switch_tab':
    case 'next_tab':
    case 'previous_tab': {
      const count = store.tabs.length
      const at = store.tabs.findIndex((t) => t.id === store.activeTabId)
      const target =
        name === 'switch_tab'
          ? store.tabs[Number(args.number) - 1]
          : count > 1
            ? store.tabs[(at + (name === 'next_tab' ? 1 : count - 1)) % count]
            : undefined
      if (!target) return failed(count === 1 ? 'Bạn chỉ đang mở một tab.' : `Bạn chỉ đang mở ${count} tab.`)
      await store.switchTab(target.id)
      return seen(() => useTabStore.getState().activeTabId === target.id)
    }
    case 'zoom_in':
    case 'zoom_out':
    case 'zoom_reset': {
      if (!page) return failed(NO_PAGE)
      const zoom = useZoomStore.getState()
      ;({ zoom_in: zoom.zoomIn, zoom_out: zoom.zoomOut, zoom_reset: zoom.reset })[name]()
      return done
    }
    case 'bookmark': {
      if (!page) return failed(NO_PAGE)
      const bookmarks = useBookmarkStore.getState()
      if (bookmarks.isBookmarked(page.url)) return { ...done, say: 'Trang này đã có trong dấu trang rồi.' }
      bookmarks.toggleBookmark(page.url, page.title)
      return done
    }
    case 'history':
    case 'settings':
      usePagesStore.getState().mo(name)
      return done
    case 'downloads':
      usePagesStore.getState().dong()
      useSidePanelStore.getState().openPanel('downloads')
      return done
    case 'full_screen':
      window.win.toggleFullScreen()
      return done
    case 'print':
      if (!tab || !page) return failed(NO_PAGE)
      await window.browser.print(tab.id)
      return done
    case 'timer': {
      const seconds = Number(args.seconds)
      if (!(seconds > 0 && seconds <= MAX_TIMER_SECONDS)) return failed('Mình chỉ hẹn giờ được tối đa 24 tiếng.')
      window.setTimeout(() => remind(String(args.label ?? '')), seconds * 1000)
      return done
    }
    default:
      return failed('Phiên bản ứng dụng này chưa làm được việc đó.')
  }

  /** Đợi thanh tab đổi đúng như lệnh. */
  async function seen(ready: () => boolean): Promise<Report> {
    const how = await until(ready, 2000, signal)
    if (how === 'stopped') return { status: 'cancelled', say: '' }
    return how === 'ready' ? done : failed('Mình đã gửi lệnh nhưng chưa thấy tab thay đổi.')
  }
}

/** `play()` có thể bị trang từ chối mà không báo, nên phải nhìn xem có gì đang chạy không. */
async function isPlaying(tabId: string, signal: AbortSignal): Promise<boolean> {
  for (let i = 0; i < 8 && !signal.aborted; i++) {
    await sleep(750)
    if (await window.browser.pageAction(tabId, 'media_playing')) return true
  }
  return false
}

/** Về trang chủ thì cuộc trò chuyện đã nằm giữa màn hình, không cần thêm bảng bên. */
function leaveHomePanel(result: Report): Report {
  if (!openPage() && useSidePanelStore.getState().open === 'ai') useSidePanelStore.getState().closePanel()
  return result
}

/** Hai tiếng bíp ngắn, không cần tệp âm thanh. */
export function beep(): void {
  const audio = new AudioContext()
  for (const at of [0, 0.35]) {
    const tone = audio.createOscillator()
    const volume = audio.createGain()
    tone.frequency.value = 880
    volume.gain.setValueAtTime(0.2, audio.currentTime + at)
    volume.gain.exponentialRampToValueAtTime(0.001, audio.currentTime + at + 0.3)
    tone.connect(volume).connect(audio.destination)
    tone.start(audio.currentTime + at)
    tone.stop(audio.currentTime + at + 0.3)
  }
  window.setTimeout(() => void audio.close(), 1000)
}
