import { invoke, read, send, subscribe } from './ipc'

export const windowApi = {
  minimize: (): void => send('win_minimize'),
  close: (): void => send('win_close'),
  toggleFullScreen: (): void => send('win_toggle_full_screen'),
  dragStart: (): void => send('win_drag_start'),
  dragEnd: (): void => send('win_drag_end'),
  newWindow: (incognito = false): void => send('win_new_window', { incognito }),
  isMaximized: (): Promise<boolean> => read('win_is_maximized'),
  toggleMaximize: (): Promise<boolean> => invoke('win_toggle_maximize'),
  onMaximizeChanged: (callback: (maximized: boolean) => void): (() => void) =>
    subscribe('win:maximizeChanged', callback)
}

export type WindowApi = typeof windowApi
