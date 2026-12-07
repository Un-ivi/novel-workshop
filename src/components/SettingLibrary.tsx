import { useEffect, useMemo, useState } from 'react'
import { convertFileSrc } from '@tauri-apps/api/core'
import { useStore } from '../store'
import { AliasInput, Icon, ViewHeader, useEscape } from './Common'
import type { CardKind, SettingCard } from '../shared/types'

const TABS: { key: CardKind; label: string; icon: string; hint: string }[] = [
  { key: 'character', label: '角色卡', icon: 'setting', hint: '正文出现角色名或别称时，这张卡会自动注入续写上下文' },
  { key: 'world', label: '世界观', icon: 'shelf', hint: '地理、势力、规则体系——提到相关名词时自动带上' },
  { key: 'plot', label: '大纲卡', icon: 'outline', hint: '主线与伏笔约定，勾选「常驻」可让它每章都在场' }
]

const newCard = (kind: CardKind): SettingCard => ({
  id: crypto.randomUUID(),
  kind,
  title: '',
  aliases: [],
  fields: [{ label: '', value: '' }],
  updatedAt: new Date().toISOString()
})

/* ---------- 卡片编辑弹窗 ---------- */
function CardModal({ initial, isNew, onClose }: { initial: SettingCard; isNew: boolean; onClose: () => void }) {
  const upsertCard = useStore((s) => s.upsertCard)
  const genLoading = useStore((s) => s.genLoading)
  const aiDraftCard = useStore((s) => s.aiDraftCard)
  const config = useStore((s) => s.config)
  const [card, setCard] = useState<SettingCard>(initial)
  const [prompt, setPrompt] = useState('')
  useEscape(onClose) // v2.9.6：Esc 关闭弹窗

  const patch = (p: Partial<SettingCard>) => setCard((c) => ({ ...c, ...p }))
  const hasKey = !!config?.apiKey

  const gen = async () => {
    if (!prompt.trim()) return
    const draft = await aiDraftCard(card.kind, prompt)
    if (!draft) return
    patch({
      title: draft.title || card.title,
      aliases: draft.aliases.length ? draft.aliases : card.aliases,
      fields: draft.fields.length ? draft.fields : card.fields
    })
  }

  const save = async () => {
    if (!card.title.trim()) return
    await upsertCard({ ...card, title: card.title.trim() })
    onClose()
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 backdrop-blur-sm"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label={isNew ? '新建设定卡' : '编辑设定卡'}
    >
      <div
        className="animate-scale max-h-[85vh] w-[calc(100vw-2rem)] max-w-[640px] overflow-y-auto rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 shadow-2xl md:p-6"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-5 flex items-center justify-between">
          <h2 className="text-lg font-bold">{isNew ? '新建' : '编辑'}
            {TABS.find((t) => t.key === card.kind)?.label}</h2>
          <button onClick={onClose} className="rounded-lg px-2 py-1 text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]">✕</button>
        </div>

        {/* AI 生成区 */}
        <div className="mb-5 rounded-xl border border-dashed border-[var(--accent)] bg-[var(--accent-soft)] p-3">
          <div className="mb-2 flex items-center gap-1.5 text-xs font-semibold text-[var(--accent)]">
            <Icon name="spark" size={13} /> 让 AI 帮你填这张卡
          </div>
          <div className="flex gap-2">
            <input
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && void gen()}
              placeholder="一句话描述，如：冷静毒舌的女法医，口头禅是「证据不会说谎」"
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

        {/* 基本信息 */}
        <div className="space-y-4">
          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">名称</label>
            <input
              value={card.title}
              onChange={(e) => patch({ title: e.target.value })}
              placeholder="如：林晚 / 青云宗 / 主线冲突"
              className="flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none transition-colors focus:border-[var(--accent)]"
            />
          </div>

          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">别称</label>
            {/* v2.9.6：本地文本态，失焦再 split——原实现 onChange 即时 split 会把分隔符当帧吃掉，只能录一个别称 */}
            <AliasInput
              key={card.id}
              value={card.aliases}
              onCommit={(aliases) => patch({ aliases })}
              placeholder="触发词，用顿号分隔，如：晚姐、林法医"
            />
          </div>

          {/* 字段行 */}
          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">设定</label>
            <div className="flex-1 space-y-2">
              {card.fields.map((f, i) => (
                <div key={i} className="flex gap-2">
                  <input
                    value={f.label}
                    onChange={(e) => {
                      const fields = [...card.fields]
                      fields[i] = { ...f, label: e.target.value }
                      patch({ fields })
                    }}
                    placeholder="标签"
                    className="w-24 shrink-0 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-2 text-sm outline-none focus:border-[var(--accent)]"
                  />
                  <textarea
                    value={f.value}
                    onChange={(e) => {
                      const fields = [...card.fields]
                      fields[i] = { ...f, value: e.target.value }
                      patch({ fields })
                    }}
                    rows={Math.max(1, Math.ceil(f.value.length / 20))}
                    placeholder="内容"
                    className="editor-area field-sizing-content min-h-[38px] flex-1 resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    onClick={() => patch({ fields: card.fields.filter((_, j) => j !== i) })}
                    className="shrink-0 rounded-lg px-2 text-[var(--dim)] transition-colors hover:text-red-500"
                    title="删除此行"
                  >
                    ✕
                  </button>
                </div>
              ))}
              <button
                onClick={() => patch({ fields: [...card.fields, { label: '', value: '' }] })}
                className="text-xs text-[var(--accent)] transition-opacity hover:opacity-70"
              >
                ＋ 添加一行
              </button>
            </div>
          </div>

          <div className="flex gap-3">
            <label className="w-16 shrink-0 pt-2 text-sm text-[var(--dim)]">备注</label>
            <textarea
              value={card.notes ?? ''}
              onChange={(e) => patch({ notes: e.target.value })}
              rows={2}
              placeholder="其他想注入给 AI 的信息（可选）"
              className="editor-area flex-1 resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
            />
          </div>

          <label className="flex cursor-pointer items-center gap-2 pl-[76px] text-sm text-[var(--dim)]">
            <input
              type="checkbox"
              checked={!!card.alwaysInject}
              onChange={(e) => patch({ alwaysInject: e.target.checked })}
              className="accent-[var(--accent)]"
            />
            📌 常驻注入：每次续写都带上这张卡（不再依赖关键词触发）
          </label>
        </div>

        <div className="mt-6 flex justify-end gap-3">
          <button onClick={onClose} className="rounded-lg border border-[var(--border)] px-5 py-2 text-sm text-[var(--dim)] transition-colors hover:text-[var(--text)]">
            取消
          </button>
          <button
            onClick={() => void save()}
            disabled={!card.title.trim()}
            className="btn-grad rounded-lg px-6 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            保存
          </button>
        </div>
      </div>
    </div>
  )
}

/* ---------- 封面面板（v2.6）：生成 / 本地导入 / 预览 / 删除 ---------- */
function CoverPanel({ bookId }: { bookId: string }) {
  const [coverPath, setCoverPath] = useState<string | null>(null)
  const [prompt, setPrompt] = useState('')
  const [busy, setBusy] = useState<'generate' | 'import' | null>(null)
  const [msg, setMsg] = useState('')

  useEffect(() => {
    let alive = true
    void window.api.coverGet(bookId).then((p) => {
      if (alive) setCoverPath(p)
    })
    return () => {
      alive = false
    }
  }, [bookId])

  const refresh = async () => setCoverPath(await window.api.coverGet(bookId))

  const generate = async () => {
    if (!prompt.trim() || busy) return
    setBusy('generate')
    setMsg('')
    try {
      const r = await window.api.coverGenerate(bookId, prompt.trim())
      if (r.ok && r.path) setCoverPath(r.path)
      else setMsg(r.error || '生成失败')
    } finally {
      setBusy(null)
    }
  }

  const importLocal = async () => {
    if (busy) return
    const src = await window.api.pickImageFile()
    if (!src) return
    setBusy('import')
    setMsg('')
    try {
      const r = await window.api.coverImport(bookId, src)
      if (r.ok && r.path) setCoverPath(r.path)
      else setMsg(r.error || '导入失败')
    } finally {
      setBusy(null)
    }
  }

  const remove = async () => {
    await window.api.coverRemove(bookId)
    await refresh()
    setMsg('')
  }

  return (
    <div className="animate-rise rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
      <div className="flex items-center gap-3">
        {coverPath ? (
          <img
            src={convertFileSrc(coverPath)}
            alt="封面预览"
            className="h-28 w-20 shrink-0 rounded-lg border border-[var(--border)] object-cover"
          />
        ) : (
          <div className="flex h-28 w-20 shrink-0 items-center justify-center rounded-lg border border-dashed border-[var(--border)] bg-[var(--panel2)] text-2xl opacity-50">
            🖼
          </div>
        )}
        <div className="min-w-0 flex-1">
          <div className="mb-2 text-sm font-semibold">书籍封面</div>
          <div className="flex flex-wrap gap-2">
            <input
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && void generate()}
              placeholder="AI 生成封面：一句话描述画面，如「冷色系，雨夜街头，女子撑伞回眸」"
              className="min-w-[9rem] flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-xs outline-none transition-colors focus:border-[var(--accent)]"
            />
            {busy === 'generate' ? (
              <button
                onClick={() => window.api.coverCancel()}
                className="shrink-0 rounded-lg border border-red-300 px-3 py-2 text-xs font-semibold text-red-500 transition-colors hover:bg-red-50"
              >
                取消生成
              </button>
            ) : (
              <button
                onClick={() => void generate()}
                disabled={!prompt.trim()}
                className="btn-grad shrink-0 rounded-lg px-3 py-2 text-xs font-semibold text-white disabled:cursor-not-allowed disabled:opacity-40"
              >
                生成
              </button>
            )}
            <button
              onClick={() => void importLocal()}
              disabled={!!busy}
              className="shrink-0 rounded-lg border border-[var(--border)] px-3 py-2 text-xs font-semibold text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
            >
              导入图片
            </button>
            {coverPath && (
              <button
                onClick={() => void remove()}
                className="shrink-0 rounded-lg px-2 py-2 text-xs text-[var(--dim)] transition-colors hover:text-red-500"
              >
                删除
              </button>
            )}
          </div>
          {msg && <p className="mt-2 text-xs text-red-500">{msg}</p>}
        </div>
      </div>
    </div>
  )
}

/* ---------- 设定库主视图 ---------- */
export default function SettingLibrary() {
  const story = useStore((s) => s.story)
  const config = useStore((s) => s.config)
  const genLoading = useStore((s) => s.genLoading)
  const aiDraftConstitution = useStore((s) => s.aiDraftConstitution)
  const setConstitution = useStore((s) => s.setConstitution)
  const deleteCard = useStore((s) => s.deleteCard)
  const setView = useStore((s) => s.setView)

  const [tab, setTab] = useState<CardKind>('character')
  const [editing, setEditing] = useState<{ card: SettingCard; isNew: boolean } | null>(null)
  /* ----- v2：故事宪法 ----- */
  const constitution = story?.constitution ?? ''
  const [constitutionDraft, setConstitutionDraft] = useState(constitution)
  // v2.9.6：受控本地态需随 story 变化同步（切书/生成后宪法变了，草稿也要跟上）
  useEffect(() => {
    setConstitutionDraft(constitution)
  }, [constitution])
  const [constPrompt, setConstPrompt] = useState('')

  const active = TABS.find((t) => t.key === tab)!
  const cards = useMemo(() => (story?.cards ?? []).filter((c) => c.kind === tab), [story, tab])

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="设定库" desc="角色的每一次出场，AI 都记得 —— 长篇一致性的根基" />
        <div className="animate-scale rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-12 text-center">
          <p className="text-4xl">👥</p>
          <p className="mt-4 font-semibold">先打开一本书</p>
          <p className="mt-1.5 text-sm text-[var(--dim)]">设定卡按书存放——去「书架」打开（或创建）你的作品，就可以开始建角色和世界观了</p>
          <button onClick={() => setView('shelf')} className="btn-grad mt-6 rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
            去书架
          </button>
        </div>
      </div>
    )
  }

  const genConstitution = async () => {
    if (!constPrompt.trim()) return
    const text = await aiDraftConstitution(constPrompt)
    if (text) {
      setConstitutionDraft(text)
      await setConstitution(text)
    }
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="设定库" desc={`《${story.title}》· ${story.cards.length} 张设定卡 · 正文提到名称或别称时自动注入续写`}>
        <button
          onClick={() => setEditing({ card: newCard(tab), isNew: true })}
          className="btn-grad flex items-center gap-2 rounded-xl px-5 py-2.5 text-sm font-semibold text-white"
        >
          ＋ 新建{TABS.find((t) => t.key === tab)?.label}
        </button>
      </ViewHeader>

      {/* 书籍封面（v2.6） */}
      <div className="mb-5">
        <CoverPanel bookId={story.id} />
      </div>

      {/* 故事宪法 */}
      <div className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <span className="text-base">📜</span>
            <span className="font-semibold">故事宪法</span>
            <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">每次续写常驻注入</span>
          </div>
          {constitutionDraft !== constitution && (
            <button onClick={() => void setConstitution(constitutionDraft)} className="text-xs text-[var(--accent)] hover:underline">
              保存修改
            </button>
          )}
        </div>
        <textarea
          value={constitutionDraft}
          onChange={(e) => setConstitutionDraft(e.target.value)}
          onBlur={() => {
            // v2.9.6：允许清空——原实现 `draft || story.constitution` 在删空瞬间回填旧值，永远清不掉
            if (constitutionDraft !== constitution) void setConstitution(constitutionDraft)
          }}
          rows={3}
          placeholder="题材、基调、文风、叙事视角、核心冲突……如：都市悬疑，冷峻克制，第三人称限知视角，双线叙事，不写血腥细节。"
          className="editor-area w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)]"
        />
        <div className="mt-3 flex flex-wrap gap-2">
          <input
            value={constPrompt}
            onChange={(e) => setConstPrompt(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void genConstitution()}
            placeholder="让 AI 帮你写宪法：一句话说你的想法，如「都市悬疑，女法医与连环案」"
            className="min-w-[9rem] flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-xs outline-none transition-colors focus:border-[var(--accent)]"
          />
          <button
            onClick={() => void genConstitution()}
            disabled={genLoading || !constPrompt.trim() || !config?.apiKey}
            title={!config?.apiKey ? '需要先配置 API Key' : ''}
            className="shrink-0 rounded-lg border border-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
          >
            {genLoading ? '生成中…' : '✨ AI 生成'}
          </button>
        </div>
      </div>

      {/* 标签页 */}
      <div className="animate-rise mb-4 flex gap-2 overflow-x-auto pb-1">
        {TABS.map((t) => {
          const n = (story.cards ?? []).filter((c) => c.kind === t.key).length
          return (
            <button
              key={t.key}
              onClick={() => setTab(t.key)}
              className={`flex shrink-0 items-center gap-2 whitespace-nowrap rounded-xl px-3 py-2 text-xs transition-all duration-300 md:px-4 md:py-2.5 md:text-sm ${
                tab === t.key
                  ? 'btn-grad font-semibold text-white'
                  : 'border border-[var(--border)] bg-[var(--panel)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
              }`}
            >
              <Icon name={t.icon} size={15} />
              {t.label}
              <span className={`rounded-full px-1.5 text-[10px] ${tab === t.key ? 'bg-white/25' : 'bg-[var(--panel2)]'}`}>{n}</span>
            </button>
          )
        })}
      </div>

      <p className="animate-fade mb-5 text-sm text-[var(--dim)]">{active.hint}</p>

      {/* 卡片网格 */}
      {cards.length === 0 ? (
        <button
          onClick={() => setEditing({ card: newCard(tab), isNew: true })}
          className="book-card animate-rise flex w-full flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-[var(--border)] bg-[var(--panel)] py-14 transition-all duration-300 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)]"
        >
          <span className="text-3xl opacity-60">＋</span>
          <span className="text-sm text-[var(--dim)]">还没有{active.label}，点这里或右上角新建</span>
        </button>
      ) : (
        <div className="grid grid-cols-1 gap-5 pb-16 sm:grid-cols-2 lg:grid-cols-3">
          {cards.map((c, i) => (
            <div
              key={c.id}
              className="book-card animate-rise group relative cursor-pointer rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5"
              style={{ animationDelay: `${i * 0.06}s` }}
              onClick={() => setEditing({ card: { ...c }, isNew: false })}
            >
              <div className="flex items-start justify-between">
                <h3 className="text-base font-bold">{c.title}</h3>
                {c.alwaysInject && (
                  <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] text-[var(--accent)]" title="常驻注入">
                    📌 常驻
                  </span>
                )}
                {c.worldSourceName && (
                  <span
                    className="shrink-0 rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]"
                    title={`派生自共享世界观库「${c.worldSourceName}」`}
                  >
                    🔗 共享
                  </span>
                )}
              </div>
              {c.aliases.length > 0 && (
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {c.aliases.map((a) => (
                    <span key={a} className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]">
                      {a}
                    </span>
                  ))}
                </div>
              )}
              <div className="mt-3 space-y-1.5 text-xs leading-relaxed text-[var(--dim)]">
                {c.fields.filter((f) => f.value.trim()).slice(0, 3).map((f, j) => (
                  <p key={j} className="line-clamp-2 md:line-clamp-none">
                    <span className="font-medium text-[var(--text)]">{f.label}</span>　{f.value}
                  </p>
                ))}
              </div>
              <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)] pt-2.5">
                <span className="text-[10px] text-[var(--dim)]">{c.fields.filter((f) => f.value.trim()).length} 项设定</span>
                <div className="flex gap-1 opacity-100 transition-opacity md:opacity-0 md:group-hover:opacity-100">
                  <button
                    onClick={(e) => {
                      e.stopPropagation()
                      setEditing({ card: { ...c }, isNew: false })
                    }}
                    className="rounded-md px-2 py-0.5 text-[11px] text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)]"
                  >
                    编辑
                  </button>
                  <button
                    onClick={(e) => {
                      e.stopPropagation()
                      if (window.confirm(`删除「${c.title}」？此操作不可撤销。`)) void deleteCard(c.id)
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

      {editing && <CardModal initial={editing.card} isNew={editing.isNew} onClose={() => setEditing(null)} />}
    </div>
  )
}
