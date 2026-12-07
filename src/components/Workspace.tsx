import { useEffect, useState } from 'react'
import { useStore, wordCount } from '../store'
import Sidebar from './Sidebar'
import Editor from './Editor'
import AiPanel from './AiPanel'
import AiFloat from './AiFloat'
import ChapterHistoryPanel from './ChapterHistoryPanel'
import { Icon } from './Common'

/** 写作视图：工具栏 +（卷/章树 · 编辑区 · AI 面板）；移动端改为单栏 + 抽屉 */
export default function Workspace() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const chapterTitle = useStore((s) => s.chapterTitle)
  const content = useStore((s) => s.content)
  const liveWords = wordCount(content)
  const focusMode = useStore((s) => s.focusMode)
  const setFocusMode = useStore((s) => s.setFocusMode)
  const fontSize = useStore((s) => s.fontSize)
  const setFontSize = useStore((s) => s.setFontSize)
  /** v4.3：移动端抽屉（章节树） */
  const [mobilePane, setMobilePane] = useState<'chapters' | null>(null)
  /** v4.4.2：移动端 AI 悬浮窗（替代原来的底部二级页） */
  const [aiFloatOpen, setAiFloatOpen] = useState(false)
  /** 移动端顶栏「⋯」菜单（历史版本/刷新记忆/对比初稿） */
  const [moreMenu, setMoreMenu] = useState(false)

  // 切换章节后自动收起目录抽屉与悬浮窗，回到正文
  useEffect(() => {
    setMobilePane(null)
    setAiFloatOpen(false)
    setMoreMenu(false)
  }, [chapterId])

  // 开始编辑正文时自动收起 AI 悬浮窗，避免遮挡正在输入的内容
  useEffect(() => {
    const onEditing = () => setAiFloatOpen(false)
    window.addEventListener('nw:editor-editing', onEditing)
    return () => window.removeEventListener('nw:editor-editing', onEditing)
  }, [])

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
          {/* 手机端：字数（原底部状态栏已移除） */}
          <span className="text-[10px] tabular-nums text-[var(--dim)] lg:hidden">
            {liveWords.toLocaleString()} 字
          </span>

          {/* 手机端：更多操作菜单 */}
          <div className="relative lg:hidden">
            <button
              onClick={() => setMoreMenu((v) => !v)}
              aria-label="更多操作"
              aria-expanded={moreMenu}
              className={`flex h-8 w-8 items-center justify-center rounded-lg border text-sm transition-colors ${
                moreMenu
                  ? 'border-[var(--accent)] text-[var(--accent)]'
                  : 'border-[var(--border)] text-[var(--dim)]'
              }`}
            >
              ⋯
            </button>
            {moreMenu && (
              <>
                <div className="fixed inset-0 z-30" onClick={() => setMoreMenu(false)} aria-hidden />
                <div className="animate-scale absolute right-0 top-9 z-40 w-40 overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--panel)] p-1 shadow-xl">
                  {[
                    { act: 'history', label: '历史版本' },
                    { act: 'memory', label: '刷新记忆' },
                    { act: 'diff', label: '对比初稿' }
                  ].map((it) => (
                    <button
                      key={it.act}
                      onClick={() => {
                        setMoreMenu(false)
                        window.dispatchEvent(new CustomEvent('nw:editor-action', { detail: it.act }))
                      }}
                      className="flex w-full items-center rounded-lg px-3 py-2 text-left text-xs text-[var(--text)] active:bg-[var(--panel2)]"
                    >
                      {it.label}
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>

          {/* 移动端：打开 AI 悬浮窗 */}
          <button
            onClick={() => setAiFloatOpen((v) => !v)}
            aria-label="AI 助手"
            className={`flex h-8 items-center gap-1 rounded-lg border px-2.5 text-xs transition-colors lg:hidden ${
              aiFloatOpen
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border-[var(--border)] text-[var(--dim)] hover:text-[var(--accent)]'
            }`}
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

          {/* 沉浸模式（手机端不需要，仅桌面显示） */}
          <button
            onClick={() => {
              setMobilePane(null)
              setFocusMode(true)
            }}
            title="沉浸模式（Esc 退出）"
            className="hidden h-8 items-center gap-1.5 rounded-lg border border-[var(--border)] px-2.5 text-xs text-[var(--dim)] transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] lg:flex sm:px-3"
          >
            <Icon name="minimize" size={13} />
            <span className="hidden sm:inline">沉浸</span>
          </button>
        </div>
      </header>

      <div className="flex min-h-0 flex-1 overflow-hidden">
        {!focusMode && <Sidebar />}
        <Editor />
        {!focusMode && <AiPanel />}
      </div>

      {/* 移动端抽屉：章节树 */}
      {mobilePane && (
        <div className="fixed inset-0 z-40 lg:hidden">
          <div className="absolute inset-0 bg-black/45" onClick={() => setMobilePane(null)} />
          <div className="animate-slide-right absolute inset-y-0 left-0 w-[84%] max-w-[320px] overflow-hidden bg-[var(--panel)] shadow-2xl">
            <Sidebar mobile />
          </div>
        </div>
      )}

      {/* 移动端 AI 悬浮窗（不铺满、不挡正文） */}
      <AiFloat open={aiFloatOpen} onClose={() => setAiFloatOpen(false)} />

      {/* 章节历史版本面板（fixed 覆盖层） */}
      <ChapterHistoryPanel />
    </div>
  )
}
