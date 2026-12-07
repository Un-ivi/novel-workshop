import { useState } from 'react'
import { useStore } from '../store'
import { AliasInput, Icon, ViewHeader, useEscape } from './Common'
import type { KnowledgeItem } from '../shared/types'

const newItem = (): KnowledgeItem => ({
  id: crypto.randomUUID(),
  title: '',
  aliases: [],
  content: '',
  updatedAt: new Date().toISOString()
})

/* ---------- 条目编辑弹窗 ---------- */
function KbModal({ initial, isNew, onClose }: { initial: KnowledgeItem; isNew: boolean; onClose: () => void }) {
  const upsertKnowledge = useStore((s) => s.upsertKnowledge)
  const genLoading = useStore((s) => s.genLoading)
  const aiDraftKnowledge = useStore((s) => s.aiDraftKnowledge)
  const config = useStore((s) => s.config)
  const [item, setItem] = useState<KnowledgeItem>(initial)
  const [prompt, setPrompt] = useState('')
  useEscape(onClose) // v2.9.6：Esc 关闭弹窗

  const patch = (p: Partial<KnowledgeItem>) => setItem((k) => ({ ...k, ...p }))
  const hasKey = !!config?.apiKey

  const gen = async () => {
    if (!prompt.trim()) return
    const draft = await aiDraftKnowledge(prompt)
    if (!draft) return
    patch({
      title: draft.title || item.title,
      aliases: draft.aliases.length ? draft.aliases : item.aliases,
      content: draft.content || item.content
    })
  }

  const save = async () => {
    if (!item.title.trim() || !item.content.trim()) return
    await upsertKnowledge({ ...item, title: item.title.trim(), content: item.content.trim() })
    onClose()
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 backdrop-blur-sm"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label={item.id ? '编辑知识条目' : '新建知识条目'}
    >
      <div
        className="animate-scale max-h-[85vh] w-[calc(100vw-2rem)] max-w-[640px] overflow-y-auto rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 shadow-2xl md:p-6"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-5 flex items-center justify-between">
          <h2 className="text-lg font-bold">{isNew ? '新建' : '编辑'}知识条目</h2>
          <button
            onClick={onClose}
            className="rounded-lg px-2 py-1 text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
          >
            ✕
          </button>
        </div>

        {/* AI 生成区 */}
        <div className="mb-5 rounded-xl border border-dashed border-[var(--accent)] bg-[var(--accent-soft)] p-3">
          <div className="mb-2 flex items-center gap-1.5 text-xs font-semibold text-[var(--accent)]">
            <Icon name="spark" size={13} /> 让 AI 帮你整理这条知识
          </div>
          <div className="flex gap-2">
            <input
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && void gen()}
              placeholder="一句话描述，如：民国上海滩的帮派规矩与黑话"
              className="flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-sm outline-none transition-colors focus:border-[var(--accent)]"
            />
            <button
              onClick={() => void gen()}
              disabled={genLoading || !prompt.trim() || !hasKey}
              title={!hasKey ? '需要先在设置里配置 API Key' : ''}
              className="btn-grad shrink-0 rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:cursor-not-allowed disabled:opacity-40"
            >
              {genLoading ? '生成中…' : '生成'}
            </button>
          </div>
        </div>

        <div className="space-y-4">
          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">标题</label>
            <input
              value={item.title}
              onChange={(e) => patch({ title: e.target.value })}
              placeholder="如：民国帮派黑话 / 修真境界体系"
              className="flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none transition-colors focus:border-[var(--accent)]"
            />
          </div>

          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">别称</label>
            {/* v2.9.6：本地文本态，失焦再 split（原实现分隔符被当帧吃掉） */}
            <AliasInput
              key={item.id}
              value={item.aliases}
              onCommit={(aliases) => patch({ aliases })}
              placeholder="触发词，用顿号分隔——正文出现即自动拉取"
            />
          </div>

          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">内容</label>
            <textarea
              value={item.content}
              onChange={(e) => patch({ content: e.target.value })}
              rows={8}
              placeholder="知识正文。建议 100-500 字：时代细节、专业常识、组织规则、风物民俗……写到正文中提到相关内容时，AI 就会参考它"
              className="editor-area flex-1 resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)]"
            />
          </div>

          <label className="flex cursor-pointer items-center gap-2 pl-[76px] text-sm text-[var(--dim)]">
            <input
              type="checkbox"
              checked={!!item.pinned}
              onChange={(e) => patch({ pinned: e.target.checked })}
              className="accent-[var(--accent)]"
            />
            📌 常驻拉取：每次续写/成章都带上这条知识（不再依赖关键词）
          </label>
        </div>

        <div className="mt-6 flex justify-end gap-3">
          <button
            onClick={onClose}
            className="rounded-lg border border-[var(--border)] px-5 py-2 text-sm text-[var(--dim)] transition-colors hover:text-[var(--text)]"
          >
            取消
          </button>
          <button
            onClick={() => void save()}
            disabled={!item.title.trim() || !item.content.trim()}
            className="btn-grad rounded-lg px-6 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            保存
          </button>
        </div>
      </div>
    </div>
  )
}

/* ---------- 知识库主视图 ---------- */
export default function KnowledgeView() {
  const story = useStore((s) => s.story)
  const deleteKnowledge = useStore((s) => s.deleteKnowledge)
  const setView = useStore((s) => s.setView)

  const [editing, setEditing] = useState<{ item: KnowledgeItem; isNew: boolean } | null>(null)
  const [query, setQuery] = useState('')

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="知识库" desc="写到哪、查到哪——背景资料随用随拉，AI 不再瞎编" />
        <div className="animate-scale rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-12 text-center">
          <p className="text-4xl">🗄️</p>
          <p className="mt-4 font-semibold">先打开一本书</p>
          <p className="mt-1.5 text-sm text-[var(--dim)]">
            知识按书存放——去「书架」打开（或创建）你的作品，就可以开始囤资料了
          </p>
          <button
            onClick={() => setView('shelf')}
            className="btn-grad mt-6 rounded-xl px-6 py-2.5 text-sm font-semibold text-white"
          >
            去书架
          </button>
        </div>
      </div>
    )
  }

  const items = (story.knowledge ?? []).filter((k) => {
    if (!query.trim()) return true
    const q = query.trim().toLowerCase()
    return (
      k.title.toLowerCase().includes(q) ||
      k.content.toLowerCase().includes(q) ||
      k.aliases.some((a) => a.toLowerCase().includes(q))
    )
  })

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader
        title="知识库"
        desc={`《${story.title}》· ${(story.knowledge ?? []).length} 条知识 · 正文出现标题或别称时自动拉取注入`}
      >
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="搜索知识…"
          className="w-44 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-4 py-2.5 text-sm outline-none transition-all focus:w-56 focus:border-[var(--accent)]"
        />
        <button
          onClick={() => setEditing({ item: newItem(), isNew: true })}
          className="btn-grad flex items-center gap-2 rounded-xl px-5 py-2.5 text-sm font-semibold text-white"
        >
          ＋ 新建知识
        </button>
      </ViewHeader>

      <div className="animate-rise mb-5 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 text-xs leading-relaxed text-[var(--dim)]">
        💡 适合放进来：<span className="text-[var(--text)]">时代背景细节 / 专业领域常识 / 势力组织规则 / 地理风物 / 写作技巧备忘</span>。
        与「设定卡」的分工——设定卡管<span className="text-[var(--text)]">你的故事里有什么</span>，知识库管<span className="text-[var(--text)]">现实世界的样子</span>。
        续写与一键成章时都会按需拉取；AI 面板会显示上次拉了哪些。
      </div>

      {items.length === 0 ? (
        <button
          onClick={() => setEditing({ item: newItem(), isNew: true })}
          className="book-card animate-rise flex w-full flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-[var(--border)] bg-[var(--panel)] py-14 transition-all duration-300 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)]"
        >
          <span className="text-3xl opacity-60">＋</span>
          <span className="text-sm text-[var(--dim)]">
            {(story.knowledge ?? []).length === 0 ? '知识库还是空的，点这里新建第一条' : '没有匹配的知识条目'}
          </span>
        </button>
      ) : (
        <div className="grid grid-cols-2 gap-5 pb-16">
          {items.map((k, i) => (
            <div
              key={k.id}
              className="book-card animate-rise group relative cursor-pointer rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5"
              style={{ animationDelay: `${i * 0.05}s` }}
              onClick={() => setEditing({ item: { ...k }, isNew: false })}
            >
              <div className="flex items-start justify-between">
                <h3 className="text-base font-bold">{k.title}</h3>
                {k.pinned && (
                  <span
                    className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] text-[var(--accent)]"
                    title="常驻拉取"
                  >
                    📌 常驻
                  </span>
                )}
              </div>
              {k.aliases.length > 0 && (
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {k.aliases.map((a) => (
                    <span key={a} className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]">
                      {a}
                    </span>
                  ))}
                </div>
              )}
              <p className="mt-3 line-clamp-3 text-xs leading-relaxed text-[var(--dim)]">{k.content}</p>
              <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)] pt-2.5">
                <span className="text-[10px] text-[var(--dim)]">{k.content.length} 字</span>
                <div className="flex gap-1 opacity-100 transition-opacity md:opacity-0 md:group-hover:opacity-100">
                  <button
                    onClick={(e) => {
                      e.stopPropagation()
                      setEditing({ item: { ...k }, isNew: false })
                    }}
                    className="rounded-md px-2 py-0.5 text-[11px] text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)]"
                  >
                    编辑
                  </button>
                  <button
                    onClick={(e) => {
                      e.stopPropagation()
                      if (window.confirm(`删除知识「${k.title}」？此操作不可撤销。`)) void deleteKnowledge(k.id)
                    }}
                    className="rounded-md px-2 py-0.5 text-[11px] text-[var(--dim)] transition-colors hover:bg-red-50 hover:text-red-500"
                  >
                    删除
                  </button>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      {editing && <KbModal initial={editing.item} isNew={editing.isNew} onClose={() => setEditing(null)} />}
    </div>
  )
}
