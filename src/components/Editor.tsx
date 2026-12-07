import { useEffect, useMemo, useRef, useState } from 'react'
import { useStore, wordCount, AUTOSAVE_DELAY } from '../store'
import { Icon } from './Common'
import DiffPanel from './DiffPanel'

/** 中间：纯文本编辑器 + 自动保存 + 字数统计 + AI 入口 */
export default function Editor() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const content = useStore((s) => s.content)
  const savedContent = useStore((s) => s.savedContent)
  const saving = useStore((s) => s.saving)
  const memoryBusy = useStore((s) => s.memoryBusy)
  const refreshCurrentMemory = useStore((s) => s.refreshCurrentMemory)
  // v4.4：本章有正文但没有剧情档案时，把「刷新记忆」做成提示态
  const chapterMeta = useStore((s) => s.story?.volumes.flatMap((v) => v.chapters).find((c) => c.id === s.chapterId))
  const summaryMissing = !!content.trim() && !chapterMeta?.summary?.trim()
  const lastSavedAt = useStore((s) => s.lastSavedAt)
  const titleDraft = useStore((s) => s.titleDraft)
  const fontSize = useStore((s) => s.fontSize)
  const focusMode = useStore((s) => s.focusMode)
  const setFocusMode = useStore((s) => s.setFocusMode)
  const aiRunning = useStore((s) => s.aiRunning)
  const genRunning = useStore((s) => s.genState.running)
  const setContent = useStore((s) => s.setContent)
  const setTitleDraft = useStore((s) => s.setTitleDraft)
  const commitTitle = useStore((s) => s.commitTitle)
  const persist = useStore((s) => s.persist)
  const runAi = useStore((s) => s.runAi)
  const openHistory = useStore((s) => s.openHistory)
  const setCursor = useStore((s) => s.setCursor)
  const setSelection = useStore((s) => s.setSelection)
  const taRef = useRef<HTMLTextAreaElement>(null)
  // v2.4：初稿 vs 终稿对比面板（只读；只在当前章存在 meta.draft 时开放入口）
  const [diffOpen, setDiffOpen] = useState(false)
  const draft = useMemo(() => {
    if (!story || !chapterId) return null
    return story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)?.draft ?? null
  }, [story, chapterId])
  const chapterTitle = useMemo(() => {
    if (!story || !chapterId) return ''
    return story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)?.title ?? ''
  }, [story, chapterId])

  // 防抖自动保存：停笔 0.8 秒落盘
  // v2.3（R2）：流水线运行期间跳过自动保存——编辑器缓冲是流水线落盘前的旧内容，
  // 自动保存会把刚生成的新章正文覆盖回旧稿
  useEffect(() => {
    if (!chapterId || content === savedContent || genRunning) return
    const timer = setTimeout(() => void persist(), AUTOSAVE_DELAY)
    return () => clearTimeout(timer)
  }, [content, savedContent, chapterId, genRunning, persist])

  // AI 流式写入时保持光标跟随插入点
  useEffect(() => {
    if (!aiRunning || !taRef.current) return
    const pos = useStore.getState().cursorPos
    taRef.current.selectionStart = taRef.current.selectionEnd = pos
  }, [content, aiRunning])

  if (!story) return null

  if (!chapterId) {
    return (
      <div className="flex min-w-0 flex-1 items-center justify-center">
        <div className="animate-scale text-center">
          <div className="float-soft text-5xl">✍️</div>
          <p className="mt-5 text-sm text-[var(--dim)]">
            从章节目录选一章，或点目录里的「＋」新建第一章
          </p>
        </div>
      </div>
    )
  }

  const dirty = content !== savedContent
  const live = wordCount(content)
  const fmtTime = (iso: string) => {
    const d = new Date(iso)
    return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
  }

  return (
    <main key={chapterId} className="animate-fade flex min-w-0 flex-1 flex-col bg-[var(--bg)]">
      {/* 居中阅读栏（长文更舒适） */}
      <div className="relative mx-auto flex min-h-0 w-full max-w-[760px] flex-1 flex-col px-4 md:px-8">
        {/* 章节标题 */}
        <div className="title-group px-2 pt-6 md:pt-10">
          <input
            value={titleDraft}
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={() => void commitTitle()}
            onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
            placeholder="章节标题"
            readOnly={genRunning}
            style={{ fontSize: Math.round(fontSize * 1.55) }}
            className="editor-area w-full bg-transparent font-bold tracking-wide outline-none placeholder:text-[var(--dim)] placeholder:opacity-50"
          />
          <div className="relative mt-3 h-px w-full bg-[var(--border)]">
            <span className="title-line absolute inset-x-0 top-[-0.5px]" />
          </div>
        </div>

        {/* 正文 */}
        <textarea
          ref={taRef}
          value={content}
          onChange={(e) => setContent(e.target.value)}
          onSelect={(e) => {
            const ta = e.currentTarget
            setCursor(ta.selectionStart)
            setSelection(
              ta.selectionStart === ta.selectionEnd ? null : ta.selectionStart,
              ta.selectionStart === ta.selectionEnd ? null : ta.selectionEnd
            )
          }}
          placeholder="从这里开始写……"
          spellCheck={false}
          readOnly={genRunning || aiRunning}
          style={{ fontSize }}
          className="editor-area min-h-0 flex-1 bg-transparent px-2 py-5 text-[var(--text)] placeholder:text-[var(--dim)] placeholder:opacity-50 md:py-7"
        />
        {genRunning && (
          <div className="pointer-events-none absolute left-1/2 top-4 z-10 -translate-x-1/2 rounded-full border border-[var(--border)] bg-[var(--panel)] px-4 py-1.5 text-xs font-medium text-[var(--accent)] shadow-md">
            ⚙️ 流水线生成中，编辑器已锁定（防止旧缓冲覆盖新章节）
          </div>
        )}
      </div>

      {/* 状态栏 */}
      <footer className="glass flex h-10 shrink-0 items-center justify-between gap-3 border-t border-[var(--border)] px-3 text-xs text-[var(--dim)] md:px-4">
        <div className="flex min-w-0 items-center gap-2 overflow-x-auto md:gap-3">
          {focusMode && (
            <button
              onClick={() => setFocusMode(false)}
              className="flex items-center gap-1 rounded-md px-2 py-1 transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
            >
              <Icon name="minimize" size={12} /> 退出沉浸（Esc）
            </button>
          )}
          {/* AI 续写：光标处流式生成（Ctrl+Enter） */}
          <button
            onClick={() => void runAi('continue')}
            disabled={aiRunning}
            title="AI 续写 · 光标处流式生成（Ctrl+Enter）"
            className="flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--border)] px-3 py-1 transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Icon name="spark" size={12} className={aiRunning ? 'animate-pulse text-[var(--accent)]' : 'text-[var(--accent)]'} />
            {aiRunning ? '生成中…' : 'AI 续写'}
            <kbd className="hidden rounded bg-[var(--panel2)] px-1 text-[9px] text-[var(--dim)] sm:inline">Ctrl↵</kbd>
          </button>
          {/* 历史版本：滚动备份列表 + 只读预览 + 恢复 */}
          <button
            onClick={() => openHistory(chapterId)}
            disabled={aiRunning}
            title="历史版本（保存/生成时自动备份，每章保留最近 5 份）"
            className="flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--border)] px-3 py-1 transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Icon name="history" size={12} />
            历史版本
          </button>
          {/* v4.4：手动写作也维护记忆——重新生成剧情档案并同步人物状态 */}
          <button
            onClick={() => void refreshCurrentMemory(true)}
            disabled={aiRunning || genRunning || memoryBusy || !content.trim()}
            title={
              summaryMissing
                ? '本章还没有剧情档案，点击生成（Ctrl+Shift+M）'
                : '重新生成剧情档案并更新人物状态，后续章节的前情更准确（Ctrl+Shift+M）'
            }
            className={`flex shrink-0 items-center gap-1.5 rounded-full border px-3 py-1 transition-all disabled:cursor-not-allowed disabled:opacity-50 ${
              summaryMissing
                ? 'border-[var(--accent)]/50 text-[var(--accent)] hover:bg-[var(--accent-soft)]'
                : 'border-[var(--border)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            <Icon name="refresh" size={12} className={memoryBusy ? 'animate-spin' : ''} />
            {memoryBusy ? '记忆生成中…' : '刷新记忆'}
          </button>
          {/* v2.4：初稿 vs 终稿对比（仅当流水线保存过 meta.draft 时开放） */}
          <button
            onClick={() => setDiffOpen(true)}
            disabled={!draft || aiRunning}
            title={draft ? '初稿 vs 终稿行级对比（只读）' : '本章没有保存过初稿（流水线生成一章后可用）'}
            className="hidden shrink-0 items-center gap-1.5 rounded-full border border-[var(--border)] px-3 py-1 transition-all hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50 sm:flex"
          >
            <Icon name="book" size={12} />
            对比初稿
          </button>
        </div>

        <div className="flex shrink-0 items-center gap-2 md:gap-4">
          <span className="rounded-full bg-[var(--accent-soft)] px-2.5 py-0.5 font-medium tabular-nums text-[var(--accent)]">
            {live.toLocaleString()} 字
          </span>
          <span className="flex items-center gap-2">
            {saving ? (
              <>
                <span className="save-dot" /> 保存中…
              </>
            ) : dirty ? (
              <>
                <span className="h-[7px] w-[7px] rounded-full bg-[var(--accent-3)] opacity-80" /> 编辑中，未保存
              </>
            ) : lastSavedAt ? (
              <>已保存 {fmtTime(lastSavedAt)}</>
            ) : (
              '已保存'
            )}
          </span>
        </div>
      </footer>

      {/* v2.4：初稿 vs 终稿只读对比（关闭只恢复 UI 状态，不动任何数据） */}
      {draft !== null && (
        <DiffPanel
          open={diffOpen}
          draft={draft}
          current={content}
          chapterTitle={chapterTitle}
          onClose={() => setDiffOpen(false)}
        />
      )}
    </main>
  )
}
