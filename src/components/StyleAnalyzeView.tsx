import { useEffect, useMemo, useRef, useState } from 'react'
import { useStore } from '../store'
import { Icon, ViewHeader } from './Common'
import type { StyleAnalyzeMode, StyleCard } from '../shared/types'

/**
 * v2.4 拆书分析：导入/粘贴参考文本 → Rust 侧按段落边界切 ≤8000 字符批次 map-reduce。
 * v4.6：支持两种模式——「仅学文风」产出风格卡；「完整拆解」额外提炼结构拆解/剧情主线/人物档案/世界观。
 * 结果存入全局「参考书库」，每本书单选挂载一本，写作时自动注入。
 * 进度走 stylecard://progress，结果走 stylecard://done，支持中止。
 */

/** 仅文风模式输入上限（后端硬截断） */
const MAX_STYLE_INPUT_CHARS = 200000
/** 参考书模式输入上限（后端硬截断） */
const MAX_REFERENCE_INPUT_CHARS = 300000
/** 超过该字数提示费用/耗时（参考书模式） */
const COST_HINT_CHARS = 100000

/** 拆书文本输入区（导入 TXT 或粘贴） */
export default function StyleAnalyzeView() {
  const story = useStore((s) => s.story)
  const stylecards = useStore((s) => s.stylecards)
  const styleRunning = useStore((s) => s.styleRunning)
  const styleProgress = useStore((s) => s.styleProgress)
  const styleError = useStore((s) => s.styleError)
  const loadStylecards = useStore((s) => s.loadStylecards)
  const runStyleAnalyze = useStore((s) => s.runStyleAnalyze)
  const abortStyleAnalyze = useStore((s) => s.abortStyleAnalyze)
  const mountStylecard = useStore((s) => s.mountStylecard)
  const renameStylecard = useStore((s) => s.renameStylecard)
  const removeStylecard = useStore((s) => s.removeStylecard)
  const fillStylecardCharacters = useStore((s) => s.fillStylecardCharacters)
  const saveStylecard = useStore((s) => s.saveStylecard)
  const extractPersona = useStore((s) => s.extractPersona)

  const [tab, setTab] = useState<'reference' | 'persona'>('reference')
  const [text, setText] = useState('')
  const [mode, setMode] = useState<StyleAnalyzeMode>('reference')
  const [fileMsg, setFileMsg] = useState<string | null>(null)
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [renameDraft, setRenameDraft] = useState('')
  const [fillingId, setFillingId] = useState<string | null>(null)
  const [fillMsg, setFillMsg] = useState<string | null>(null)
  /* v4.7.7：独立人设库 */
  const [personaMsg, setPersonaMsg] = useState<string | null>(null)
  const [creatingPersona, setCreatingPersona] = useState(false)
  const [newPersonaName, setNewPersonaName] = useState('')
  const [newPersonaSheet, setNewPersonaSheet] = useState('')
  const [editingPersonaId, setEditingPersonaId] = useState<string | null>(null)
  const [personaNameDraft, setPersonaNameDraft] = useState('')
  const [personaSheetDraft, setPersonaSheetDraft] = useState('')
  const [confirmingPersonaId, setConfirmingPersonaId] = useState<string | null>(null)
  const fileRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    // v4.5：全局参考书/文风库，无需先打开书
    void loadStylecards()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const isReference = mode === 'reference'
  const inputLimit = isReference ? MAX_REFERENCE_INPUT_CHARS : MAX_STYLE_INPUT_CHARS
  const chars = useMemo(() => text.length, [text])
  const canRun = text.trim().length > 0 && !styleRunning
  const mountedId = story?.styleCardId ?? null

  /* 切换模式时把已超出新上限的文本裁掉 */
  const switchMode = (next: StyleAnalyzeMode) => {
    if (styleRunning || next === mode) return
    setMode(next)
    const limit = next === 'reference' ? MAX_REFERENCE_INPUT_CHARS : MAX_STYLE_INPUT_CHARS
    setText((prev) => prev.slice(0, limit))
  }

  /* 从 TXT 文件导入（Tauri dialog 打开 → Rust 读文件，限 2MB） */
  const importFile = async () => {
    setFileMsg(null)
    try {
      const { open } = await import('@tauri-apps/plugin-dialog')
      const path = await open({
        title: '选择要拆解的 TXT 文本',
        multiple: false,
        filters: [{ name: '文本', extensions: ['txt', 'md'] }]
      })
      if (!path || typeof path !== 'string') return
      const content = await window.api.readTextFile(path, inputLimit)
      if (!content.trim()) {
        setFileMsg('文件内容为空')
        return
      }
      const fileName = path.split(/[\\/]/).pop() ?? path
      // v4.7.2：整本大书不再报错，而是从全书均匀抽样（保留开头与结尾），仅覆盖上限字数
      const sampled = content.length >= inputLimit
      setText((prev) => (prev ? `${prev}\n${content}` : content).slice(0, inputLimit))
      setFileMsg(
        sampled
          ? `全书较大：已从全书均匀抽取 ${content.length.toLocaleString()} 字用于拆解（${fileName}）。想拆整本结构请用「长书拆解」`
          : `已导入 ${content.length.toLocaleString()} 字：${fileName}`
      )
    } catch (e) {
      setFileMsg(`导入失败：${String(e)}`)
    }
  }

  const start = () => {
    if (!runStyleAnalyze(text, mode)) return
    setText('')
    setFileMsg(null)
  }

  const commitRename = async () => {
    if (renamingId && renameDraft.trim()) await renameStylecard(renamingId, renameDraft)
    setRenamingId(null)
    setRenameDraft('')
  }

  const fillCharacters = async (cardId: string) => {
    if (fillingId) return
    setFillingId(cardId)
    setFillMsg(null)
    try {
      await fillStylecardCharacters(cardId)
      setFillMsg('人物档案已补全')
    } catch (e) {
      setFillMsg(`补全失败：${String(e)}`)
    } finally {
      setFillingId(null)
    }
  }

  /* v4.7.7：人设库 = kind 为 persona 的卡；参考书列表排除人设卡 */
  const references = stylecards.filter((c) => c.kind !== 'persona')
  const personas = stylecards.filter((c) => c.kind === 'persona')

  const createPersona = async () => {
    if (!newPersonaName.trim()) {
      setPersonaMsg('请填写人设名称')
      return
    }
    if (!newPersonaSheet.trim()) {
      setPersonaMsg('请填写人设档案')
      return
    }
    try {
      const now = new Date().toISOString()
      await saveStylecard({
        id: '',
        name: newPersonaName.trim(),
        createdAt: now,
        updatedAt: now,
        kind: 'persona',
        source: { chars: newPersonaSheet.trim().length, batches: 0 },
        structure: '',
        hooks: '',
        characters: '',
        prose: '',
        samples: [],
        plot: '',
        characterSheet: newPersonaSheet.trim(),
        worldSetting: '',
        outline: ''
      })
      setCreatingPersona(false)
      setNewPersonaName('')
      setNewPersonaSheet('')
      setPersonaMsg('人设卡已创建')
    } catch (e) {
      setPersonaMsg(`创建失败：${String(e)}`)
    }
  }

  const startEditPersona = (card: StyleCard) => {
    setEditingPersonaId(card.id)
    setPersonaNameDraft(card.name)
    setPersonaSheetDraft(card.characterSheet)
    setPersonaMsg(null)
  }

  const saveEditPersona = async () => {
    if (!editingPersonaId) return
    if (!personaNameDraft.trim()) {
      setPersonaMsg('人设名称不能为空')
      return
    }
    const card = stylecards.find((c) => c.id === editingPersonaId)
    if (!card) return
    try {
      await saveStylecard({ ...card, name: personaNameDraft.trim(), characterSheet: personaSheetDraft })
      setEditingPersonaId(null)
      setPersonaMsg('人设已保存')
    } catch (e) {
      setPersonaMsg(`保存失败：${String(e)}`)
    }
  }

  const extractFromReference = async (cardId: string) => {
    try {
      await extractPersona(cardId)
      setPersonaMsg('已提取为独立人设卡，可在「人设库」查看')
      setTab('persona')
    } catch (e) {
      setPersonaMsg(`提取失败：${String(e)}`)
    }
  }

  return (
    <div className="mx-auto max-w-4xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader
        title="参考书库"
        desc="导入参考作品：完整拆解可同时提炼文风、结构拆解、剧情主线、人物档案与世界观；人设可单独提取进人设库，新建书时直接选用"
      />

      {/* v4.7.7：参考书 / 人设库分栏 */}
      <div className="mb-6 flex gap-2">
        {(
          [
            { key: 'reference', label: `📚 参考书库（${references.length}）` },
            { key: 'persona', label: `🧑 人设库（${personas.length}）` }
          ] as const
        ).map((t) => (
          <button
            key={t.key}
            onClick={() => setTab(t.key)}
            className={`rounded-xl border px-3.5 py-1.5 text-xs font-semibold transition-colors ${
              tab === t.key
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)]'
            }`}
          >
            {t.label}
          </button>
        ))}
      </div>

      {tab === 'reference' && (
        <>
      {/* 输入区 */}

      {/* 输入区 */}
      <section className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="stylecard" size={15} className="text-[var(--accent)]" /> 待拆解文本
          </h3>
          <div className="flex items-center gap-2">
            <button
              onClick={() => void importFile()}
              disabled={styleRunning}
              className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
            >
              📂 导入 TXT
            </button>
            {text && (
              <button
                onClick={() => {
                  setText('')
                  setFileMsg(null)
                }}
                disabled={styleRunning}
                className="rounded-lg px-2 py-1.5 text-xs text-[var(--dim)] transition-colors hover:text-red-500 disabled:opacity-40"
              >
                清空
              </button>
            )}
            <span className="text-[11px] tabular-nums text-[var(--dim)]">{chars.toLocaleString()} 字</span>
          </div>
        </div>

        {/* v4.6：分析模式 */}
        <div className="mb-3 flex flex-wrap gap-2">
          <button
            onClick={() => switchMode('reference')}
            disabled={styleRunning}
            className={`rounded-xl border px-3 py-1.5 text-xs font-semibold transition-colors disabled:opacity-50 ${
              isReference
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)]'
            }`}
          >
            📚 完整拆解（结构·剧情·人设·世界观）
          </button>
          <button
            onClick={() => switchMode('style')}
            disabled={styleRunning}
            className={`rounded-xl border px-3 py-1.5 text-xs font-semibold transition-colors disabled:opacity-50 ${
              !isReference
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)]'
            }`}
          >
            🎨 仅学文风
          </button>
        </div>

        {fileMsg && <p className="mb-2 text-[11px] text-[var(--accent)]">{fileMsg}</p>}
        <textarea
          value={text}
          onChange={(e) => setText(e.target.value.slice(0, inputLimit))}
          placeholder={
            isReference
              ? '把整本参考作品正文粘贴到这里，或点「导入 TXT」。AI 按 8000 字一批拆解，汇总出文风、结构、剧情、人设与世界观……'
              : '把要学习文风的作品正文粘贴到这里，或点「导入 TXT」。AI 逐批提取风格要素，最后汇总为一张风格卡……'
          }
          spellCheck={false}
          disabled={styleRunning}
          className="editor-area min-h-[180px] w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition focus:border-[var(--accent)] disabled:opacity-60"
        />
        <p className="mt-1 text-[11px] text-[var(--dim)] opacity-70">
          单次最多拆解 {inputLimit.toLocaleString()} 字；导入整本大书时会从全书均匀抽样到该上限（保留开头与结尾），
          不再因文件过大失败。想拆整本剧情/人设请用「长书拆解」。
          {isReference ? ' 参考书按全书分批 + 多层归并，批次多时耗时与费用较高。' : ''}
        </p>
        {isReference && chars > COST_HINT_CHARS && (
          <p className="mt-1 text-[11px] text-amber-500">
            当前约 {chars.toLocaleString()} 字，预计 {Math.ceil(chars / 8000)} 批 + 多次归并，请预留充足时间与额度。
          </p>
        )}

        {/* 操作行 */}
        <div className="mt-3 flex flex-wrap items-center gap-3">
          {styleRunning ? (
            <>
              <button disabled className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white opacity-70">
                {isReference ? '拆解参考书中…' : '拆书中…'}
                {styleProgress
                  ? styleProgress.phase === 'map'
                    ? `（提取 ${styleProgress.current}/${styleProgress.total} 批）`
                    : isReference
                      ? '（归并结构/剧情/人设）'
                      : '（归并风格要素）'
                  : ''}
              </button>
              <button
                onClick={() => abortStyleAnalyze()}
                className="rounded-xl border border-[var(--border)] px-4 py-2 text-sm transition-colors hover:border-red-400 hover:text-red-500"
              >
                ⏹ 中止
              </button>
            </>
          ) : (
            <button
              onClick={start}
              disabled={!canRun}
              title={
                !canRun
                  ? '请先粘贴或导入要拆解的文本'
                  : isReference
                    ? '逐批提炼文风、结构、剧情、人设与世界观，汇总为参考书'
                    : '逐批调用模型提取风格要素并汇总为风格卡'
              }
              className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
            >
              {isReference ? '📚 开始完整拆解' : '🪄 仅学文风'}
            </button>
          )}
          {styleError && <span className="text-xs text-red-500">{styleError}</span>}
        </div>
      </section>

      {/* 参考书列表 */}
      <section className="animate-rise mb-16">
        <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
          📚 参考书库（{references.length}）
          <span className="text-[11px] font-normal text-[var(--dim)]">
            {story
              ? '本书同一时间只挂载一本；挂载会替换当前参考书，写作与钩子阶段自动注入'
              : '未打开作品时只管理参考书/文风卡，打开书后可挂载'}
          </span>
        </h3>
        {fillMsg && <p className="mb-3 text-[11px] text-[var(--accent)]">{fillMsg}</p>}
        {personaMsg && <p className="mb-3 text-[11px] text-[var(--accent)]">{personaMsg}</p>}
        {references.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-10 text-center text-sm text-[var(--dim)]">
            参考书库还是空的——导入一本喜欢的作品拆解试试
          </div>
        ) : (
          <div className="grid gap-4 md:grid-cols-2">
            {references.map((card) => (
              <CardItem
                key={card.id}
                card={card}
                mounted={card.id === mountedId}
                canMount={!!story}
                renaming={renamingId === card.id}
                renameDraft={renameDraft}
                setRenameDraft={setRenameDraft}
                onRenameStart={() => {
                  setRenamingId(card.id)
                  setRenameDraft(card.name)
                }}
                onRenameCommit={() => void commitRename()}
                onRenameCancel={() => {
                  setRenamingId(null)
                  setRenameDraft('')
                }}
                onMount={() => void mountStylecard(card.id)}
                onUnmount={() => void mountStylecard(null)}
                onDelete={() => void removeStylecard(card.id)}
                filling={fillingId === card.id}
                onFillCharacters={() => void fillCharacters(card.id)}
                onExtractPersona={() => void extractFromReference(card.id)}
              />
            ))}
          </div>
        )}
      </section>
        </>
      )}

      {/* v4.7.7：独立人设库 */}
      {tab === 'persona' && (
        <section className="animate-rise mb-16">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <h3 className="flex items-center gap-2 text-sm font-bold">
              🧑 人设库（{personas.length}）
              <span className="text-[11px] font-normal text-[var(--dim)]">
                新建书时可多选作为人物参考；与参考书相互独立，删改参考书不影响人设
              </span>
            </h3>
            <button
              onClick={() => {
                setCreatingPersona(true)
                setPersonaMsg(null)
              }}
              className="rounded-xl border border-[var(--accent)]/50 bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-semibold text-[var(--accent)] transition-opacity hover:opacity-80"
            >
              ＋ 新建人设卡
            </button>
          </div>
          {personaMsg && <p className="mb-3 text-[11px] text-[var(--accent)]">{personaMsg}</p>}

          {creatingPersona && (
            <div className="mb-4 rounded-2xl border border-[var(--accent)]/40 bg-[var(--panel)] p-4">
              <p className="mb-2 text-xs font-bold text-[var(--accent)]">新人设卡</p>
              <input
                autoFocus
                value={newPersonaName}
                onChange={(e) => setNewPersonaName(e.target.value)}
                placeholder="人设名称，如：隐忍复仇的落难贵女"
                className="mb-2 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
              />
              <textarea
                value={newPersonaSheet}
                onChange={(e) => setNewPersonaSheet(e.target.value)}
                rows={7}
                placeholder="填写人设档案：姓名 | 身份/阵营 | 核心目标 | 性格 | 人物关系 | 成长弧光（每行一个人物）"
                className="w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed outline-none focus:border-[var(--accent)]"
              />
              <div className="mt-2 flex items-center gap-2">
                <button onClick={() => void createPersona()} className="btn-grad rounded-lg px-3 py-1.5 text-xs font-semibold text-white">
                  保存人设卡
                </button>
                <button
                  onClick={() => {
                    setCreatingPersona(false)
                    setNewPersonaName('')
                    setNewPersonaSheet('')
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
              人设库还是空的——可以新建人设卡，或在参考书详情里「提取为独立人设」
            </div>
          ) : (
            <div className="grid gap-4 md:grid-cols-2">
              {personas.map((card) => (
                <article key={card.id} className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
                  <div className="mb-3 flex items-center justify-between gap-2">
                    <h4 className="truncate text-sm font-bold">{card.name}</h4>
                    <div className="flex shrink-0 items-center gap-1">
                      {editingPersonaId !== card.id && (
                        <button
                          onClick={() => startEditPersona(card)}
                          className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
                        >
                          ✏️ 编辑
                        </button>
                      )}
                      {confirmingPersonaId === card.id ? (
                        <>
                          <button
                            onClick={() => {
                              setConfirmingPersonaId(null)
                              void removeStylecard(card.id)
                            }}
                            className="rounded-lg px-1.5 py-1 text-xs text-red-500"
                          >
                            确认删除
                          </button>
                          <button
                            onClick={() => setConfirmingPersonaId(null)}
                            className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)]"
                          >
                            取消
                          </button>
                        </>
                      ) : (
                        <button
                          onClick={() => setConfirmingPersonaId(card.id)}
                          className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-red-500"
                        >
                          🗑
                        </button>
                      )}
                    </div>
                  </div>

                  {editingPersonaId === card.id ? (
                    <div className="space-y-2">
                      <input
                        value={personaNameDraft}
                        onChange={(e) => setPersonaNameDraft(e.target.value)}
                        className="w-full rounded-lg border border-[var(--accent)] bg-[var(--panel2)] px-2.5 py-1.5 text-sm outline-none"
                      />
                      <textarea
                        value={personaSheetDraft}
                        onChange={(e) => setPersonaSheetDraft(e.target.value)}
                        rows={8}
                        className="w-full resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-1.5 text-xs leading-relaxed outline-none focus:border-[var(--accent)]"
                      />
                      <div className="flex items-center gap-2">
                        <button
                          onClick={() => void saveEditPersona()}
                          className="rounded-lg bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-semibold text-[var(--accent)]"
                        >
                          保存
                        </button>
                        <button
                          onClick={() => setEditingPersonaId(null)}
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
        </section>
      )}
    </div>
  )
}

/* ---------- 单张风格卡 ---------- */

interface CardItemProps {
  card: StyleCard
  mounted: boolean
  /** 未打开书时不能挂载（只管理文风库） */
  canMount: boolean
  renaming: boolean
  renameDraft: string
  setRenameDraft: (v: string) => void
  onRenameStart(): void
  onRenameCommit(): void
  onRenameCancel(): void
  onMount(): void
  onUnmount(): void
  onDelete(): void
  /** v4.7.4：人物档案为空时的补全状态 */
  filling: boolean
  onFillCharacters(): void
  /** v4.7.7：把人物档案提取为独立人设卡 */
  onExtractPersona(): void
}

function CardItem({
  card,
  mounted,
  canMount,
  renaming,
  renameDraft,
  setRenameDraft,
  onRenameStart,
  onRenameCommit,
  onRenameCancel,
  onMount,
  onUnmount,
  onDelete,
  filling,
  onFillCharacters,
  onExtractPersona
}: CardItemProps) {
  const [confirming, setConfirming] = useState(false)
  const isReference =
    card.kind !== 'persona' &&
    (card.kind === 'reference' || !!(card.plot || card.characterSheet || card.worldSetting || card.outline))
  return (
    <article
      className={`rounded-2xl border p-5 transition-colors ${
        mounted ? 'border-[var(--accent)] bg-[var(--panel)]' : 'border-[var(--border)] bg-[var(--panel)]'
      }`}
    >
      {/* 标题行 */}
      <div className="mb-3 flex items-center justify-between gap-2">
        {renaming ? (
          <div className="flex flex-1 items-center gap-2">
            <input
              autoFocus
              value={renameDraft}
              onChange={(e) => setRenameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void onRenameCommit()
                if (e.key === 'Escape') onRenameCancel()
              }}
              className="min-w-0 flex-1 rounded-lg border border-[var(--accent)] bg-[var(--panel2)] px-2 py-1 text-sm outline-none"
            />
            <button onClick={() => void onRenameCommit()} className="text-xs text-[var(--accent)]">
              ✓
            </button>
            <button onClick={onRenameCancel} className="text-xs text-[var(--dim)]">
              ✕
            </button>
          </div>
        ) : (
          <h4 className="flex min-w-0 items-center gap-2 text-sm font-bold">
            <span className="truncate">{card.name}</span>
            {isReference && (
              <span className="shrink-0 rounded-full border border-[var(--border)] px-2 py-0.5 text-[10px] font-semibold text-[var(--dim)]">
                参考书
              </span>
            )}
            {mounted && (
              <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-semibold text-[var(--accent)]">
                已挂载
              </span>
            )}
          </h4>
        )}
        <div className="flex shrink-0 items-center gap-1">
          {!renaming && (
            <button
              onClick={onRenameStart}
              title="重命名"
              className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
            >
              ✏️
            </button>
          )}
          {confirming ? (
            <>
              <button
                onClick={() => {
                  setConfirming(false)
                  onDelete()
                }}
                className="rounded-lg px-1.5 py-1 text-xs text-red-500"
              >
                确认删除
              </button>
              <button onClick={() => setConfirming(false)} className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)]">
                取消
              </button>
            </>
          ) : (
            <button
              onClick={() => setConfirming(true)}
              title="删除"
              className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-red-500"
            >
              🗑
            </button>
          )}
        </div>
      </div>
      <p className="mb-3 text-[10px] text-[var(--dim)]">
        {card.source.chars.toLocaleString()} 字 · {card.source.batches} 批 ·{' '}
        {new Date(card.createdAt).toLocaleString('zh-CN', { hour12: false })}
      </p>

      {/* 参考书详情 */}
      {isReference && (
        <details className="mb-3 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2">
          <summary className="cursor-pointer text-[11px] font-bold text-[var(--accent)]">
            参考书详情（结构 / 剧情 / 人设 / 世界观）
          </summary>
          <div className="mt-2 space-y-2 text-xs leading-relaxed">
            <Field label="结构拆解" value={card.outline} />
            <Field label="剧情主线" value={card.plot} />
            <Field label="人物档案" value={card.characterSheet} />
            {!card.characterSheet.trim() && (
              <button
                onClick={onFillCharacters}
                disabled={filling}
                className="rounded-lg border border-[var(--accent)]/50 bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-opacity hover:opacity-80 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {filling ? '正在补全人物档案…' : '✨ 一键补全人物档案'}
              </button>
            )}
            {card.characterSheet.trim() && (
              <button
                onClick={onExtractPersona}
                className="rounded-lg border border-[var(--accent)]/50 bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-opacity hover:opacity-80"
              >
                🧑 提取为独立人设
              </button>
            )}
            <Field label="世界观设定" value={card.worldSetting} />
          </div>
        </details>
      )}

      {/* 风格要素 */}
      <div className="space-y-2 text-xs leading-relaxed">
        <Field label="结构" value={card.structure} />
        <Field label="钩子" value={card.hooks} />
        <Field label="人物" value={card.characters} />
        <Field label="文笔" value={card.prose} />
        {card.samples.length > 0 && (
          <details className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2">
            <summary className="cursor-pointer text-[11px] font-bold text-[var(--accent)]">范文片段（{card.samples.length}）</summary>
            <div className="mt-2 space-y-2">
              {card.samples.map((s, i) => (
                <blockquote key={i} className="whitespace-pre-wrap border-l-2 border-[var(--accent)] pl-2 text-[var(--dim)]">
                  {s}
                </blockquote>
              ))}
            </div>
          </details>
        )}
      </div>

      {/* 挂载按钮 */}
      <button
        onClick={mounted ? onUnmount : onMount}
        disabled={!mounted && !canMount}
        title={
          !mounted && !canMount
            ? '先打开一本书，才能把参考书挂载到它'
            : !mounted
              ? '挂载会替换当前已挂载的参考书'
              : undefined
        }
        className={`mt-3 w-full rounded-xl px-3 py-1.5 text-xs font-semibold transition-opacity ${
          mounted
            ? 'border border-[var(--border)] text-[var(--dim)] hover:opacity-80'
            : 'bg-[var(--accent-soft)] text-[var(--accent)] hover:opacity-80 disabled:cursor-not-allowed disabled:opacity-40'
        }`}
      >
        {mounted ? '⏏ 卸载（不再注入）' : canMount ? '📌 挂载到本书' : '📌 打开书后可挂载'}
      </button>
    </article>
  )
}

/** 空字段显示 — */
function Field({ label, value }: { label: string; value: string }) {
  return (
    <p>
      <span className="font-bold text-[var(--accent)]">【{label}】</span>
      <span className="whitespace-pre-wrap text-[var(--text)]">{value || '—'}</span>
    </p>
  )
}
