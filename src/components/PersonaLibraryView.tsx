import { useEffect, useState } from 'react'
import { useStore } from '../store'
import { Icon, ViewHeader } from './Common'
import type { StyleCard } from '../shared/types'

/**
 * v4.7.8：独立人设库。
 * 人设与参考书分离管理：可新建、编辑、删除，也可从 TXT/MD/JSON 文件导入；
 * 新建书时在灵感工作台多选作为人物参考。
 */

/** 导入文件大小上限（字符） */
const MAX_IMPORT_CHARS = 200000

const newPersonaCard = (name: string, sheet: string): StyleCard => {
  const now = new Date().toISOString()
  return {
    id: '',
    name,
    createdAt: now,
    updatedAt: now,
    kind: 'persona',
    source: { chars: sheet.length, batches: 0 },
    structure: '',
    hooks: '',
    characters: '',
    prose: '',
    samples: [],
    plot: '',
    characterSheet: sheet,
    worldSetting: '',
    outline: ''
  }
}

/** 从 JSON 条目里取人物档案（兼容常见字段命名） */
const pickSheet = (item: Record<string, unknown>): string => {
  for (const key of ['characterSheet', 'character_sheet', 'sheet', 'profile', 'description', 'content']) {
    const v = item[key]
    if (typeof v === 'string' && v.trim()) return v.trim()
  }
  return ''
}

export default function PersonaLibraryView() {
  const stylecards = useStore((s) => s.stylecards)
  const loadStylecards = useStore((s) => s.loadStylecards)
  const saveStylecard = useStore((s) => s.saveStylecard)
  const removeStylecard = useStore((s) => s.removeStylecard)

  const [msg, setMsg] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)
  const [newName, setNewName] = useState('')
  const [newSheet, setNewSheet] = useState('')
  const [editingId, setEditingId] = useState<string | null>(null)
  const [nameDraft, setNameDraft] = useState('')
  const [sheetDraft, setSheetDraft] = useState('')
  const [confirmingId, setConfirmingId] = useState<string | null>(null)
  const [importing, setImporting] = useState(false)

  useEffect(() => {
    void loadStylecards()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const personas = stylecards.filter((c) => c.kind === 'persona')

  const create = async () => {
    if (!newName.trim()) {
      setMsg('请填写人设名称')
      return
    }
    if (!newSheet.trim()) {
      setMsg('请填写人设档案')
      return
    }
    try {
      await saveStylecard(newPersonaCard(newName.trim(), newSheet.trim()))
      setCreating(false)
      setNewName('')
      setNewSheet('')
      setMsg('人设卡已创建')
    } catch (e) {
      setMsg(`创建失败：${String(e)}`)
    }
  }

  const startEdit = (card: StyleCard) => {
    setEditingId(card.id)
    setNameDraft(card.name)
    setSheetDraft(card.characterSheet || card.characters)
    setMsg(null)
  }

  const saveEdit = async () => {
    if (!editingId) return
    if (!nameDraft.trim()) {
      setMsg('人设名称不能为空')
      return
    }
    const card = stylecards.find((c) => c.id === editingId)
    if (!card) return
    try {
      await saveStylecard({ ...card, name: nameDraft.trim(), characterSheet: sheetDraft })
      setEditingId(null)
      setMsg('人设已保存')
    } catch (e) {
      setMsg(`保存失败：${String(e)}`)
    }
  }

  /** 导入人设文件：TXT/MD 视为一个人设档案；JSON 支持单条、数组或 { personas: [...] } */
  const importFile = async () => {
    if (importing) return
    setImporting(true)
    setMsg(null)
    try {
      const { open } = await import('@tauri-apps/plugin-dialog')
      const path = await open({
        title: '选择人设文件（TXT / MD / JSON）',
        multiple: false,
        filters: [{ name: '人设文件', extensions: ['txt', 'md', 'json'] }]
      })
      if (!path || typeof path !== 'string') return
      const raw = await window.api.readTextFile(path, MAX_IMPORT_CHARS)
      if (!raw.trim()) {
        setMsg('文件内容为空')
        return
      }
      const fileName = path.split(/[\\/]/).pop() ?? '导入的人设'
      const baseName = fileName.replace(/\.(txt|md|json)$/i, '')

      if (/\.json$/i.test(fileName)) {
        let parsed: unknown
        try {
          parsed = JSON.parse(raw)
        } catch {
          throw new Error('JSON 解析失败')
        }
        const list = Array.isArray(parsed)
          ? parsed
          : Array.isArray((parsed as { personas?: unknown }).personas)
            ? ((parsed as { personas: unknown[] }).personas)
            : [parsed]
        let count = 0
        for (const item of list) {
          if (!item || typeof item !== 'object') continue
          const obj = item as Record<string, unknown>
          const sheet = pickSheet(obj)
          if (!sheet) continue
          const name = typeof obj.name === 'string' && obj.name.trim() ? obj.name.trim() : `${baseName}${count > 0 ? ` ${count + 1}` : ''}`
          await saveStylecard(newPersonaCard(name, sheet))
          count++
        }
        if (count === 0) throw new Error('JSON 中没有找到人物档案字段')
        setMsg(`已导入 ${count} 个人设`)
      } else {
        await saveStylecard(newPersonaCard(baseName, raw.trim()))
        setMsg(`已导入人设：${baseName}`)
      }
    } catch (e) {
      setMsg(`导入失败：${String(e)}`)
    } finally {
      setImporting(false)
    }
  }

  return (
    <div className="mx-auto max-w-4xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader
        title="人设库"
        desc="独立于参考书的人物资产：新建或导入人设，新建书时多选作为人物参考"
      />

      <div className="mb-4 flex flex-wrap items-center gap-2">
        <button
          onClick={() => {
            setCreating(true)
            setEditingId(null)
            setMsg(null)
          }}
          className="rounded-xl border border-[var(--accent)]/50 bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-semibold text-[var(--accent)] transition-opacity hover:opacity-80"
        >
          ＋ 新建人设卡
        </button>
        <button
          onClick={() => void importFile()}
          disabled={importing}
          className="flex items-center gap-1.5 rounded-xl border border-[var(--border)] px-3 py-1.5 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
        >
          <Icon name="kb" size={13} />
          {importing ? '导入中…' : '导入人设（TXT/MD/JSON）'}
        </button>
        <span className="text-[11px] text-[var(--dim)]">
          也可以在「参考书」页的参考书详情里点「提取为独立人设」
        </span>
      </div>

      {msg && <p className="mb-3 text-[11px] text-[var(--accent)]">{msg}</p>}

      {creating && (
        <div className="mb-4 rounded-2xl border border-[var(--accent)]/40 bg-[var(--panel)] p-4">
          <p className="mb-2 text-xs font-bold text-[var(--accent)]">新人设卡</p>
          <input
            autoFocus
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            placeholder="人设名称，如：隐忍复仇的落难贵女"
            className="mb-2 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
          />
          <textarea
            value={newSheet}
            onChange={(e) => setNewSheet(e.target.value)}
            rows={7}
            placeholder="填写人设档案：姓名 | 身份/阵营 | 核心目标 | 性格 | 人物关系 | 成长弧光（每行一个人物）"
            className="w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed outline-none focus:border-[var(--accent)]"
          />
          <div className="mt-2 flex items-center gap-2">
            <button onClick={() => void create()} className="btn-grad rounded-lg px-3 py-1.5 text-xs font-semibold text-white">
              保存人设卡
            </button>
            <button
              onClick={() => {
                setCreating(false)
                setNewName('')
                setNewSheet('')
              }}
              className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-xs text-[var(--dim)]"
            >
              取消
            </button>
          </div>
        </div>
      )}

      {personas.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-10 text-center text-sm text-[var(--dim)]">
          人设库还是空的——新建人设卡、导入人设文件，或从参考书提取
        </div>
      ) : (
        <div className="grid gap-4 md:grid-cols-2">
          {personas.map((card) => (
            <article key={card.id} className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
              <div className="mb-3 flex items-center justify-between gap-2">
                <h4 className="truncate text-sm font-bold">{card.name}</h4>
                <div className="flex shrink-0 items-center gap-1">
                  {editingId !== card.id && (
                    <button
                      onClick={() => startEdit(card)}
                      className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
                    >
                      ✏️ 编辑
                    </button>
                  )}
                  {confirmingId === card.id ? (
                    <>
                      <button
                        onClick={() => {
                          setConfirmingId(null)
                          void removeStylecard(card.id)
                        }}
                        className="rounded-lg px-1.5 py-1 text-xs text-red-500"
                      >
                        确认删除
                      </button>
                      <button onClick={() => setConfirmingId(null)} className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)]">
                        取消
                      </button>
                    </>
                  ) : (
                    <button
                      onClick={() => setConfirmingId(card.id)}
                      className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-red-500"
                    >
                      🗑
                    </button>
                  )}
                </div>
              </div>

              {editingId === card.id ? (
                <div className="space-y-2">
                  <input
                    value={nameDraft}
                    onChange={(e) => setNameDraft(e.target.value)}
                    className="w-full rounded-lg border border-[var(--accent)] bg-[var(--panel2)] px-2.5 py-1.5 text-sm outline-none"
                  />
                  <textarea
                    value={sheetDraft}
                    onChange={(e) => setSheetDraft(e.target.value)}
                    rows={8}
                    className="w-full resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-1.5 text-xs leading-relaxed outline-none focus:border-[var(--accent)]"
                  />
                  <div className="flex items-center gap-2">
                    <button
                      onClick={() => void saveEdit()}
                      className="rounded-lg bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-semibold text-[var(--accent)]"
                    >
                      保存
                    </button>
                    <button
                      onClick={() => setEditingId(null)}
                      className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-xs text-[var(--dim)]"
                    >
                      取消
                    </button>
                  </div>
                </div>
              ) : (
                <p className="max-h-56 overflow-y-auto whitespace-pre-wrap text-xs leading-relaxed text-[var(--text)]">
                  {card.characterSheet || card.characters || '还没有人物档案'}
                </p>
              )}
            </article>
          ))}
        </div>
      )}
    </div>
  )
}
