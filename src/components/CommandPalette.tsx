import { useEffect, useMemo, useRef, useState } from 'react'
import type { KeyboardEvent as ReactKeyboardEvent } from 'react'
import { useStore } from '../store'
import type { View } from '../store'
import { NAV_ITEMS, BOOK_VIEWS } from './NavRail'
import { Icon } from './Common'

/**
 * v4.4：键盘优先——Ctrl/Cmd+K 命令面板。
 * 一个输入框完成「切视图 / 跳章节 / 触发动作」，全部可用方向键 + 回车操作。
 */

interface PaletteItem {
  id: string
  label: string
  hint?: string
  icon: string
  group: string
  run: () => void
}

export default function CommandPalette({ open, onClose }: { open: boolean; onClose: () => void }) {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const focusMode = useStore((s) => s.focusMode)

  const [query, setQuery] = useState('')
  const [active, setActive] = useState(0)
  const inputRef = useRef<HTMLInputElement>(null)

  // 打开时清空输入并聚焦
  useEffect(() => {
    if (!open) return
    setQuery('')
    setActive(0)
    const t = window.setTimeout(() => inputRef.current?.focus(), 30)
    return () => window.clearTimeout(t)
  }, [open])

  const items = useMemo<PaletteItem[]>(() => {
    const list: PaletteItem[] = []
    // 视图
    for (const nav of NAV_ITEMS) {
      list.push({
        id: `view-${nav.key}`,
        label: `前往${nav.label}`,
        hint: '视图',
        icon: nav.icon,
        group: '视图',
        run: () => {
          const st = useStore.getState()
          if (!st.story && BOOK_VIEWS.has(nav.key as View)) {
            st.setView('shelf')
            st.showToast('未选中任何作品，请先打开或新建一本')
            return
          }
          st.setView(nav.key as View)
        }
      })
    }
    // 当前书章节
    if (story) {
      const chapters = story.volumes.flatMap((v) => v.chapters.map((c) => ({ vol: v.title, c })))
      chapters.forEach(({ vol, c }, idx) => {
        list.push({
          id: `ch-${c.id}`,
          label: c.title,
          hint: `${vol} · 第 ${idx + 1} 章 · ${c.wordCount} 字`,
          icon: 'write',
          group: '章节',
          run: () => {
            const st = useStore.getState()
            st.setView('write')
            void st.selectChapter(c.id)
          }
        })
      })
    }
    // 动作
    if (story && chapterId) {
      list.push({
        id: 'act-save',
        label: '保存当前章节',
        hint: 'Ctrl+S',
        icon: 'write',
        group: '动作',
        run: () => void useStore.getState().persist()
      })
      list.push({
        id: 'act-memory',
        label: '刷新本章记忆',
        hint: 'Ctrl+Shift+M',
        icon: 'refresh',
        group: '动作',
        run: () => void useStore.getState().refreshCurrentMemory(true)
      })
      if (!focusMode) {
        list.push({
          id: 'act-focus',
          label: '进入沉浸写作',
          hint: 'Esc 退出',
          icon: 'eye',
          group: '动作',
          run: () => {
            const st = useStore.getState()
            st.setView('write')
            st.setFocusMode(true)
          }
        })
      }
      list.push({
        id: 'act-continue',
        label: 'AI 续写当前章',
        hint: 'Ctrl+Enter',
        icon: 'spark',
        group: '动作',
        run: () => void useStore.getState().runAi('continue')
      })
    }
    return list
    // 这些动作只依赖打开面板时的快照，闭包里的 setter 均从 store 实时读取
  }, [story, chapterId, focusMode])

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return items.slice(0, 80)
    const hits = items.filter((it) =>
      `${it.label} ${it.hint ?? ''} ${it.group}`.toLowerCase().includes(q)
    )
    // 前缀命中优先，其余保持原有顺序
    return hits.sort((a, b) => {
      const ap = a.label.toLowerCase().startsWith(q) ? 0 : 1
      const bp = b.label.toLowerCase().startsWith(q) ? 0 : 1
      return ap - bp
    })
  }, [items, query])

  useEffect(() => {
    setActive((a) => Math.min(a, Math.max(0, filtered.length - 1)))
  }, [filtered.length])

  if (!open) return null

  const runItem = (it: PaletteItem) => {
    onClose()
    it.run()
  }

  const onInputKey = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault()
      setActive((a) => Math.min(a + 1, filtered.length - 1))
    } else if (e.key === 'ArrowUp') {
      e.preventDefault()
      setActive((a) => Math.max(a - 1, 0))
    } else if (e.key === 'Enter') {
      e.preventDefault()
      const it = filtered[active]
      if (it) runItem(it)
    } else if (e.key === 'Escape') {
      e.preventDefault()
      onClose()
    }
  }

  return (
    <div
      className="fixed inset-0 z-[90] flex items-start justify-center bg-black/40 px-3 pt-[12vh] backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="animate-scale w-full max-w-lg overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-label="命令面板"
      >
        <div className="flex items-center gap-2 border-b border-[var(--border)] px-4 py-3">
          <Icon name="search" size={16} className="text-[var(--dim)]" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value)
              setActive(0)
            }}
            onKeyDown={onInputKey}
            placeholder="搜索功能、章节或动作…"
            className="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-[var(--dim)]"
          />
          <kbd className="rounded bg-[var(--panel2)] px-1.5 py-0.5 text-[10px] text-[var(--dim)]">Esc</kbd>
        </div>

        <div className="max-h-[52vh] overflow-y-auto py-1">
          {filtered.length === 0 && (
            <div className="px-4 py-8 text-center text-sm text-[var(--dim)]">没有匹配项</div>
          )}
          {filtered.map((it, i) => {
            const showGroup = i === 0 || filtered[i - 1].group !== it.group
            return (
              <div key={it.id}>
                {showGroup && (
                  <div className="px-4 pb-1 pt-2 text-[10px] font-medium tracking-wide text-[var(--dim)]">
                    {it.group}
                  </div>
                )}
                <button
                  onClick={() => runItem(it)}
                  onMouseEnter={() => setActive(i)}
                  className={`flex w-full items-center gap-2.5 px-4 py-2 text-left text-sm transition-colors ${
                    i === active ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--text)]'
                  }`}
                >
                  <Icon name={it.icon} size={15} className="shrink-0" />
                  <span className="truncate">{it.label}</span>
                  {it.hint && (
                    <span className="ml-auto shrink-0 truncate text-[10px] text-[var(--dim)]">{it.hint}</span>
                  )}
                </button>
              </div>
            )
          })}
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-[var(--border)] px-4 py-2 text-[10px] text-[var(--dim)]">
          <span>↑↓ 选择</span>
          <span>Enter 打开</span>
          <span>Esc 关闭</span>
          <span className="ml-auto">Ctrl+K 打开 · Alt+↑/↓ 上下章</span>
        </div>
      </div>
    </div>
  )
}
