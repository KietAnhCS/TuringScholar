import { useTabStore, type TabInfo } from '../store/tabStore'

/** Hết hạn này mà trang chưa tải xong thì không nói "đã mở". */
const PAGE_MS = 10_000
/** Hạn chung khi phải thử nhiều trang thay nhau. */
const CHAIN_MS = 25_000

type Code =
  | 'offline' | 'load_failed' | 'timeout' | 'not_found' | 'server'
  | 'aborted' | 'blocked_url' | 'closed' | 'restricted'

export interface Outcome {
  status: 'done' | 'unknown' | 'failed' | 'cancelled'
  code?: Code
  http?: number
  /** Trang thật sự đang hiện. */
  page?: { title: string; url: string }
}

/** Những lỗi mà mở trang khác có thể giúp được. */
const TRY_NEXT = new Set<Code | undefined>(['load_failed', 'timeout', 'not_found', 'server'])

const tabOf = (id: string): TabInfo | undefined =>
  useTabStore.getState().tabs.find((tab) => tab.id === id)

/** Đợi tới khi `ready` đúng; luôn gỡ đăng ký trước khi trả về. */
export function until(
  ready: () => boolean,
  ms: number,
  signal: AbortSignal
): Promise<'ready' | 'timeout' | 'stopped'> {
  return new Promise((resolve) => {
    if (signal.aborted) return resolve('stopped')
    if (ready()) return resolve('ready')
    const end = (how: 'ready' | 'timeout' | 'stopped'): void => {
      clearTimeout(timer)
      unsubscribe()
      signal.removeEventListener('abort', stop)
      resolve(how)
    }
    const stop = (): void => end('stopped')
    const timer = setTimeout(() => end('timeout'), ms)
    const unsubscribe = useTabStore.subscribe(() => ready() && end('ready'))
    signal.addEventListener('abort', stop)
  })
}

function judge(tab: TabInfo): Outcome {
  const { phase, http, error } = tab.nav
  if (phase === 'failed') {
    const code = error === 'aborted' || error === 'blocked_url' ? error : 'load_failed'
    return { status: 'failed', code: code === 'load_failed' && !navigator.onLine ? 'offline' : code }
  }
  if (http === 404 || http === 410) return { status: 'failed', code: 'not_found', http }
  if (http >= 500) return { status: 'failed', code: 'server', http }
  const page = { title: tab.title, url: tab.url }
  if (http === 401 || http === 403 || http === 429) return { status: 'done', code: 'restricted', http, page }
  return { status: 'done', page }
}

/**
 * Chạy `start` rồi đợi một lượt tải MỚI của thẻ `id` kết thúc. Địa chỉ đúng hay
 * `loading` tắt đều không phải bằng chứng: cả hai có thể đúng khi trang chưa mở.
 */
export async function load(
  id: string,
  start: () => Promise<unknown>,
  signal: AbortSignal,
  before = tabOf(id)?.nav.seq ?? 0,
  ms = PAGE_MS
): Promise<Outcome> {
  if (signal.aborted) return { status: 'cancelled' }
  let seen = tabOf(id) !== undefined
  await start()
  const how = await until(
    () => {
      const tab = tabOf(id)
      seen ||= tab !== undefined
      if (!tab) return seen // thẻ mới chưa kịp hiện khác với thẻ đã bị đóng
      return tab.nav.seq > before && (tab.nav.phase === 'done' || tab.nav.phase === 'failed')
    },
    ms,
    signal
  )
  const tab = tabOf(id)
  if (how === 'stopped') return { status: 'cancelled' }
  if (!tab) return { status: 'failed', code: 'closed' }
  if (how === 'ready') return judge(tab)
  return tab.nav.seq > before && tab.nav.phase === 'shown'
    ? { status: 'unknown', code: 'timeout', page: { title: tab.title, url: tab.url } }
    : { status: 'failed', code: navigator.onLine ? 'timeout' : 'offline' }
}

/** Thử lần lượt từng địa chỉ tới khi có trang mở được. `at`: địa chỉ đã dùng cuối cùng. */
export async function openFirst(
  urls: string[],
  open: (url: string) => Promise<{ id: string; start: () => Promise<unknown>; before?: number }>,
  signal: AbortSignal
): Promise<Outcome & { at: number }> {
  const deadline = Date.now() + CHAIN_MS
  let at = 0
  for (;;) {
    const { id, start, before } = await open(urls[at])
    const ms = Math.min(PAGE_MS, Math.max(0, deadline - Date.now()))
    const outcome = await load(id, start, signal, before, ms)
    const next = outcome.status === 'failed' && TRY_NEXT.has(outcome.code) && at + 1 < urls.length
    if (!next || Date.now() >= deadline) return { ...outcome, at }
    at++
  }
}
