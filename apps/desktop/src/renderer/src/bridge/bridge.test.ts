// Chạy `@tauri-apps/api` thật trên IPC giả: kiểm tra đúng thứ đi qua dây, rồi đối
// chiếu với preload Electron và mã Rust (chỉ đọc).
import { webcrypto } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { browserApi } from './browser'
import { downloadsApi } from './downloads'
import { windowApi } from './win'

type Args = Record<string, unknown>
type Call = [command: string, args: Args]

let calls: Call[] = []
/** Trả lời cho một lệnh; mặc định là `null`. */
let reply: (command: string, args: Args) => unknown

const internals = (): { runCallback: (id: number, data: unknown) => void } =>
  (window as unknown as { __TAURI_INTERNALS__: ReturnType<typeof internals> }).__TAURI_INTERNALS__

const flush = (): Promise<void> => new Promise((done) => setTimeout(done))
const commands = (): Call[] => calls.filter(([command]) => !command.startsWith('plugin:'))
const listens = (): Args[] =>
  calls.filter(([command]) => command === 'plugin:event|listen').map(([, args]) => args)
const unlistens = (): Args[] =>
  calls.filter(([command]) => command === 'plugin:event|unlisten').map(([, args]) => args)

beforeEach(() => {
  calls = []
  reply = (command, args) => (command === 'plugin:event|listen' ? args.handler : null)
  vi.stubGlobal('window', { crypto: webcrypto })
  mockWindows('chrome-2')
  mockIPC((command, args) => {
    calls.push([command, (args ?? {}) as Args])
    return reply(command, (args ?? {}) as Args)
  })
})

afterEach(async () => {
  await flush()
  clearMocks()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

// [lời gọi của renderer, lệnh Rust, tham số đi qua dây]
const cases: [() => unknown, string, Args][] = [
  [() => browserApi.listTabs(), 'browser_list_tabs', {}],
  [() => browserApi.newTab(), 'browser_new_tab', {}],
  [
    () => browserApi.newTab('https://a.vn', true),
    'browser_new_tab',
    { url: 'https://a.vn', incognito: true }
  ],
  [() => browserApi.closeTab('t'), 'browser_close_tab', { id: 't' }],
  [() => browserApi.switchTab('t'), 'browser_switch_tab', { id: 't' }],
  [() => browserApi.navigate('t', 'u'), 'browser_navigate', { id: 't', url: 'u' }],
  [() => browserApi.reload('t'), 'browser_reload', { id: 't' }],
  [() => browserApi.print('t'), 'browser_print', { id: 't' }],
  [() => browserApi.readPage('t'), 'browser_read_page', { id: 't' }],
  [
    () => browserApi.pageAction('t', 'scroll_down'),
    'browser_page_action',
    { id: 't', action: 'scroll_down' }
  ],
  [() => browserApi.setZoom('t', 1.25), 'browser_set_zoom', { id: 't', factor: 1.25 }],
  [
    () => browserApi.findInPage('t', 'x', false, true),
    'browser_find_in_page',
    { id: 't', text: 'x', forward: false, findNext: true }
  ],
  [() => browserApi.stopFindInPage('t'), 'browser_stop_find_in_page', { id: 't' }],
  [() => browserApi.setPanelWidth(360), 'browser_set_panel_width', { px: 360 }],
  [() => browserApi.setOverlay(true), 'browser_set_overlay', { active: true }],
  [() => downloadsApi.list(), 'downloads_list', {}],
  [() => downloadsApi.pause('d'), 'downloads_pause', { id: 'd' }],
  [() => downloadsApi.resume('d'), 'downloads_resume', { id: 'd' }],
  [() => downloadsApi.cancel('d'), 'downloads_cancel', { id: 'd' }],
  [() => downloadsApi.open('d'), 'downloads_open', { id: 'd' }],
  [() => downloadsApi.showInFolder('d'), 'downloads_show_in_folder', { id: 'd' }],
  [() => downloadsApi.remove('d'), 'downloads_remove', { id: 'd' }],
  [() => downloadsApi.clearFinished(), 'downloads_clear_finished', {}],
  [() => downloadsApi.defaultDirectory(), 'downloads_default_directory', {}],
  [() => windowApi.minimize(), 'win_minimize', {}],
  [() => windowApi.close(), 'win_close', {}],
  [() => windowApi.toggleFullScreen(), 'win_toggle_full_screen', {}],
  [() => windowApi.dragStart(), 'win_drag_start', {}],
  [() => windowApi.dragEnd(), 'win_drag_end', {}],
  [() => windowApi.newWindow(), 'win_new_window', { incognito: false }],
  [() => windowApi.newWindow(true), 'win_new_window', { incognito: true }],
  [() => windowApi.isMaximized(), 'win_is_maximized', {}],
  [() => windowApi.toggleMaximize(), 'win_toggle_maximize', {}]
]

/** Đúng như IPC thật: khoá mang giá trị `undefined` bị bỏ khi mã hoá JSON. */
const wire = (args: Args): Args => JSON.parse(JSON.stringify(args)) as Args

describe('lệnh', () => {
  it.each(cases)('%s -> %s', async (run, command, args) => {
    await run()
    expect(commands().map(([name, sent]) => [name, wire(sent)])).toEqual([[command, args]])
  })

  it('trả nguyên kết quả của Rust', async () => {
    reply = () => 'tab-2-1'
    await expect(browserApi.newTab()).resolves.toBe('tab-2-1')
  })

  it('lệnh có kết quả thì reject khi Rust báo lỗi', async () => {
    reply = () => Promise.reject('hỏng')
    await expect(browserApi.navigate('t', 'u')).rejects.toBe('hỏng')
  })

  it('lệnh "gửi rồi quên" không ném, chỉ ghi log', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    reply = () => Promise.reject('bị từ chối')
    expect(windowApi.minimize()).toBeUndefined()
    await flush()
    expect(log).toHaveBeenCalledWith('[ipc] win_minimize:', 'bị từ chối')
  })
})

const events: [(cb: (payload: unknown) => void) => () => void, string][] = [
  [(cb) => browserApi.onTabsChanged(cb), 'browser:tabs'],
  [(cb) => browserApi.onShortcut(cb), 'browser:shortcut'],
  [(cb) => browserApi.onFoundInPage(cb), 'browser:foundInPage'],
  [(cb) => downloadsApi.onChanged(cb), 'downloads:changed'],
  [(cb) => windowApi.onMaximizeChanged(cb), 'win:maximizeChanged']
]

describe('sự kiện', () => {
  it.each(events)('%s: nghe đúng webview, huỷ được', async (on, event) => {
    const callback = vi.fn()
    const off = on(callback)
    expect(typeof off).toBe('function')
    await flush()

    const [listen] = listens()
    expect(listen).toMatchObject({ event, target: { kind: 'Webview', label: 'chrome-2' } })
    const handler = listen.handler as number
    internals().runCallback(handler, { event, id: handler, payload: 'p' })
    expect(callback).toHaveBeenCalledExactlyOnceWith('p')

    off()
    off()
    await flush()
    expect(unlistens()).toEqual([{ event, eventId: handler }])
  })

  it('huỷ trước khi đăng ký xong: không gọi callback, vẫn gỡ phía Rust', async () => {
    let confirm!: () => void
    reply = (command, args) =>
      command === 'plugin:event|listen'
        ? new Promise((done) => (confirm = () => done(args.handler)))
        : null
    const callback = vi.fn()
    const off = browserApi.onShortcut(callback)
    await flush()
    off()
    const handler = listens()[0].handler as number
    internals().runCallback(handler, { payload: 'escape' })
    confirm()
    await flush()
    expect(callback).not.toHaveBeenCalled()
    expect(unlistens()).toEqual([{ event: 'browser:shortcut', eventId: handler }])
  })

  it.each([
    ['browser_list_tabs', () => browserApi.listTabs()],
    ['downloads_list', () => downloadsApi.list()],
    ['win_is_maximized', () => windowApi.isMaximized()]
  ])('%s chờ đăng ký nghe xong mới đọc', async (command, run) => {
    let confirm!: () => void
    reply = (name) =>
      name === 'plugin:event|listen' ? new Promise<number>((done) => (confirm = () => done(1))) : 1
    const off = browserApi.onTabsChanged(() => {})
    const result = run()
    await flush()
    expect(commands()).toEqual([])
    confirm()
    await result
    expect(commands().map(([name]) => name)).toEqual([command])
    off()
  })

  it('đăng ký nghe thất bại không chặn lệnh đọc', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    reply = (command) =>
      command === 'plugin:event|listen' ? Promise.reject('không có quyền') : 'ok'
    const off = browserApi.onTabsChanged(() => {})
    await expect(browserApi.listTabs()).resolves.toBe('ok')
    off()
    await flush()
    expect(log).toHaveBeenCalledWith('[ipc] listen browser:tabs:', 'không có quyền')
  })
})

const root = resolve(import.meta.dirname, '../../../..')
const source = (path: string): string => readFileSync(resolve(root, path), 'utf8')
const all = (text: string, pattern: RegExp): string[] => [...text.matchAll(pattern)].map((m) => m[1])
const camel = (name: string): string => name.replace(/_(\w)/g, (_, c: string) => c.toUpperCase())

describe('đối chiếu', () => {
  // Bản Electron cũ có thể đã bị xoá khỏi máy: khi đó không còn gì để đối chiếu.
  const electronPreload = existsSync(resolve(root, '../../legacy/desktop-app/src/preload/index.ts'))
  it.skipIf(!electronPreload)('cài đúng ba đối tượng với đúng các hàm của preload Electron', async () => {
    await import('./install')
    const preload = source('../../legacy/desktop-app/src/preload/index.ts')
    const keys = (name: string): string[] => {
      const body = preload.split(`const ${name} = {`)[1].split(/\r?\n}/)[0]
      return all(body, /^ {2}(\w+):/gm).sort()
    }
    expect(Object.keys(window.browser).sort()).toEqual(keys('browserApi'))
    expect(Object.keys(window.downloads).sort()).toEqual(keys('downloadsApi'))
    expect(Object.keys(window.win).sort()).toEqual(keys('windowApi'))
  })

  it('tên lệnh và tham số khớp hàm #[tauri::command]', () => {
    const rust = ['tabs', 'navigation', 'find', 'page', 'downloads', 'windows']
      .map((file) => source(`src-tauri/src/${file}.rs`))
      .join('\n')
    const signatures = new Map(
      [...rust.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn (\w+)\s*\(([^)]*)\)/g)].map(
        ([, name, params]) => [
          name,
          // `webview`/`app` do Tauri tiêm vào, JS không gửi.
          all(params, /(\w+)\s*:/g)
            .filter((p) => p !== 'webview' && p !== 'app')
            .map(camel)
            .sort()
        ]
      )
    )
    const used = new Set(cases.map(([, command]) => command))
    expect([...signatures.keys()].sort()).toEqual([...used].sort())
    for (const [, command, args] of cases) {
      const expected = signatures.get(command)!
      // newTab() không tham số: cả hai đều là Option bên Rust.
      if (Object.keys(args).length > 0) expect(Object.keys(args).sort()).toEqual(expected)
    }
  })

  it('mọi lệnh được khai báo trong build.rs và được cấp cho vỏ', () => {
    const used = [...new Set(cases.map(([, command]) => command))].sort()
    const build = source('src-tauri/build.rs').split('const COMMANDS')[1].split('];')[0]
    expect(all(build, /"(\w+)"/g).sort()).toEqual(used)
    const { permissions } = JSON.parse(source('src-tauri/capabilities/chrome.json')) as {
      permissions: string[]
    }
    for (const command of used) {
      expect(permissions).toContain(`allow-${command.replaceAll('_', '-')}`)
    }
  })

  it('types.ts khớp types.rs (tên sự kiện, trường, trạng thái tải)', () => {
    const rust = source('src-tauri/src/types.rs')
    const ts = source('src/renderer/src/bridge/types.ts')
    expect(all(rust, /const EVENT_\w+: &str = "([^"]+)"/g).sort()).toEqual(
      events.map(([, name]) => name).sort()
    )
    for (const name of ['TabState', 'TabsSnapshot', 'FindResult', 'DownloadInfo']) {
      const rustBody = rust.split(`pub struct ${name} {`)[1].split(/\r?\n}/)[0]
      const tsBody = ts.split(`export interface ${name} {`)[1].split(/\r?\n}/)[0]
      expect(all(tsBody, /^ {2}(\w+):/gm)).toEqual(all(rustBody, /pub (\w+):/g).map(camel))
    }
    const variants = rust.split('pub enum DownloadState {')[1].split('}')[0]
    expect(all(ts.split('type DownloadState =')[1].split('\n')[0], /'(\w+)'/g)).toEqual(
      all(variants, /(\w+),/g).map((v) => v.replace(/(?<!^)([A-Z])/g, '_$1').toUpperCase())
    )
  })
})
