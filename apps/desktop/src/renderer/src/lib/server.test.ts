import { afterEach, describe, expect, it, vi } from 'vitest'
import { MAC_DINH, useSettingsStore } from '../store/settingsStore'
import { askAssistant } from './assistantApi'
import { search } from './searchApi'
import { currentServer, serverOrigin, WRONG_KEY } from './server'

const use = (mayChu: string, maTruyCap = 'ma-bi-mat'): void =>
  useSettingsStore.setState({ tuyChon: { ...MAC_DINH, mayChu, maTruyCap } })

afterEach(() => {
  vi.unstubAllGlobals()
  use('', '')
})

describe('địa chỉ máy chủ', () => {
  it('chỉ nhận https, hoặc http của chính máy này', () => {
    expect(serverOrigin(' ai.vi-du.vn/abc ')).toBe('https://ai.vi-du.vn')
    expect(serverOrigin('https://ai.vi-du.vn:8443')).toBe('https://ai.vi-du.vn:8443')
    expect(serverOrigin('http://localhost:8000')).toBe('http://localhost:8000')
    expect(serverOrigin('http://ai.vi-du.vn')).toBeNull()
    expect(serverOrigin('http://localhost.ke-gian.vn')).toBeNull()
    expect(serverOrigin('javascript:alert(1)')).toBeNull()
  })

  it('để trống thì chạy trên máy này và không gửi mã đi đâu', () => {
    use('')
    expect(currentServer()).toEqual({
      search: 'http://localhost:8080',
      assistant: 'http://127.0.0.1:8090',
      headers: {}
    })
  })

  it('gửi mã kèm cả tìm kiếm và trợ lý', async () => {
    use('https://ai.vi-du.vn')
    const fetch = vi.fn(async (_url: URL | string, _init?: RequestInit) => new Response('{}'))
    vi.stubGlobal('fetch', fetch)
    await search('vàng')
    await askAssistant({ text: 'chào' }, {}, () => undefined, new AbortController().signal)
    const calls = fetch.mock.calls
    expect(String(calls[0][0])).toMatch(/^https:\/\/ai\.vi-du\.vn\/api\/search\?/)
    expect(String(calls[1][0])).toBe('https://ai.vi-du.vn/chat/stream')
    for (const [, init] of calls) expect(init?.headers).toMatchObject({ 'X-Assistant-Key': 'ma-bi-mat' })
  })

  it('nói rõ khi mã sai', async () => {
    use('https://ai.vi-du.vn')
    vi.stubGlobal('fetch', vi.fn(async () => new Response('', { status: 403 })))
    const asked = askAssistant({ text: 'chào' }, {}, () => undefined, new AbortController().signal)
    await expect(asked).rejects.toThrow(WRONG_KEY)
  })
})
