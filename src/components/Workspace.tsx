import { useStore } from '../store'
import Sidebar from './Sidebar'
import Editor from './Editor'
import AiPanel from './AiPanel'
import ChapterHistoryPanel from './ChapterHistoryPanel'
import { Icon } from './Common'

/** 写作视图：工具栏 +（卷/章树 · 编辑区 · AI 面板） */
export default function Workspace() {
  const story = useStore((s) => s.story)
  const chapterTitle = useStore((s) => s.chapterTitle)
  const focusMode = useStore((s) => s.focusMode)
  const setFocusMode = useStore((s) => s.setFocusMode)
  const fontSize = useStore((s) => s.fontSize)
  const setFontSize = useStore((s) => s.setFontSize)

  if (!story) return null

  return (
    <div className="animate-fade flex h-full min-w-0 flex-col bg-[var(--bg)] text-[var(--text)]">
      {/* 工具栏 */}
      <header className="glass sticky top-0 z-20 flex h-12 shrink-0 items-center justify-between border-b border-[var(--border)] px-4">
        <div className="flex min-w-0 items-center gap-2.5 text-sm">
          <span className="truncate font-semibold">{story.title}</span>
          {chapterTitle && (
            <>
              <span className="text-[var(--dim)] opacity-50">/</span>
              <span className="truncate text-[var(--dim)]">{chapterTitle}</span>
            </>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {/* 字号调节 */}
          <div className="flex items-center rounded-lg border border-[var(--border)]">
            <button
              onClick={() => setFontSize(fontSize - 1)}
              title="减小字号"
              className="flex h-7 w-7 items-center justify-center text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
            >
              A-
            </button>
            <span className="w-7 text-center text-[10px] tabular-nums text-[var(--dim)]">{fontSize}</span>
            <button
              onClick={() => setFontSize(fontSize + 1)}
              title="增大字号"
              className="flex h-7 w-7 items-center justify-center text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
            >
              A+
            </button>
          </div>

          {/* 沉浸模式 */}
          <button
            onClick={() => setFocusMode(true)}
            title="沉浸模式（Esc 退出）"
            className="flex h-8 items-center gap-1.5 rounded-lg border border-[var(--border)] px-3 text-xs text-[var(--dim)] transition-all hover:border-[var(--accent)] hover:text-[var(--accent)]"
          >
            <Icon name="minimize" size={13} />
            沉浸
          </button>
        </div>
      </header>

      <div className="flex min-h-0 flex-1">
        {!focusMode && <Sidebar />}
        <Editor />
        {!focusMode && <AiPanel />}
      </div>
      {/* 章节历史版本面板（fixed 覆盖层） */}
      <ChapterHistoryPanel />
    </div>
  )
}
