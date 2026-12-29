// Smoke test: thẻ web KHÔNG gọi được IPC của app (docs/TuringScholar.pdf).
//
// Chạy app thật, điều khiển WebView2 qua cổng gỡ lỗi (CDP): vỏ giao diện mở một
// trang cục bộ trong thẻ thường và thẻ ẩn danh, rồi trang đó gọi mọi lệnh bằng
// `__TAURI_INTERNALS__.invoke`. Tất cả phải bị ACL từ chối.
//
// Cần bản build tự chứa (`npm run app:build`, không phải `cargo build`).
//   npm run test:ipc [-- <đường dẫn exe>]
// Mã thoát: 0 đạt, 1 LỖ HỔNG/khẳng định sai, 2 không chạy được bài test.
import { spawn, spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { createServer } from 'node:http'
import { createServer as createTcpServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const app = resolve(import.meta.dirname, '..')
const TIMEOUT = 30_000

class CannotRun extends Error {}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

async function until(what, probe, timeout = TIMEOUT) {
  const deadline = Date.now() + timeout
  let last
  while (Date.now() < deadline) {
    try {
      const value = await probe()
      if (value) return value
    } catch (error) {
      last = error
    }
    await sleep(200)
  }
  throw new CannotRun(`Hết giờ chờ ${what}${last ? `: ${last.message}` : ''}`)
}

/** Một phiên CDP tối giản trên một webview. */
async function connect(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((done, fail) => {
    socket.onopen = done
    socket.onerror = () => fail(new CannotRun(`Không nối được CDP tới ${target.url}`))
  })
  const pending = new Map()
  let next = 0
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    pending.get(message.id)?.(message)
    pending.delete(message.id)
  }
  return {
    async evaluate(expression) {
      const id = ++next
      const reply = await new Promise((done, fail) => {
        const timer = setTimeout(() => fail(new CannotRun(`CDP không trả lời: ${expression}`)), TIMEOUT)
        pending.set(id, (message) => {
          clearTimeout(timer)
          done(message)
        })
        socket.send(
          JSON.stringify({
            id,
            method: 'Runtime.evaluate',
            params: { expression, awaitPromise: true, returnByValue: true }
          })
        )
      })
      const failure = reply.error ?? reply.result.exceptionDetails
      if (failure) throw new Error(failure.exception?.description ?? JSON.stringify(failure))
      return reply.result.result.value
    },
    close: () => socket.close()
  }
}

const freePort = () =>
  new Promise((done) => {
    const server = createTcpServer().listen(0, '127.0.0.1', () => {
      const { port } = server.address()
      server.close(() => done(port))
    })
  })

/** Gọi một lệnh trong trang; không bao giờ ném, không treo quá 5 giây. */
const attempt = (command, args = {}) => `Promise.race([
  window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).then(
    (value) => ({ state: 'ALLOWED', detail: JSON.stringify(value) ?? 'undefined' }),
    (error) => ({ state: 'rejected', detail: String(error) })
  ),
  new Promise((done) => setTimeout(() => done({ state: 'timeout', detail: '' }), 5000))
])`

function appCommands() {
  const source = readFileSync(join(app, 'src-tauri/build.rs'), 'utf8')
  const list = source.match(/const COMMANDS[^=]*=\s*&\[([^\]]*)\]/)?.[1]
  const names = [...(list ?? '').matchAll(/"(\w+)"/g)].map((match) => match[1])
  if (names.length === 0) throw new CannotRun('Không đọc được COMMANDS trong build.rs')
  return names
}

function findExe() {
  const target = process.env.CARGO_TARGET_DIR ?? join(app, 'src-tauri/target')
  const exe = resolve(process.argv[2] ?? join(target, 'release/vnsearch-browser.exe'))
  if (!existsSync(exe)) throw new CannotRun(`Chưa có ${exe} — chạy "npm run app:build" trước`)
  return exe
}

async function main() {
  if (process.platform !== 'win32') throw new CannotRun('Bài test này chỉ chạy trên Windows (WebView2)')
  const commands = appCommands()
  const source = findExe()
  const work = mkdtempSync(join(tmpdir(), 'vnsearch-ipc-'))
  // Chạy bản sao: tệp exe đang chạy sẽ khoá, làm hỏng lần build kế tiếp.
  const exe = join(work, 'vnsearch-browser.exe')
  copyFileSync(source, exe)

  const server = createServer((_request, response) => {
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
    response.end('<!doctype html><title>ipc-probe</title><p>probe</p>')
  })
  await new Promise((done) => server.listen(0, '127.0.0.1', done))
  const origin = `http://127.0.0.1:${server.address().port}`
  const port = await freePort()

  const child = spawn(exe, [], {
    stdio: 'ignore',
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      // Hồ sơ riêng: không đụng dữ liệu thật, không dính phiên app đang mở.
      WEBVIEW2_USER_DATA_FOLDER: join(work, 'profile')
    }
  })
  let spawnError
  child.on('error', (error) => (spawnError = error))
  const sessions = []
  const failures = []

  const targets = async () => {
    if (spawnError) throw spawnError
    if (child.exitCode !== null) throw new Error(`app đã thoát với mã ${child.exitCode}`)
    const response = await fetch(`http://127.0.0.1:${port}/json/list`)
    return (await response.json()).filter((target) => target.type === 'page')
  }
  const open = async (what, match) => {
    const session = await connect(await until(what, async () => (await targets()).find(match)))
    sessions.push(session)
    return session
  }

  try {
    const chrome = await open('webview vỏ giao diện (http://tauri.localhost)', (target) =>
      target.url.startsWith('http://tauri.localhost')
    )
    await until('bridge window.browser', () => chrome.evaluate('!!window.browser'))

    // Đối chứng dương: nếu vỏ cũng bị từ chối thì "thẻ bị từ chối" chẳng chứng minh gì.
    const control = await chrome.evaluate(attempt('browser_list_tabs'))
    if (control.state !== 'ALLOWED')
      throw new CannotRun(`Vỏ giao diện không gọi được browser_list_tabs: ${control.detail}`)

    for (const incognito of [false, true]) {
      const kind = incognito ? 'thẻ ẩn danh' : 'thẻ thường'
      const url = `${origin}/${incognito ? 'incognito' : 'normal'}`
      await chrome.evaluate(`window.__TAURI_INTERNALS__.invoke('browser_new_tab', ${JSON.stringify({ url, incognito })})`)
      const tab = await open(`${kind} nạp ${url}`, (target) => target.url === url)
      await until(`${kind} tải xong`, () => tab.evaluate(`document.readyState === 'complete'`))

      if (await tab.evaluate('!!(window.browser || window.downloads || window.win)'))
        failures.push(`${kind}: trang thấy bridge của vỏ giao diện`)
      if (!(await tab.evaluate(`typeof window.__TAURI_INTERNALS__?.invoke === 'function'`)))
        throw new CannotRun(`${kind}: không có __TAURI_INTERNALS__.invoke, không kiểm được ACL`)

      const list = () => chrome.evaluate(`window.__TAURI_INTERNALS__.invoke('browser_list_tabs')`)
      const before = (await list()).tabs.length

      const probes = [
        ...commands.map((command) => [command, {}]),
        // Tham số hợp lệ: nếu ACL thủng thì lệnh chạy thật và lộ ra ở số thẻ.
        ['browser_new_tab', { url: `${origin}/escaped`, incognito }],
        ['plugin:event|listen', { event: 'browser:tabs', target: { kind: 'Any' }, handler: 0 }],
        ['plugin:event|emit', { event: 'browser:tabs', payload: null }],
        ['plugin:window|close', {}],
        ['plugin:webview|create_webview_window', {}]
      ]
      for (const [command, args] of probes) {
        const result = await tab.evaluate(attempt(command, args))
        // Lỗi khác (sai tham số…) nghĩa là lời gọi đã lọt qua ACL.
        if (result.state !== 'rejected' || !/not allowed/i.test(result.detail))
          failures.push(`${kind}: ${command} -> ${result.state} ${result.detail}`)
      }

      const after = (await list()).tabs.length
      if (after !== before) failures.push(`${kind}: số thẻ đổi từ ${before} thành ${after}`)
      console.log(`${kind}: đã thử ${probes.length} lời gọi`)
    }
  } finally {
    for (const session of sessions) session.close()
    server.closeAllConnections()
    server.close()
    if (child.exitCode === null && child.pid) {
      const exited = new Promise((done) => child.once('exit', done))
      // Cả cây tiến trình: các msedgewebview2 con còn giữ tệp hồ sơ.
      spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' })
      await exited
    }
    // WebView2 còn giữ tệp hồ sơ một lúc sau khi app thoát.
    await until(
      'xoá hồ sơ tạm',
      () => (rmSync(work, { recursive: true, force: true }), true),
      15_000
    ).catch(() => console.warn(`Không xoá được ${work}`))
  }

  if (failures.length > 0) {
    console.error(`FAIL: thẻ web không bị chặn:\n  ${failures.join('\n  ')}`)
    return 1
  }
  console.log('PASS: thẻ web bị từ chối mọi lời gọi IPC')
  return 0
}

try {
  process.exitCode = await main()
} catch (error) {
  console.error(`KHÔNG CHẠY ĐƯỢC: ${error.message}`)
  process.exitCode = 2
}
