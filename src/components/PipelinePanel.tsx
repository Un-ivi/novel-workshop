import { useEffect, useState } from 'react'
import { useStore } from '../store'
import { diffLines } from '../shared/algorithms'
import type { DiffRow, MemoryProgressEvent } from '../shared/types'

/* ---------- 阶段图标 ---------- */
const STAGE_ICON: Record<string, string> = {
  plan: '📋',
  draft: '✍️',
  critique: '🗡️',
  revise: '🔧',
  finalize: '🪝',
  foreshadow: '🕸️',
  summarize: '📝',
  characters: '👥',
  done: '✅'
}

const STAGE_NAME: Record<string, string> = {
  plan: '章纲规划',
  draft: '初稿',
  critique: '毒舌编辑',
  revise: '修订',
  finalize: '章末钩子',
  foreshadow: '伏笔登记',
  summarize: '摘要入链',
  characters: '人物状态',
  done: '完成'
}

const STAGE_ORDER = ['plan', 'draft', 'critique', 'revise', 'finalize', 'foreshadow', 'summarize', 'characters']

/* ---------- v2.3（N2）：对比初稿差异弹窗（LCS 行级 diff，零第三方库） ---------- */
function DiffModal({ chapterId, onClose }: { chapterId: string; onClose: () => void }) {
  const story = useStore((s) => s.story)
  // 该章是编辑器打开章时用实时缓冲；否则从磁盘读正文
  const openContent = useStore((s) => (s.chapterId === chapterId ? s.content : null))
  const [loaded, setLoaded] = useState('')
  const [mode, setMode] = useState<'draft' | 'hooks'>('draft')

  useEffect(() => {
    if (openContent !== null || !story) return
    let cancelled = false
    window.api
      .loadChapter(story.id, chapterId)
      .then((c) => !cancelled && setLoaded(c))
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [story?.id, chapterId, openContent])

  const meta = story?.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)
  if (!story || !meta) return null

  const current = openContent ?? loaded
  const base = (mode === 'draft' ? meta.draft : meta.hook) ?? ''
  const rows: DiffRow[] = current ? diffLines(base, current) : []
  const added = rows.filter((r) => r.type === 'add').length
  const removed = rows.filter((r) => r.type === 'del').length

  const rowCls = (t: DiffRow['type']) =>
    t === 'same'
      ? 'text-[var(--dim)] opacity-80'
      : t === 'add'
        ? 'bg-emerald-400/10 text-emerald-500'
        : 'bg-red-400/10 text-red-500 line-through decoration-red-400/60'

  return (
    <div className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-8" onClick={onClose}>
      <div
        className="animate-scale flex max-h-[82vh] w-full max-w-3xl flex-col rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-base font-bold">🆚 对比{mode === 'draft' ? '初稿' : '初版钩子'} — 《{meta.title}》</h3>
          <button onClick={onClose} className="rounded-md px-2 py-1 text-xs text-[var(--dim)] hover:text-[var(--text)]">
            ✕ 关闭
          </button>
        </div>
        <div className="mb-3 flex items-center gap-2 text-xs">
          {(meta.draft ? (['draft', 'hooks'] as const) : (['hooks'] as const)).map((m) => (
            <button
              key={m}
              onClick={() => setMode(m)}
              className={`rounded-full px-3 py-1 font-medium transition-colors ${
                mode === m ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--dim)] hover:text-[var(--text)]'
              }`}
            >
              {m === 'draft' ? '修订前初稿' : '初版章末钩子'}
            </button>
          ))}
          <span className="ml-auto text-[var(--dim)]">
            +{added} 行 / −{removed} 行
          </span>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto rounded-xl bg-[var(--panel2)] p-4 font-mono text-xs leading-6">
          {rows.length === 0 ? (
            <p className="py-6 text-center text-[var(--dim)]">当前章编辑器内容为空，先切换到该章再对比。</p>
          ) : (
            rows.map((r, i) => (
              <div key={i} className={`whitespace-pre-wrap rounded px-1.5 ${rowCls(r.type)}`}>
                <span className="mr-2 select-none opacity-50">
                  {r.type === 'add' ? '+' : r.type === 'del' ? '−' : ' '}
                </span>
                {r.text || ' '}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  )
}

/* ---------- 章末钩子挑选卡（数据源：章元数据 hooks，3 版常驻可随时重挑） ---------- */
export function HookPicker() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.hookPickerChapterId)
  const applyHook = useStore((s) => s.applyHook)
  const closeHookPicker = useStore((s) => s.closeHookPicker)
  const [expanded, setExpanded] = useState<Record<number, boolean>>({})

  if (!story || !chapterId) return null
  const meta = story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)
  const hooks = meta?.hooks ?? []
  if (!hooks.length) return null
  const chosen = meta?.hook

  const labels = ['A · 悬念反转', 'B · 危机', 'C · 谜团/情绪爆点']

  return (
    <div className="animate-fade mt-3 space-y-2">
      <div className="flex items-center justify-between">
        <p className="text-xs font-semibold text-[var(--accent)]">
          🪝 章末钩子 3 版候选（已默认采用第 1 版，可换）
        </p>
        <button
          onClick={() => closeHookPicker()}
          title="章元数据会保留 3 版候选，可随时重新打开挑选"
          className="rounded-md px-2 py-1 text-[11px] text-[var(--dim)] transition-colors hover:text-[var(--text)]"
        >
          稍后再挑
        </button>
      </div>
      {hooks.map((h, i) => {
        const active = chosen === h
        const open = expanded[i]
        return (
          <div
            key={i}
            className={`rounded-xl border p-3 transition-colors ${
              active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border)] bg-[var(--panel)]'
            }`}
          >
            <div className="mb-1.5 flex items-center justify-between">
              <span className="text-[10px] font-semibold text-[var(--dim)]">{labels[i] ?? `版本 ${i + 1}`}</span>
              {active ? (
                <span className="text-[10px] font-medium text-[var(--accent)]">✓ 已采用</span>
              ) : (
                <button
                  onClick={() => void applyHook(chapterId, i)}
                  className="rounded-md bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] hover:opacity-80"
                >
                  采用此版
                </button>
              )}
            </div>
            <p
              onClick={() => setExpanded((e) => ({ ...e, [i]: !e[i] }))}
              title={open ? '点击收起' : '点击展开全文'}
              className={`cursor-pointer whitespace-pre-wrap text-xs leading-relaxed text-[var(--dim)] ${open ? '' : 'line-clamp-3'}`}
            >
              {h}
            </p>
          </div>
        )
      })}
    </div>
  )
}

/* ---------- 流水线面板（嵌入大纲视图） ---------- */
export default function PipelinePanel() {
  const story = useStore((s) => s.story)
  const genState = useStore((s) => s.genState)
  const pipelineStage = useStore((s) => s.pipelineStage)
  const pipelineLog = useStore((s) => s.pipelineLog)
  const updatePipeline = useStore((s) => s.updatePipeline)
  const updateHooksConfig = useStore((s) => s.updateHooksConfig)
  const stopGenerate = useStore((s) => s.stopGenerate)
  const config = useStore((s) => s.config)
  const chapterId = useStore((s) => s.chapterId)
  const pickerChapterId = useStore((s) => s.hookPickerChapterId)
  const hookPickerVisible = useStore((s) => s.hookPickerVisible)
  const openHookPicker = useStore((s) => s.openHookPicker)
  const memoryBusy = useStore((s) => s.memoryBusy)
  const applyMemoryRefresh = useStore((s) => s.applyMemoryRefresh)
  const refreshVolumeMemory = useStore((s) => s.refreshVolumeMemory)
  const showToast = useStore((s) => s.showToast)
  // v2.3（N2）：对比初稿弹窗目标章
  const [diffChapterId, setDiffChapterId] = useState<string | null>(null)
  /* v4.4：全书补全记忆的进度 */
  const [batchRunning, setBatchRunning] = useState(false)
  const [memProgress, setMemProgress] = useState<MemoryProgressEvent | null>(null)
  const [memErrors, setMemErrors] = useState(0)

  if (!story) return null
  const p = story.pipeline
  const currentStage = pipelineStage?.itemId
    ? story.outline.find((o) => o.id === pipelineStage.itemId)?.id === pipelineStage.itemId
      ? pipelineStage
      : null
    : null
  const activeIdx = currentStage ? STAGE_ORDER.indexOf(currentStage.stage) : -1

  // 重新打开挑选：优先流水线最后处理的章，否则当前章
  const pickerTarget = story.volumes
    .flatMap((v) => v.chapters)
    .find((c) => c.id === (pickerChapterId ?? chapterId))
  const hasHookCandidates = (pickerTarget?.hooks?.length ?? 0) > 0

  const toggle = (key: 'plan' | 'draft' | 'critique' | 'revise') => () => {
    void updatePipeline({ [key]: !p[key] } as Partial<typeof p>)
  }

  // v4.4：缺少剧情档案的章节数（有正文但未入记忆链）
  const bookChapters = story.volumes.flatMap((v) => v.chapters)
  const missingMemory = bookChapters.filter((c) => {
    if (c.wordCount === 0) return false
    const e = story.memory.sceneSummaries.find((x) => x.key === c.id)
    return !e || !e.text.trim()
  }).length
  const maintainedMemory = bookChapters.filter((c) => {
    const e = story.memory.sceneSummaries.find((x) => x.key === c.id)
    return !!e && !!e.text.trim()
  }).length

  /** v4.4：逐章补全缺失剧情档案（导入旧稿 / 手动写作章节） */
  const runMemoryRefresh = async () => {
    if (batchRunning || memoryBusy || genState.running || missingMemory === 0) return
    if (
      !window.confirm(
        `将为 ${missingMemory} 个缺少剧情档案的章节逐章生成摘要，可能消耗少量额度。继续吗？`
      )
    ) {
      return
    }
    setBatchRunning(true)
    setMemErrors(0)
    setMemProgress({ bookId: story.id, done: 0, total: missingMemory, title: '' })
    const offProgress = window.api.onMemoryProgress((e) => {
      if (e.bookId === story.id) setMemProgress(e)
    })
    const offError = window.api.onMemoryError((e) => {
      if (e.bookId === story.id) setMemErrors((n) => n + 1)
    })
    try {
      const fresh = await window.api.memoryRefreshMissing(story.id)
      applyMemoryRefresh(fresh)
      const left = fresh.volumes
        .flatMap((v) => v.chapters)
        .filter((c) => {
          const e = fresh.memory.sceneSummaries.find((x) => x.key === c.id)
          return !e || !e.text.trim()
        }).length
      showToast(left > 0 ? `记忆补全结束，仍有 ${left} 章未能生成` : '全书剧情档案已补全')
    } catch (e) {
      const msg = typeof e === 'string' ? e : e instanceof Error ? e.message : String(e)
      showToast(`记忆补全失败：${msg}`)
    } finally {
      offProgress()
      offError()
      setBatchRunning(false)
      setMemProgress(null)
    }
  }

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-bold">⚙️ 章级流水线</h2>
        <span className="text-xs text-[var(--dim)]">
          {genState.running
            ? `运行中：${STAGE_ICON[currentStage?.stage ?? ''] ?? ''} ${currentStage?.message ?? STAGE_NAME[currentStage?.stage ?? ''] ?? '准备中'}`
            : '空闲 · 生成正文时按以下阶段自动流转'}
        </span>
      </div>

      {/* 阶段开关 */}
      <div className="mb-4 flex flex-wrap items-center gap-2">
        {(
          [
            ['plan', '📋 章纲规划'],
            ['draft', '✍️ 初稿'],
            ['critique', '🗡️ 毒舌编辑'],
            ['revise', '🔧 修订']
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            onClick={toggle(key)}
            disabled={genState.running}
            title="书级开关：关闭则流水线直连下一阶段（省额度）"
            className={`rounded-full px-3 py-1.5 text-xs font-medium transition-colors disabled:opacity-50 ${
              p[key]
                ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border border-[var(--border)] text-[var(--dim)] line-through opacity-60'
            }`}
          >
            {label} {p[key] ? '开' : '关'}
          </button>
        ))}
        <label className="ml-1 flex items-center gap-1.5 text-xs text-[var(--dim)]">
          修订轮数上限
          <select
            value={p.maxReviseRounds}
            onChange={(e) => void updatePipeline({ maxReviseRounds: Number(e.target.value) })}
            disabled={genState.running}
            className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 py-1 outline-none"
          >
            {[1, 2, 3].map((n) => (
              <option key={n} value={n}>{n}</option>
            ))}
          </select>
        </label>
        <label className="ml-1 flex items-center gap-1.5 text-xs text-[var(--dim)]">
          章末钩子 3 版
          <input
            type="checkbox"
            checked={story.hooks.enabled}
            onChange={(e) => void updateHooksConfig({ enabled: e.target.checked })}
            disabled={genState.running}
            className="accent-[var(--accent)]"
          />
        </label>
        <label className="ml-1 flex items-center gap-1.5 text-xs text-[var(--dim)]">
          人物状态自动更新
          <input
            type="checkbox"
            checked={p.updateCharacters}
            onChange={(e) => void updatePipeline({ updateCharacters: e.target.checked })}
            disabled={genState.running}
            title="流水线每章结束自动提取人物位置/状态/携带/情绪，注入后续章纲（关闭则仅手动维护）"
            className="accent-[var(--accent)]"
          />
        </label>
        <label className="ml-1 flex items-center gap-1.5 text-xs text-[var(--dim)]">
          写作时自动维护记忆
          <input
            type="checkbox"
            checked={!!p.autoMemory}
            onChange={(e) => void updatePipeline({ autoMemory: e.target.checked })}
            disabled={genState.running}
            title="手动写作保存后静置 45 秒，自动刷新本章剧情档案（默认关闭，避免悄悄消耗额度）"
            className="accent-[var(--accent)]"
          />
        </label>
        {genState.running && (
          <button
            onClick={() => stopGenerate()}
            className="ml-auto rounded-md bg-[var(--panel2)] px-2.5 py-1 text-xs font-semibold text-[var(--dim)] transition-colors hover:text-red-500"
          >
            ⏹ 中断流水线
          </button>
        )}
      </div>

      {/* v4.4：记忆维护状态 + 补全入口（导入旧稿、手动写作的章节） */}
      <div className="mb-4 flex flex-wrap items-center gap-2 rounded-xl border border-dashed border-[var(--border)] bg-[var(--panel2)] px-3 py-2">
        <span className="text-[11px] text-[var(--dim)]">
          🧠 已入链 {maintainedMemory} 章
          {missingMemory > 0 ? ` · 缺 ${missingMemory} 章` : ' · 全部已维护'}
          {memProgress && ` · 进度 ${memProgress.done}/${memProgress.total}`}
          {memProgress?.title ? `（${memProgress.title}）` : ''}
          {memErrors > 0 ? ` · 失败 ${memErrors} 章` : ''}
        </span>
        <div className="ml-auto flex items-center gap-2">
          {batchRunning ? (
            <button
              onClick={() => window.api.memoryRefreshAbort()}
              className="rounded-md bg-[var(--panel)] px-2.5 py-1 text-[11px] font-semibold text-[var(--dim)] transition-colors hover:text-red-500"
            >
              ⏹ 停止
            </button>
          ) : (
            <>
              {/* v4.4：远层记忆——把各章档案压缩成卷摘要 */}
              <button
                onClick={() => void refreshVolumeMemory()}
                disabled={maintainedMemory === 0 || memoryBusy || genState.running}
                title="把本卷各章剧情档案压缩成 200-300 字卷摘要（每卷一次调用），补充远层记忆"
                className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] font-semibold text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-50"
              >
                {memoryBusy ? '更新中…' : '更新卷摘要'}
              </button>
              <button
                onClick={() => void runMemoryRefresh()}
                disabled={missingMemory === 0 || memoryBusy || genState.running}
                title="为缺少剧情档案的章节逐章生成摘要，让后续章节的前情更准确"
                className="rounded-md bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-opacity hover:opacity-80 disabled:cursor-not-allowed disabled:opacity-50"
              >
                补全缺失记忆
              </button>
            </>
          )}
        </div>
      </div>

      {/* 阶段轨道 */}
      <div className="mb-4 flex items-center gap-1.5 overflow-x-auto pb-1">
        {STAGE_ORDER.map((st, i) => {
          const on = genState.running && activeIdx === i
          const passed = genState.running && activeIdx > i
          return (
            <div key={st} className="flex items-center gap-1.5">
              <span
                className={`flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  on
                    ? 'btn-grad text-white'
                    : passed
                      ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'bg-[var(--panel2)] text-[var(--dim)]'
                }`}
                title={!p[st as 'plan'] && ['plan', 'draft', 'critique', 'revise'].includes(st) ? '该阶段已关闭' : STAGE_NAME[st]}
              >
                {STAGE_ICON[st]} {STAGE_NAME[st]}
                {currentStage?.stage === 'revise' && currentStage.round ? ` ${currentStage.round}/${p.maxReviseRounds}` : ''}
              </span>
              {i < STAGE_ORDER.length - 1 && <span className="text-[10px] text-[var(--dim)] opacity-50">›</span>}
            </div>
          )
        })}
      </div>

      {/* 钩子挑选卡：展开中直接展示；收起时若有候选提供"重新打开"入口 */}
      {hookPickerVisible ? (
        <HookPicker />
      ) : (
        hasHookCandidates && (
          <div className="mt-3 flex items-center justify-between rounded-xl border border-dashed border-[var(--border)] bg-[var(--panel2)] px-3 py-2">
            <span className="text-[11px] text-[var(--dim)]">🪝 有 {pickerTarget?.hooks?.length} 版章末钩子候选待挑选</span>
            <button
              onClick={() => openHookPicker()}
              className="rounded-md bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] hover:opacity-80"
            >
              重新打开挑选
            </button>
          </div>
        )
      )}

      {/* v2.3（N2）：对比初稿入口（流水线修订会保留修订前初稿到章元数据 draft） */}
      {pickerTarget?.draft && (
        <div className="mt-2 flex items-center justify-between rounded-xl border border-dashed border-[var(--border)] bg-[var(--panel2)] px-3 py-2">
          <span className="text-[11px] text-[var(--dim)]">
            🆚 《{pickerTarget.title}》保留了修订前的 AI 初稿，可对比查看改动
          </span>
          <button
            onClick={() => setDiffChapterId(pickerTarget.id)}
            className="rounded-md bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] hover:opacity-80"
          >
            对比初稿
          </button>
        </div>
      )}

      {diffChapterId && <DiffModal chapterId={diffChapterId} onClose={() => setDiffChapterId(null)} />}

      {/* 日志 */}
      {pipelineLog.length > 0 && (
        <div className="mt-3 max-h-40 overflow-y-auto rounded-xl bg-[var(--panel2)] p-3">
          {pipelineLog.map((l, i) => (
            <p key={`${l.at}-${i}`} className="text-[11px] leading-5 text-[var(--dim)]">
              <span className="tabular-nums opacity-70">{l.at}</span>
              <span className="mx-1.5 font-medium text-[var(--text)]">{l.stage}</span>
              {l.message}
            </p>
          ))}
        </div>
      )}

      <p className="mt-3 text-[11px] text-[var(--dim)]">
        💡 关闭「毒舌编辑/修订」可省约一半额度（{!config?.apiKey ? '生成前请先配置 API Key' : '流水线由大纲页「生成正文」触发'}）。
      </p>
    </div>
  )
}
