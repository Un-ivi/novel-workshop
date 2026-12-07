import { useEffect, useState } from 'react'
import { useStore } from '../store'
import Sidebar from './Sidebar'
import Editor from './Editor'
import AiPanel from './AiPanel'
import ChapterHistoryPanel from './ChapterHistoryPanel'
import { Icon } from './Common'

/** 写作视图：工具栏 +（卷/章树 · 编辑区 · AI 面板）；移动端改为单栏 + 抽屉 */
export default function Workspace() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const chapterTitle = useStore((s) => s.chapterTitle)
  const focusMode = useStore((s) => s.focusMode)
  const setFocusMode = useStore((s) => s.setFocusMode)
  const fontSize = useStore((s) => s.fontSize)
  const setFontSize = useStore((s) => s.setFontSize)
  /** v4.3：移动端抽屉——章节树 / AI 面板 */
  const [mobilePane, setMobilePane] = useState<'chapters' | 'ai' | null>(null)

  // 切换章节后自动收起目录抽屉，回到正文
  useEffect(() => {
    setMobilePane(null)
  }, [chapterId])

  if (!story) return null

  return (
    <div className="animate-fade flex h-full min-w-0 flex-col bg-[var(--bg)] text-[var(--text)]">
      {/* 工具栏 */}
      <header className="glass sticky top-0 z-20 flex h-12 shrink-0 items-center justify-between gap-2 border-b border-[var(--border)] px-4">
        <div className="flex min-w-0 items-center gap-2.5 text-sm">
          {/* 移动端：打开章节目录 */}
          <button
            onClick={() => setMobilePane('chapters')}
            aria-label="章节目录"
            className="flex h-8 shrink-0 items-center gap-1 rounded-lg border border-[var(--border)] px-2 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)] lg:hidden"
          >
            <Icon name="outline" size={14} />
            目录
          </button>
          <span className="truncate font-semibold">{story.title}</span>
          {chapterTitle && (
            <>
              <span className="hidden text-[var(--dim)] opacity-50 sm:inline">/</span>
              <span className="hidden truncate text-[var(--dim)] sm:inline">{chapterTitle}</span>
            </>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {/* 移动端：打开 AI 面板 */}
          <button
            onClick={() => setMobilePane('ai')}
            aria-label="AI 助手"
            className="flex h-8 items-center gap-1 rounded-lg border border-[var(--border)] px-2.5 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)] lg:hidden"
          >
            <Icon name="spark" size={14} />
            AI
          </button>

          {/* 字号调节（手机屏幕优先让位给正文） */}
          <div className="hidden items-center rounded-lg border border-[var(--border)] sm:flex">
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
            onClick={() => {
              setMobilePane(null)
              setFocusMode(true)
            }}
            title="沉浸模式（Esc 退出）"
            className="flex h-8 items-center gap-1.5 rounded-lg border border-[var(--border)] px-2.5 text-xs text-[var(--dim)] transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] sm:px-3"
          >
            <Icon name="minimize" size={13} />
            <span className="hidden sm:inline">沉浸</span>
          </button>
        </div>
      </header>

      <div className="flex min-h-0 flex-1">
        {!focusMode && <Sidebar />}
        <Editor />
        {!focusMode && <AiPanel />}
      </div>

      {/* 移动端抽屉：章节树 / AI 助手 */}
      {mobilePane && (
        <div className="fixed inset-0 z-40 lg:hidden">
          <div className="absolute inset-0 bg-black/45" onClick={() => setMobilePane(null)} />
          {mobilePane === 'chapters' ? (
            <div className="animate-slide-right absolute inset-y-0 left-0 w-[84%] max-w-[320px] overflow-hidden bg-[var(--panel)] shadow-2xl">
              <Sidebar mobile />
            </div>
          ) : (
            <div className="animate-rise absolute inset-x-0 bottom-0 h-[78%] overflow-hidden rounded-t-2xl bg-[var(--panel)] shadow-2xl">
              <AiPanel mobile onClose={() => setMobilePane(null)} />
            </div>
          )}
        </div>
      )}

      {/* 章节历史版本面板（fixed 覆盖层） */}
      <ChapterHistoryPanel />
    </div>
  )
}
