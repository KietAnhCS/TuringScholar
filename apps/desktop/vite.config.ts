import { resolve } from 'node:path'
import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

const root = resolve(import.meta.dirname, 'src/renderer')

// Chỉ khi chạy dev server: plugin React chèn một đoạn script nội tuyến (HMR) mà
// `script-src 'self'` sẽ chặn. Bản build giữ nguyên CSP trong index.html.
const devCsp: Plugin = {
  name: 'dev-csp',
  apply: 'serve',
  transformIndexHtml: (html) =>
    html.replace("script-src 'self'", "script-src 'self' 'unsafe-inline'")
}

export default defineConfig({
  root,
  plugins: [react(), tailwindcss(), devCsp],
  resolve: { alias: { '@renderer': resolve(root, 'src') } },
  clearScreen: false,
  // 5173: origin mà backend và trợ lý Python đã cho phép.
  server: { port: 5173, strictPort: true },
  build: { outDir: resolve(import.meta.dirname, 'dist'), emptyOutDir: true }
})
