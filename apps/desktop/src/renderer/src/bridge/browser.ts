import { invoke, read, send, subscribe } from './ipc'
import type { FindResult, PageAction, PageContent, TabsSnapshot } from './types'

export const browserApi = {
  listTabs: (): Promise<TabsSnapshot> => read('browser_list_tabs'),
  newTab: (url?: string, incognito?: boolean): Promise<string> =>
    invoke('browser_new_tab', { url, incognito }),
  closeTab: (id: string): Promise<void> => invoke('browser_close_tab', { id }),
  switchTab: (id: string): Promise<void> => invoke('browser_switch_tab', { id }),
  navigate: (id: string, url: string): Promise<void> => invoke('browser_navigate', { id, url }),
  reload: (id: string): Promise<void> => invoke('browser_reload', { id }),
  print: (id: string): Promise<void> => invoke('browser_print', { id }),
  setZoom: (id: string, factor: number): Promise<void> =>
    invoke('browser_set_zoom', { id, factor }),
  findInPage: (id: string, text: string, forward: boolean, findNext: boolean): Promise<void> =>
    invoke('browser_find_in_page', { id, text, forward, findNext }),
  stopFindInPage: (id: string): Promise<void> => invoke('browser_stop_find_in_page', { id }),
  readPage: (id: string): Promise<PageContent> => invoke('browser_read_page', { id }),
  pageAction: (id: string, action: PageAction): Promise<boolean> =>
    invoke('browser_page_action', { id, action }),
  setPanelWidth: (px: number): void => send('browser_set_panel_width', { px }),
  setOverlay: (active: boolean): void => send('browser_set_overlay', { active }),
  onTabsChanged: (callback: (snapshot: TabsSnapshot) => void): (() => void) =>
    subscribe('browser:tabs', callback),
  onShortcut: (callback: (name: string) => void): (() => void) =>
    subscribe('browser:shortcut', callback),
  onFoundInPage: (callback: (result: FindResult) => void): (() => void) =>
    subscribe('browser:foundInPage', callback)
}

export type BrowserApi = typeof browserApi
