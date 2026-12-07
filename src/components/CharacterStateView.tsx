import { useEffect, useState } from 'react'
import type { ReactNode } from 'react'
import { useStore } from '../store'
import type { CharacterState } from '../shared/types'
import { ViewHeader } from './Common'

/** 超过 20 章未更新的人物视为可能已离场 */
const STALE_CHAPTERS = 20

const EMPTY_ROW: CharacterState = {
  name: '',
  aliases: [],
  location: '',
  condition: '',
  possessions: [],
  emotion: '',
  updatedChapter: 0
}

/** 列表字段以分隔文本编辑（别称/携带） */
const splitList = (text: string): string[] =>
  text
    .split(/[,，、;；\s]+/)
    .map((s) => s.trim())
    .filter(Boolean)
const joinList = (items: string[]): string => items.join('、')

/** 行编辑草稿 */
interface Draft {
  name: string
  aliases: string
  location: string
  condition: string
  possessions: string
  emotion: string
  updatedChapter: number
}

const toDraft = (c: CharacterState): Draft => ({
  name: c.name,
  aliases: joinList(c.aliases),
  location: c.location,
  condition: c.condition,
  possessions: joinList(c.possessions),
  emotion: c.emotion,
  updatedChapter: c.updatedChapter
})

const fromDraft = (d: Draft): CharacterState => ({
  name: d.name.trim(),
  aliases: splitList(d.aliases),
  location: d.location.trim(),
  condition: d.condition.trim(),
  possessions: splitList(d.possessions),
  emotion: d.emotion.trim(),
  updatedChapter: d.updatedChapter
})

const inputCls =
  'h-8 w-full min-w-0 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-xs outline-none transition focus:border-[var(--accent)]'

const CELL_LABELS = ['姓名', '别称', '位置', '状态', '携带', '情绪', '最后更新', '操作']

/** 手机端字段：显示小标签 + 值；桌面端用 md:contents 回到表格列 */
function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0 md:contents">
      <span className="mb-0.5 block text-[10px] text-[var(--dim)] md:hidden">{label}</span>
      <span className="block min-w-0 truncate text-xs">{children}</span>
    </div>
  )
}

/** 人物状态表：每章流水线自动更新，也可手动维护 */
export default function CharacterStateView() {
  const story = useStore((s) => s.story)
  const characterStates = useStore((s) => s.characterStates)
  const loadCharacterStates = useStore((s) => s.loadCharacterStates)
  const saveCharacterState = useStore((s) => s.saveCharacterState)
  const removeCharacterState = useStore((s) => s.removeCharacterState)
  const [editing, setEditing] = useState<string | null>(null) // 人物 name 或 '__new__'
  const [draft, setDraft] = useState<Draft>(toDraft(EMPTY_ROW))
  const [keyword, setKeyword] = useState('')
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    void loadCharacterStates()
  }, [loadCharacterStates, story?.id])

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-8 md:py-10">
        <ViewHeader title="人物状态表" desc="每章自动追踪人物位置/状态/携带/情绪，治长篇 AI 失忆" />
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
          还没有打开的作品，先去书架挑一本吧
        </div>
      </div>
    )
  }

  const lastOrder = story.volumes.flatMap((v) => v.chapters).length
  const isStale = (c: CharacterState) => c.updatedChapter > 0 && lastOrder - c.updatedChapter > STALE_CHAPTERS

  const filtered = characterStates.filter((c) => {
    if (!keyword.trim()) return true
    const k = keyword.trim().toLowerCase()
    return c.name.toLowerCase().includes(k) || c.aliases.some((a) => a.toLowerCase().includes(k))
  })

  const startNew = () => {
    setEditing('__new__')
    setError(null)
    // 新人物默认记到最新一章（若无章节则为 0 = 手动录入）
    setDraft(toDraft({ ...EMPTY_ROW, updatedChapter: lastOrder }))
  }

  const startEdit = (c: CharacterState) => {
    setEditing(c.name)
    setError(null)
    setDraft(toDraft(c))
  }

  const commit = async () => {
    const next = fromDraft(draft)
    if (!next.name) {
      setError('姓名不能为空')
      return
    }
    await saveCharacterState(next)
    setEditing(null)
    setError(null)
  }

  const remove = async (c: CharacterState) => {
    if (!window.confirm(`确定删除人物「${c.name}」的状态记录吗？`)) return
    if (editing === c.name) setEditing(null)
    await removeCharacterState(c.name)
  }

  return (
    <div className="mx-auto max-w-5xl px-8 py-10">
      <ViewHeader title="人物状态表" desc={`《${story.title}》· 每章流水线自动更新，Plan 阶段注入后续章纲`}>
        <input
          value={keyword}
          onChange={(e) => setKeyword(e.target.value)}
          placeholder="按姓名/别称筛选"
          className="h-9 w-44 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-sm outline-none transition focus:border-[var(--accent)]"
        />
        <button
          onClick={startNew}
          disabled={editing === '__new__'}
          className="btn-grad rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
        >
          ＋ 新增人物
        </button>
      </ViewHeader>

      <p className="mb-4 text-xs text-[var(--dim)]">
        共 {characterStates.length} 位人物 · 最近更新到第 {Math.max(...characterStates.map((c) => c.updatedChapter), 0)} 章
        · 超过 {STALE_CHAPTERS} 章未更新的会标灰（可能已离场）
      </p>

      {/* 表头（仅桌面；手机改用卡片字段标签） */}
      <div className="mb-1 hidden grid-cols-[1.1fr_1.1fr_1fr_1.2fr_1fr_1fr_1.1fr_5.5rem] gap-2 px-2 text-[10px] font-semibold tracking-wider text-[var(--dim)] md:grid">
        {CELL_LABELS.map((l) => (
          <span key={l}>{l}</span>
        ))}
      </div>

      <div className="space-y-1.5">
        {/* 新增行 */}
        {editing === '__new__' && (
          <CharacterRow
            draft={draft}
            onDraft={setDraft}
            onCommit={() => void commit()}
            onCancel={() => setEditing(null)}
            error={error}
            isNew
          />
        )}

        {filtered.map((c) =>
          editing === c.name ? (
            <CharacterRow
              key={c.name}
              draft={draft}
              onDraft={setDraft}
              onCommit={() => void commit()}
              onCancel={() => setEditing(null)}
              error={error}
            />
          ) : (
            <div
              key={c.name}
              title={isStale(c) ? `已 ${lastOrder - c.updatedChapter} 章未更新，可能已离场` : undefined}
              className={`animate-fade rounded-xl border border-[var(--border)] bg-[var(--panel)] p-3 transition-colors hover:border-[var(--accent)] md:grid md:grid-cols-[1.1fr_1.1fr_1fr_1.2fr_1fr_1fr_1.1fr_5.5rem] md:items-center md:gap-2 md:px-2 md:py-2 ${
                isStale(c) ? 'opacity-55' : ''
              }`}
            >
              <div className="grid grid-cols-2 gap-x-3 gap-y-1.5 md:contents">
                <Field label="姓名">
                  <span className="truncate text-sm font-medium">{c.name}</span>
                  {isStale(c) && <span className="ml-1 text-[10px] text-[var(--dim)]">疑离场</span>}
                </Field>
                <Field label="别称">
                  <span className="text-[var(--dim)]">{joinList(c.aliases) || '—'}</span>
                </Field>
                <Field label="位置">{c.location || '—'}</Field>
                <Field label="状态">{c.condition || '—'}</Field>
                <Field label="携带">
                  <span className="text-[var(--dim)]">{joinList(c.possessions) || '—'}</span>
                </Field>
                <Field label="情绪">{c.emotion || '—'}</Field>
                <Field label="最后更新">
                  <span className="tabular-nums text-[11px] text-[var(--dim)]">
                    {c.updatedChapter > 0 ? `第 ${c.updatedChapter} 章` : '手动录入'}
                  </span>
                </Field>
              </div>
              <span className="mt-2 flex justify-end gap-1 md:mt-0">
                <button
                  onClick={() => startEdit(c)}
                  className="rounded-md bg-[var(--accent-soft)] px-2 py-1 text-[11px] font-semibold text-[var(--accent)] hover:opacity-80"
                >
                  编辑
                </button>
                <button
                  onClick={() => void remove(c)}
                  className="rounded-md px-1.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:text-red-400"
                >
                  ✕
                </button>
              </span>
            </div>
          )
        )}
      </div>

      {characterStates.length > 0 && filtered.length === 0 && (
        <p className="mt-6 text-center text-sm text-[var(--dim)]">没有匹配「{keyword}」的人物</p>
      )}
      {characterStates.length === 0 && (
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center">
          <p className="text-sm text-[var(--dim)]">
            状态表还是空的。开启流水线「人物状态自动更新」后，每章生成完会自动登记出场人物；也可以点右上角手动新增。
          </p>
        </div>
      )}
    </div>
  )
}

/** 行编辑器（新增/编辑共用） */
function CharacterRow({
  draft,
  onDraft,
  onCommit,
  onCancel,
  error,
  isNew = false
}: {
  draft: Draft
  onDraft: (d: Draft) => void
  onCommit: () => void
  onCancel: () => void
  error: string | null
  isNew?: boolean
}) {
  const patch = (p: Partial<Draft>) => onDraft({ ...draft, ...p })
  const keyHandler = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter') onCommit()
    if (e.key === 'Escape') onCancel()
  }
  return (
    <div className="animate-fade rounded-xl border border-[var(--accent)] bg-[var(--accent-soft)] px-2 py-2">
      <div className="grid grid-cols-2 items-center gap-2 md:grid-cols-[1.1fr_1.1fr_1fr_1.2fr_1fr_1fr_1.1fr_5.5rem]">
        <input autoFocus value={draft.name} onChange={(e) => patch({ name: e.target.value })} onKeyDown={keyHandler} placeholder="姓名" className={inputCls} />
        <input value={draft.aliases} onChange={(e) => patch({ aliases: e.target.value })} onKeyDown={keyHandler} placeholder="别称，顿号分隔" className={inputCls} />
        <input value={draft.location} onChange={(e) => patch({ location: e.target.value })} onKeyDown={keyHandler} placeholder="位置" className={inputCls} />
        <input value={draft.condition} onChange={(e) => patch({ condition: e.target.value })} onKeyDown={keyHandler} placeholder="状态/处境" className={inputCls} />
        <input value={draft.possessions} onChange={(e) => patch({ possessions: e.target.value })} onKeyDown={keyHandler} placeholder="携带物品" className={inputCls} />
        <input value={draft.emotion} onChange={(e) => patch({ emotion: e.target.value })} onKeyDown={keyHandler} placeholder="情绪" className={inputCls} />
        <input
          type="number"
          min={0}
          value={draft.updatedChapter}
          onChange={(e) => patch({ updatedChapter: Math.max(0, Number(e.target.value) || 0) })}
          onKeyDown={keyHandler}
          title="最后更新的章（全书序号，0 = 手动录入）"
          className={inputCls}
        />
        <span className="col-span-2 flex justify-end gap-1 md:col-span-1">
          <button onClick={onCommit} className="btn-grad rounded-md px-2 py-1 text-[11px] font-semibold text-white">
            {isNew ? '添加' : '保存'}
          </button>
          <button onClick={onCancel} className="rounded-md px-1.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:text-[var(--text)]">
            取消
          </button>
        </span>
      </div>
      {error && <p className="mt-1.5 px-1 text-[11px] text-red-400">{error}</p>}
    </div>
  )
}
