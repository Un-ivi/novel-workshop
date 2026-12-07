/**
 * v2.6 共享世界观库管理页
 * 顶层 shared-worlds/ 独立于书存储；支持新建库、条目 CRUD（五类枚举）；
 * 若当前打开了一本书，可整库挂载 / 排除单条 / 派生副本 / 上游更新对账（仅提示）
 */
import { useCallback, useEffect, useState } from 'react'
import { useStore } from '../store'
import { ViewHeader, Icon } from './Common'
import { entryTypeLabel, isValidWorldEntryType, parseAliases, WORLD_ENTRY_TYPES } from '../shared/worldUtils'
import type { WorldEntry, WorldEntryType, WorldSummary } from '../shared/types'

const TYPE_OPTIONS: WorldEntryType[] = [...WORLD_ENTRY_TYPES]

/** 空条目草稿 */
const emptyDraft = (): Omit<WorldEntry, 'id'> & { id?: string } => ({
  id: undefined,
  type: 'character',
  title: '',
  aliases: [],
  fields: [],
  notes: '',
  updatedAt: ''
})

export default function WorldView() {
  const story = useStore((s) => s.story)
  const setStory = useStore((s) => s.setStory)
  const [worlds, setWorlds] = useState<WorldSummary[]>([])
  const [selected, setSelected] = useState<WorldSummary | null>(null)
  const [newName, setNewName] = useState('')
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<ReturnType<typeof emptyDraft> | null>(null)
  const [aliasText, setAliasText] = useState('')
  const [msg, setMsg] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  const flash = (m: string) => {
    setMsg(m)
    setTimeout(() => setMsg(null), 5000)
  }

  const reload = useCallback(async () => {
    const list = await window.api.worldList()
    setWorlds(list)
    if (selected) {
      const fresh = list.find((w) => w.meta.id === selected.meta.id) ?? null
      setSelected(fresh)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected?.meta.id])

  useEffect(() => {
    void reload()
    // world://updated：任何一侧改动后刷新列表
    const off = window.api.onWorldUpdated(() => void reload())
    return off
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const handleCreate = async () => {
    const name = newName.trim()
    if (!name) return
    setBusy(true)
    try {
      const meta = await window.api.worldCreate(name)
      setNewName('')
      setCreating(false)
      flash(`已创建共享库「${meta.name}」`)
      await reload()
    } catch (e) {
      flash(String(e))
    } finally {
      setBusy(false)
    }
  }

  /** v4.0.1（R-09）：导出当前库为 JSON 包 */
  const handleExportWorld = async () => {
    if (!selected) return
    setBusy(true)
    try {
      const r = await window.api.worldExport(selected.meta.id, selected.meta.name)
      if (r.ok) flash('已导出世界观 JSON 文件')
      else if (r.error !== '已取消') flash(r.error || '导出失败')
    } finally {
      setBusy(false)
    }
  }

  /** v4.0.1（R-09）：从 JSON 包导入为新库（id 全部重建，不影响已有库） */
  const handleImportWorld = async () => {
    setBusy(true)
    try {
      const r = await window.api.worldImport()
      if (r.ok && r.meta) {
        flash(`已导入世界观「${r.meta.name}」（${r.meta.entryCount} 条）`)
        await reload()
        setSelected(await window.api.worldGet(r.meta.id))
      } else if (r.error !== '已取消') {
        flash(r.error || '导入失败')
      }
    } finally {
      setBusy(false)
    }
  }

  const openWorld = async (worldId: string) => {    setBusy(true)
    try {
      setSelected(await window.api.worldGet(worldId))
    } catch (e) {
      flash(String(e))
    } finally {
      setBusy(false)
    }
  }

  /* v2.7：保存冲突三选一（覆盖 / 另存新条目 / 取消） */
  const [conflict, setConflict] = useState<{
    worldId: string
    entry: WorldEntry
    existingTitle: string
  } | null>(null)

  const doSaveEntry = async (worldId: string, entry: Parameters<typeof window.api.worldSaveEntry>[1], overwrite: boolean) => {
    setBusy(true)
    try {
      await window.api.worldSaveEntry(worldId, entry, overwrite)
      setDraft(null)
      setAliasText('')
      flash(overwrite ? '条目已覆盖保存' : '条目已保存')
      await reload()
    } catch (e) {
      flash(String(e))
    } finally {
      setBusy(false)
    }
  }

  const handleSaveEntry = async () => {
    if (!selected || !draft) return
    const title = draft.title.trim()
    if (!title) {
      flash('条目标题不能为空')
      return
    }
    const entry: WorldEntry = {
      id: draft.id ?? '',
      type: (isValidWorldEntryType(draft.type) ? draft.type : 'misc') as WorldEntryType,
      title,
      aliases: parseAliases(aliasText),
      fields: draft.fields,
      notes: draft.notes || undefined,
      updatedAt: ''
    }
    // v2.7：id 已存在且标题不同 → 先弹三选一确认框
    if (entry.id) {
      try {
        const c = await window.api.worldEntryConflict(selected.meta.id, entry.id, title)
        if (c.exists && !c.nameMatches) {
          setConflict({ worldId: selected.meta.id, entry, existingTitle: c.existingTitle })
          return
        }
      } catch {
        /* 查询失败则按原流程直接保存（后端仍会强制校验兜底） */
      }
    }
    await doSaveEntry(selected.meta.id, entry, false)
  }

  const handleDeleteEntry = async (entryId: string) => {
    if (!selected) return
    setBusy(true)
    try {
      await window.api.worldDeleteEntry(selected.meta.id, entryId)
      flash('条目已删除（书侧派生副本不受影响）')
      await reload()
    } catch (e) {
      flash(String(e))
    } finally {
      setBusy(false)
    }
  }

  const handleDeleteWorld = async () => {
    if (!selected) return
    if (!window.confirm(`删除共享库「${selected.meta.name}」？书侧挂载引用会自动失效，不影响书籍数据。`)) return
    setBusy(true)
    try {
      await window.api.worldDelete(selected.meta.id)
      setSelected(null)
      flash('共享库已删除')
      await reload()
    } catch (e) {
      flash(String(e))
    } finally {
      setBusy(false)
    }
  }

  /* ----- 书侧操作（打开书时可用） ----- */

  const mountedRef = story?.sharedRefs?.find((r) => r.worldId === selected?.meta.id)
  const mounted = Boolean(story && selected && mountedRef)

  const handleMount = async () => {
    if (!story || !selected) return
    try {
      setStory(await window.api.worldMount(story.id, selected.meta.id))
      flash('已整库挂载到当前书')
    } catch (e) {
      flash(`挂载失败：${String(e)}`)
    }
  }
  const handleUnmount = async () => {
    if (!story || !selected) return
    try {
      setStory(await window.api.worldUnmount(story.id, selected.meta.id))
      flash('已卸载（派生副本保留）')
    } catch (e) {
      flash(`卸载失败：${String(e)}`)
    }
  }
  const handleExclude = async (entryId: string, excluded: boolean) => {
    if (!story || !selected) return
    try {
      setStory(await window.api.worldExclude(story.id, selected.meta.id, entryId, excluded))
    } catch (e) {
      flash(`操作失败：${String(e)}`)
    }
  }
  const handleDerive = async (entryId: string) => {
    if (!story || !selected) return
    try {
      await window.api.worldDerive(story.id, selected.meta.id, entryId)
      flash('已复制为本书设定卡（可自由修改，不回写共享库）')
    } catch (e) {
      flash(String(e))
    }
  }
  const handleSync = async () => {
    if (!story || !selected) return
    try {
      const report = await window.api.worldSync(story.id, selected.meta.id)
      flash(
        report.updates.length > 0
          ? `上游更新提示：${report.updates.join('、')}（可「派生」重新复制）`
          : '已对账：无上游更新'
      )
    } catch (e) {
      flash(String(e))
    }
  }

  /* ----- 派生副本标记（当前书） ----- */
  const derivedIds = new Set((story?.cards ?? []).map((c) => c.derivedFrom).filter(Boolean) as string[])

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="共享世界观" desc="多个作品共用一套世界观设定；引用只读，派生可改">
        {story && (
          <span className="rounded-xl border border-[var(--border)] bg-[var(--panel)] px-3 py-1.5 text-xs text-[var(--dim)]">
            当前书：{story.title}
          </span>
        )}
      </ViewHeader>

      {msg && (
        <div className="animate-fade mb-4 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-4 py-2.5 text-xs text-[var(--dim)]">
          {msg}
        </div>
      )}

      <div className="grid grid-cols-1 gap-4 pb-16 md:grid-cols-[280px_1fr] md:gap-6">
        {/* 左：库列表 + 新建 */}
        <div className="flex flex-col gap-3">
          {worlds.map((w) => (
            <button
              key={w.meta.id}
              onClick={() => void openWorld(w.meta.id)}
              className={`rounded-2xl border px-4 py-3 text-left transition-colors ${
                selected?.meta.id === w.meta.id
                  ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                  : 'border-[var(--border)] bg-[var(--panel)] hover:border-[var(--accent)]'
              }`}
            >
              <div className="text-sm font-semibold">{w.meta.name}</div>
              <div className="mt-0.5 text-xs text-[var(--dim)]">{w.entries.length} 条设定</div>
            </button>
          ))}
          {creating ? (
            <div className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4">
              <input
                autoFocus
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && void handleCreate()}
                placeholder="库名，如「东陆世界观」"
                className="h-9 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-sm outline-none focus:border-[var(--accent)]"
              />
              <div className="mt-2 flex justify-end gap-2">
                <button onClick={() => setCreating(false)} className="rounded-lg px-3 py-1.5 text-xs text-[var(--dim)]">
                  取消
                </button>
                <button
                  onClick={() => void handleCreate()}
                  disabled={!newName.trim() || busy}
                  className="btn-grad rounded-lg px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
                >
                  创建
                </button>
              </div>
            </div>
          ) : (
            <button
              onClick={() => setCreating(true)}
              className="flex items-center justify-center gap-2 rounded-2xl border-2 border-dashed border-[var(--border)] py-3 text-sm text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
            >
              ＋ 新建共享库
            </button>
          )}
          <button
            onClick={() => void handleImportWorld()}
            disabled={busy}
            className="flex items-center justify-center gap-2 rounded-2xl border border-dashed border-[var(--border)] py-2.5 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
          >
            ⬆ 导入世界观 JSON
          </button>
        </div>

        {/* 右：库详情 */}
        <div>
          {!selected ? (
            <div className="flex h-40 flex-col items-center justify-center gap-3 rounded-2xl border border-dashed border-[var(--border)] px-4 text-center text-sm text-[var(--dim)] md:h-64">
              <Icon name="web" size={28} />
              选择上方一个共享库，或新建一个
            </div>
          ) : (
            <div className="flex flex-col gap-4">
              <div className="flex flex-col gap-3 rounded-2xl border border-[var(--border)] bg-[var(--panel)] px-4 py-4 sm:flex-row sm:items-center sm:justify-between sm:px-5">
                <div className="min-w-0">
                  <h3 className="truncate text-base font-bold">{selected.meta.name}</h3>
                  <p className="mt-0.5 text-xs text-[var(--dim)]">
                    {selected.entries.length} 条 · 更新于 {new Date(selected.meta.updatedAt).toLocaleString()}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {story &&
                    (mounted ? (
                      <>
                        <button
                          onClick={() => void handleSync()}
                          disabled={busy}
                          className="rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs hover:border-[var(--accent)]"
                        >
                          检查上游更新
                        </button>
                        <button
                          onClick={() => void handleUnmount()}
                          disabled={busy}
                          className="rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs hover:border-[var(--accent)]"
                        >
                          卸载
                        </button>
                      </>
                    ) : (
                      <button
                        onClick={() => void handleMount()}
                        disabled={busy}
                        className="btn-grad rounded-xl px-4 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
                      >
                        整库挂载到当前书
                      </button>
                    ))}
                  <button
                    onClick={() => void handleExportWorld()}
                    disabled={busy}
                    className="rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs hover:border-[var(--accent)] disabled:opacity-40"
                  >
                    导出 JSON
                  </button>
                  <button
                    onClick={() => void handleDeleteWorld()}
                    disabled={busy}
                    className="rounded-xl px-3 py-1.5 text-xs text-[var(--dim)] hover:text-red-500"
                  >
                    删除库
                  </button>
                </div>
              </div>

              {/* 条目列表 */}
              {selected.entries.map((e) => {
                const excluded = mountedRef?.excluded?.includes(e.id) ?? false
                const derived = derivedIds.has(e.id)
                return (
                  <div key={e.id} className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] px-5 py-4">
                    <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:justify-between sm:gap-3">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="rounded-lg bg-[var(--accent-soft)] px-2 py-0.5 text-[11px] text-[var(--accent)]">
                            {entryTypeLabel(e.type)}
                          </span>
                          <span className="text-sm font-semibold">{e.title}</span>
                          {e.aliases.length > 0 && (
                            <span className="text-xs text-[var(--dim)]">别称：{e.aliases.join('、')}</span>
                          )}
                          {derived && (
                            <span className="rounded-lg bg-emerald-500/10 px-2 py-0.5 text-[11px] text-emerald-500">
                              本书已派生
                            </span>
                          )}
                          {excluded && (
                            <span className="rounded-lg bg-orange-500/10 px-2 py-0.5 text-[11px] text-orange-500">
                              已排除
                            </span>
                          )}
                        </div>
                        {e.fields.length > 0 && (
                          <div className="mt-1.5 text-xs text-[var(--dim)]">
                            {e.fields.map((f) => `${f.label}：${f.value}`).join('｜')}
                          </div>
                        )}
                        {e.notes && <div className="mt-1 text-xs text-[var(--dim)]">备注：{e.notes}</div>}
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                        {story && mounted && (
                          <>
                            <button
                              onClick={() => void handleExclude(e.id, !excluded)}
                              disabled={busy}
                              className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] hover:border-[var(--accent)]"
                            >
                              {excluded ? '恢复注入' : '排除'}
                            </button>
                            {!derived && (
                              <button
                                onClick={() => void handleDerive(e.id)}
                                disabled={busy}
                                className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] hover:border-[var(--accent)]"
                              >
                                派生为本书设定
                              </button>
                            )}
                          </>
                        )}
                        <button
                          onClick={() => {
                            setDraft({ ...e })
                            setAliasText(e.aliases.join('、'))
                          }}
                          className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] hover:border-[var(--accent)]"
                        >
                          编辑
                        </button>
                        <button
                          onClick={() => void handleDeleteEntry(e.id)}
                          disabled={busy}
                          className="rounded-lg px-2 py-1 text-[11px] text-[var(--dim)] hover:text-red-500"
                        >
                          删除
                        </button>
                      </div>
                    </div>
                  </div>
                )
              })}

              {/* 新建 / 编辑条目表单 */}
              {draft ? (
                <div className="rounded-2xl border border-[var(--accent)] bg-[var(--panel)] p-5">
                  <h4 className="text-sm font-bold">{draft.id ? '编辑条目' : '新建条目'}</h4>
                  <div className="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <select
                      value={draft.type}
                      onChange={(ev) => setDraft({ ...draft, type: ev.target.value as WorldEntryType })}
                      className="h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-2 text-sm outline-none focus:border-[var(--accent)]"
                    >
                      {TYPE_OPTIONS.map((t) => (
                        <option key={t} value={t}>
                          {entryTypeLabel(t)}
                        </option>
                      ))}
                    </select>
                    <input
                      value={draft.title}
                      onChange={(ev) => setDraft({ ...draft, title: ev.target.value })}
                      placeholder="标题，如「青云宗」"
                      className="h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-sm outline-none focus:border-[var(--accent)]"
                    />
                    <input
                      value={aliasText}
                      onChange={(ev) => setAliasText(ev.target.value)}
                      placeholder="别称（顿号/逗号分隔）"
                      className="col-span-1 h-9 rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 text-sm outline-none focus:border-[var(--accent)] sm:col-span-2"
                    />
                    <textarea
                      value={draft.notes ?? ''}
                      onChange={(ev) => setDraft({ ...draft, notes: ev.target.value })}
                      placeholder="备注（可空）"
                      rows={3}
                      className="col-span-1 rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3 text-sm outline-none focus:border-[var(--accent)] sm:col-span-2"
                    />
                  </div>
                  <div className="mt-3 flex justify-end gap-2">
                    <button
                      onClick={() => {
                        setDraft(null)
                        setAliasText('')
                      }}
                      className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] hover:text-[var(--text)]"
                    >
                      取消
                    </button>
                    <button
                      onClick={() => void handleSaveEntry()}
                      disabled={busy || !draft.title.trim()}
                      className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
                    >
                      保存
                    </button>
                  </div>
                  {/* v2.7：冲突三选一确认框（id 已存在且标题不同时出现） */}
                  {conflict && (
                    <div className="animate-rise mt-3 rounded-xl border border-amber-400/40 bg-amber-400/5 p-3.5">
                      <p className="text-xs">
                        条目已存在且标题不同（「{conflict.existingTitle}」→「{conflict.entry.title}」）。请选择处理方式：
                      </p>
                      <div className="mt-2.5 flex flex-wrap items-center gap-2">
                        <button
                          onClick={() => {
                            const c = conflict
                            setConflict(null)
                            void doSaveEntry(c.worldId, c.entry, true)
                          }}
                          disabled={busy}
                          className="btn-grad rounded-lg px-3.5 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
                        >
                          覆盖原条目
                        </button>
                        <button
                          onClick={() => {
                            const c = conflict
                            setConflict(null)
                            void doSaveEntry(c.worldId, { ...c.entry, id: '' }, false)
                          }}
                          disabled={busy}
                          className="rounded-lg border border-[var(--border)] px-3.5 py-1.5 text-xs hover:border-[var(--accent)] disabled:opacity-40"
                        >
                          另存为新条目
                        </button>
                        <button
                          onClick={() => setConflict(null)}
                          className="rounded-lg px-3 py-1.5 text-xs text-[var(--dim)] hover:text-[var(--text)]"
                        >
                          取消
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              ) : (
                <button
                  onClick={() => setDraft(emptyDraft())}
                  className="flex items-center justify-center gap-2 rounded-2xl border-2 border-dashed border-[var(--border)] py-3 text-sm text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
                >
                  ＋ 新增条目
                </button>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
