// Thay preload của Electron. index.html nạp tệp này TRƯỚC main.tsx.
import { browserApi } from './browser'
import { downloadsApi } from './downloads'
import { isWeb, webBrowserApi, webDownloadsApi, webWindowApi } from './web'
import { windowApi } from './win'

const web = isWeb()
window.browser = web ? webBrowserApi : browserApi
window.downloads = web ? webDownloadsApi : downloadsApi
window.win = web ? webWindowApi : windowApi
