import { useMemo, useState } from 'react'
import { useStore } from '../store'
import { ViewHeader } from './Common'
import type { InspirationFragment } from '../shared/types'

/** 灵感碎片箱：随手记点子，写章纲时捞出来用 */
export default function InspirationBox() {
  const story = useStore((s) => s.story)
  const addFragment = useStore((s) => s.addFragment)
  const toggleFragmentUsed = useStore((s) => s.toggleFragmentUsed)
  const deleteFragment = useStore((s) => s.deleteFragment)
  const appendFragmentToOutline = useStore((s) => s.appendFragmentToOutline)
  const setView = useStore((s) => s.setView)

  const [text, setText] = useState('')
  const [targetOutline, setTargetOutline] = useState('')
  const [filter, setFilter] = useState<'all' | 'unused' | 'used'>('all')

  const fragments: InspirationFragment[] = story?.inspiration ?? []
  const filtered = useMemo(
    () => (filter === 'all' ? fragments : fragments.filter((f) => (filter === 'used' ? f.used : !f.used))),
    [fragments, filter]
  )

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="灵感碎片箱" desc="点子不分大小，先存下来再说" />
        <div className="animate-scale rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-12 text-center">
          <p className="text-4xl">🫙</p>
          <p className="mt-4 font-semibold">先打开一本书</p>
          <button onClick={() => setView('shelf')} className="btn-grad mt-6 rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
            去书架
          </button>
        </div>
      </div>
    )
  }

  const add = async () => {
    if (!text.trim()) return
    await addFragment(text)
    setText('')
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="灵感碎片箱" desc={`《${story.title}》· 点子不分大小，先存下来再说`}>
        <span className="rounded-full bg-[var(--accent-soft)] px-3 py-1 text-xs font-medium text-[var(--accent)]">
          {fragments.filter((f) => !f.used).length} 条待用
        </span>
      </ViewHeader>

      {/* 记一条 */}
      <div className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <textarea
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') void add()
          }}
          rows={3}
          placeholder="随手记点什么：一个画面、一句对白、一个反转……（Ctrl+Enter 快速入箱）"
          className="editor-area w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)]"
        />
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <button onClick={() => void add()} disabled={!text.trim()} className="shrink-0 whitespace-nowrap btn-grad rounded-lg px-5 py-2 text-sm font-semibold text-white disabled:opacity-40">
            ＋ 存入碎片箱
          </button>
          <div className="ml-auto flex shrink-0 gap-1">
            {(
              [
                ['all', '全部'],
                ['unused', '待用'],
                ['used', '已用']
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                onClick={() => setFilter(k)}
                className={`whitespace-nowrap rounded-full px-2.5 py-1 text-xs font-medium transition-colors ${
                  filter === k ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--dim)] hover:text-[var(--text)]'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* 碎片列表 */}
      <div className="space-y-2.5">
        {filtered.map((f, i) => (
          <div
            key={f.id}
            className={`animate-rise rounded-xl border border-[var(--border)] bg-[var(--panel)] p-4 transition-colors hover:border-[var(--accent)] ${
              f.used ? 'opacity-55' : ''
            }`}
            style={{ animationDelay: `${Math.min(i * 0.04, 0.4)}s` }}
          >
            <p className={`text-sm leading-relaxed ${f.used ? 'line-through' : ''}`}>{f.text}</p>
            <div className="mt-2 flex items-center gap-3 text-xs text-[var(--dim)]">
              <span>{new Date(f.createdAt).toLocaleString('zh-CN', { hour12: false })}</span>
              {story.outline.length > 0 && (
                <>
                  <select
                    value={targetOutline}
                    onChange={(e) => setTargetOutline(e.target.value)}
                    className="max-w-[180px] rounded-md border border-[var(--border)] bg-[var(--panel2)] px-2 py-1 text-[11px] outline-none"
                  >
                    <option value="">捞到哪一章…</option>
                    {story.outline.map((o, idx) => (
                      <option key={o.id} value={o.id}>
                        第{idx + 1}章 {o.title.slice(0, 12)}
                      </option>
                    ))}
                  </select>
                  <button
                    onClick={() => {
                      if (!targetOutline) return
                      void appendFragmentToOutline(f.id, targetOutline)
                      setTargetOutline('')
                    }}
                    disabled={!targetOutline}
                    className="font-medium text-[var(--accent)] transition-opacity hover:opacity-70 disabled:opacity-30"
                    title="把这条灵感追加到所选章纲的剧情要点里"
                  >
                    → 写进章纲
                  </button>
                </>
              )}
              <div className="ml-auto flex gap-2">
                <button onClick={() => void toggleFragmentUsed(f.id)} className="hover:text-[var(--accent)]" title={f.used ? '标记为待用' : '标记为已用'}>
                  {f.used ? '↺ 待用' : '✓ 已用'}
                </button>
                <button
                  onClick={() => window.confirm('删除这条灵感碎片？') && void deleteFragment(f.id)}
                  className="hover:text-red-500"
                  title="删除"
                >
                  ✕
                </button>
              </div>
            </div>
          </div>
        ))}
        {filtered.length === 0 && (
          <div className="rounded-xl border border-dashed border-[var(--border)] py-10 text-center text-sm text-[var(--dim)]">
            {fragments.length === 0 ? '碎片箱还是空的——洗漱时想到的点子，也别让它溜走。' : '该状态下暂无碎片。'}
          </div>
        )}
      </div>
    </div>
  )
}
