import type { JSX } from 'react'
import AssistantStatus from './assistant/AssistantStatus'
import ChatThread from './assistant/ChatThread'
import Composer from './assistant/Composer'
import { useAssistantStore, visibleChat } from '../store/assistantStore'
import { useTabStore } from '../store/tabStore'

/** Bảng "Hỏi AI" bên phải: cùng cuộc trò chuyện với trang chủ, dùng khi đang xem một trang web. */
function AskAiPanel(): JSX.Element {
  const incognito = useTabStore(
    (s) => s.tabs.find((tab) => tab.id === s.activeTabId)?.incognito ?? false
  )
  const chat = useAssistantStore((s) => visibleChat(s, incognito))
  return (
    <div className="flex h-full flex-col">
      <div className="min-h-0 flex-1 overflow-y-auto">
        {chat ? (
          <ChatThread chat={chat} narrow />
        ) : (
          <p className="px-6 py-10 text-center text-[14px] leading-relaxed text-muted">
            Hỏi về trang đang xem hoặc ra lệnh: “tóm tắt trang này”, “cuộn xuống”, “quay lại”, “mở YouTube”.
          </p>
        )}
      </div>
      <div className="shrink-0 p-3">
        <Composer variant="panel" />
        <AssistantStatus />
      </div>
    </div>
  )
}

export default AskAiPanel
