import { useEffect, type JSX } from 'react'
import { useAssistantStore } from '../../store/assistantStore'
import { SpinnerIcon } from '../icons'

const RETRY_MS = 5000

/** Báo khi trợ lý chưa chạy và tự hỏi lại tới khi nó sẵn sàng. */
function AssistantStatus(): JSX.Element | null {
  const online = useAssistantStore((s) => s.online)
  const aiMode = useAssistantStore((s) => s.aiMode)
  const checkOnline = useAssistantStore((s) => s.checkOnline)

  useEffect(() => {
    if (online) return undefined
    void checkOnline()
    const timer = window.setInterval(() => void checkOnline(), RETRY_MS)
    return () => window.clearInterval(timer)
  }, [online, checkOnline])

  if (online !== false || !aiMode) return null
  return (
    <p role="status" className="mt-3 flex items-center justify-center gap-2 text-center text-[13px] text-muted">
      <SpinnerIcon className="h-4 w-4 shrink-0 text-brand" />
      Trợ lý AI chưa sẵn sàng. Tắt “Trả lời bằng AI” để tìm kiếm ngay.
    </p>
  )
}

export default AssistantStatus
