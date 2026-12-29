import { create } from 'zustand'
import { historyApi } from '../lib/localData'
import type { SearchFilters } from '../lib/searchApi'
import { useSettingsStore } from './settingsStore'
import { useTabStore } from './tabStore'

/** Các tab dưới thanh tìm kiếm: mọi kết quả, chỉ bài báo, bảng xếp hạng, lịch hội nghị. */
export type SearchMode = 'web' | 'papers' | 'venues' | 'events'

interface SearchViewState {
  query: string | null
  mode: SearchMode
  requestId: number
  runSearch: (query: string) => void
  refresh: () => void
  setMode: (mode: SearchMode) => void
  /** Năm, hạng, PDF và thứ tự; loại kết quả do tab chọn. */
  filters: Omit<SearchFilters, 'kind'>
  setFilters: (filters: Partial<Omit<SearchFilters, 'kind'>>) => void
  clear: () => void
}

export const useSearchViewStore = create<SearchViewState>((set) => ({
  query: null,
  mode: 'web',
  requestId: 0,

  /**
   * Một truy vấn MỚI luôn quay về tab Web.
   *
   * Vì sao không giữ nguyên tab đang mở: người dùng gõ một truy vấn mới là
   * đang bắt đầu một việc khác. Giữ họ ở tab Hội nghị hay Xếp hạng có thể cho ra một bảng
   * rỗng và họ sẽ tưởng máy tìm kiếm không có kết quả nào.
   *
   * Đổi tab vẫn giữ nguyên truy vấn, nên chuyển qua lại không mất gì.
   */
  runSearch: (query) => {
    const trimmed = query.trim()
    // Every submission is a new request, including retrying the same query after a backend rebuild.
    set((state) => ({ query: trimmed || null, mode: 'web', requestId: state.requestId + 1 }))

    if (!trimmed) {
      return
    }

    // Ghi truy vấn vào lịch sử trên máy, để lần sau ô địa chỉ gợi ý lại được.
    //
    // Hai điều kiện chặn, cùng bộ luật với lịch sử ghé thăm:
    //   1. thẻ đang mở là thẻ ẩn danh   -> không ghi
    //   2. người dùng tắt lưu lịch sử   -> tôn trọng lựa chọn đó
    const tabStore = useTabStore.getState()
    const tabHienTai = tabStore.tabs.find((tab) => tab.id === tabStore.activeTabId)
    const anDanh = tabHienTai?.incognito === true
    if (anDanh || !useSettingsStore.getState().tuyChon.luuLichSu) {
      return
    }
    void historyApi.recordSearch(trimmed, 0)
  },

  // Reload must refresh the internal search view without recording another history entry.
  refresh: () => set((state) => (state.query ? { requestId: state.requestId + 1 } : state)),

  setMode: (mode) => set({ mode }),

  filters: {},
  setFilters: (filters) => set((state) => ({ filters: { ...state.filters, ...filters } })),

  clear: () => set({ query: null, mode: 'web', filters: {} })
}))
