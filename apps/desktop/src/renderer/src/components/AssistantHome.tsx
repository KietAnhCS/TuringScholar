import type { JSX } from 'react'
import AssistantStatus from './assistant/AssistantStatus'
import ChatThread from './assistant/ChatThread'
import Composer from './assistant/Composer'
import NewTabPage from './NewTabPage'
import SearchResultList from './SearchResultList'
import { useAssistantStore, visibleChat } from '../store/assistantStore'
import { useSearchViewStore } from '../store/searchViewStore'
import { useTabStore } from '../store/tabStore'
import { TuringMark } from './icons'

/** Trang chủ: hỏi AI hoặc tìm thường, cùng một ô nhập. */
function AssistantHome(): JSX.Element {
  const query = useSearchViewStore((s) => s.query)
  const requestId = useSearchViewStore((s) => s.requestId)
  const incognito = useTabStore(
    (s) => s.tabs.find((tab) => tab.id === s.activeTabId)?.incognito ?? false
  )
  const chat = useAssistantStore((s) => visibleChat(s, incognito))
  const view = useAssistantStore((s) => s.view)

  let content: JSX.Element
  if (query) content = <SearchResultList key={`${requestId}|${query}`} />
  else if (view === 'explore') content = <NewTabPage />
  else if (chat) {
    content = (
      <div className="flex h-full flex-col">
        <div className="min-h-0 flex-1 overflow-y-auto">
          <ChatThread chat={chat} />
        </div>
        <div className="mx-auto w-full max-w-3xl shrink-0 px-6 pb-5">
          <Composer key={chat.id} autoFocus />
          <AssistantStatus />
        </div>
      </div>
    )
  } else content = <Welcome />

  return <div className="h-full bg-surface">{content}</div>
}

function Welcome(): JSX.Element {
  const aiMode = useAssistantStore((s) => s.aiMode)

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex min-h-full max-w-3xl flex-col items-center justify-center px-4 sm:px-6 pb-[14vh] pt-10">
        <div className="mb-7 flex items-center gap-3.5">
          <TuringMark className="h-10 w-10 shrink-0 text-muted" />
          <h1 className="font-display text-[26px] font-semibold leading-tight text-ink">
            {aiMode ? 'Mình giúp gì cho bạn hôm nay?' : 'Bạn muốn tìm gì?'}
          </h1>
        </div>
        <Composer autoFocus suggestions />
        <AssistantStatus />
      </div>
    </div>
  )
}

export default AssistantHome
