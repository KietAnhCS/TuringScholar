import { SilenceDetector } from './silence'

/** Ghi âm rồi trả về WAV 16 kHz mono (base64) — đúng định dạng hai bộ nhận dạng cần. */
export interface Recording {
  stop: () => Promise<string>
  cancel: () => void
  /** Độ to hiện tại (RMS, 0..1) để vẽ sóng âm. */
  level: () => number
  startedAt: number
}

const SAMPLE_RATE = 16000
const MAX_SECONDS = 30
const TICK_MS = 50

/** `onSpeechEnd` được gọi một lần, khi người dùng ngừng nói hoặc hết 30 giây. */
export async function recordWav(onSpeechEnd: () => void): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
  const recorder = new MediaRecorder(stream)
  const chunks: Blob[] = []
  recorder.ondataavailable = (e) => chunks.push(e.data)
  recorder.start()

  const context = new AudioContext()
  const analyser = context.createAnalyser()
  analyser.fftSize = 1024
  context.createMediaStreamSource(stream).connect(analyser)
  const samples = new Float32Array(analyser.fftSize)
  const startedAt = performance.now()
  const detector = new SilenceDetector()
  let level = 0

  const timer = window.setInterval(() => {
    analyser.getFloatTimeDomainData(samples)
    level = Math.sqrt(samples.reduce((sum, x) => sum + x * x, 0) / samples.length)
    const now = performance.now()
    if (detector.push(level, now) || now - startedAt >= MAX_SECONDS * 1000) {
      window.clearInterval(timer)
      onSpeechEnd()
    }
  }, TICK_MS)

  const release = (): void => {
    window.clearInterval(timer)
    stream.getTracks().forEach((track) => track.stop())
    void context.close().catch(() => undefined)
  }

  return {
    startedAt,
    level: () => level,
    cancel: release,
    stop: () =>
      new Promise((resolve, reject) => {
        recorder.onstop = () => {
          release()
          toWav(new Blob(chunks)).then(resolve, reject)
        }
        recorder.stop()
      })
  }
}

async function toWav(blob: Blob): Promise<string> {
  const context = new AudioContext({ sampleRate: SAMPLE_RATE })
  const audio = await context.decodeAudioData(await blob.arrayBuffer())
  await context.close()

  const samples = audio.getChannelData(0).subarray(0, SAMPLE_RATE * MAX_SECONDS)
  const view = new DataView(new ArrayBuffer(44 + samples.length * 2))
  const text = (offset: number, value: string): void => {
    for (let i = 0; i < value.length; i++) view.setUint8(offset + i, value.charCodeAt(i))
  }
  text(0, 'RIFF')
  view.setUint32(4, 36 + samples.length * 2, true)
  text(8, 'WAVEfmt ')
  view.setUint32(16, 16, true)
  view.setUint16(20, 1, true) // PCM
  view.setUint16(22, 1, true) // mono
  view.setUint32(24, SAMPLE_RATE, true)
  view.setUint32(28, SAMPLE_RATE * 2, true)
  view.setUint16(32, 2, true)
  view.setUint16(34, 16, true)
  text(36, 'data')
  view.setUint32(40, samples.length * 2, true)
  samples.forEach((s, i) => view.setInt16(44 + i * 2, Math.max(-1, Math.min(1, s)) * 0x7fff, true))

  let binary = ''
  new Uint8Array(view.buffer).forEach((byte) => (binary += String.fromCharCode(byte)))
  return btoa(binary)
}
