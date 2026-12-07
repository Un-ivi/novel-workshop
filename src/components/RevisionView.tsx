import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import { Icon, ViewHeader } from './Common'
import type { RevisionItem, RevisionItemState, RevisionPlan } from '../shared/types'

/** 影响面着色：impact 越大越显眼 */
const IMPACT_STYLE: Record<string, string> = {
  大: 'bg-rose-400/10 text-rose-500',
  中: 'bg-amber-400/10 text-amber-500',
  小: 'bg-emerald-400/10 text-emerald-500'
}
const IMPACT_FALLBACK = 'bg-[var(--panel2)] text-[var(--dim)]'

/** 条目标态样式与文案 */
const STATE_META: Record<RevisionItemState, { label: string; cls: string }> = {
  planned: { label: '待批准', cls: 'bg-[var(--panel2)] text-[var(--dim)]' },
  approved: { label: '已批准', cls: 'bg-[var(--accent-soft)] text-[var(--accent)]' },
  executed: { label: '已改稿', cls: 'bg-emerald-400/10 text-emerald-500' }
}

const PLAN_STATUS_META: Record<string, { label: string; cls: string }> = {
  planned: { label: '待执行', cls: 'bg-[var(--panel2)] text-[var(--dim)]' },
  paused: { label: '已暂停', cls: 'bg-amber-400/10 text-amber-500' },
  completed: { label: '已完成', cls: 'bg-emerald-400/10 text-emerald-500' }
}

const fmtTime = (iso: string): string => {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

const impactCls = (impact: string): string => IMPACT_STYLE[impact] ?? IMPACT_FALLBACK

/** 计划统计：已执行 / 已批准 / 待批准 */
function planStats(plan: RevisionPlan): { executed: number; approved: number; planned: number } {
  let executed = 0
  let approved = 0
  let planned = 0
  for (const it of plan.items) {
    if (it.state === 'executed') executed += 1
    else if (it.state === 'approved') approved += 1
    else planned += 1
  }
  return { executed, approved, planned }
}

/** 单条目：影响面 + 章节 + 修改要点编辑 + 批准闸门 */
function ItemRow({
  item,
  planId,
  disabled
}: {
  item: RevisionItem
  planId: string
  disabled: boolean
}) {
  const setRevisionItemState = useStore((s) => s.setRevisionItemState)
  const updateRevisionItemNotes = useStore((s) => s.updateRevisionItemNotes)
  const [draft, setDraft] = useState(item.notes)
  const meta = STATE_META[item.state]
  const executed = item.state === 'executed'

  // 外部（AI 重分析/批量批准）改动 notes 时同步草稿
  useEffect(() => {
    setDraft(item.notes)
  }, [item.notes])

  const commitNotes = () => {
    if (draft !== item.notes) void updateRevisionItemNotes(planId, item.chapterId, draft)
  }

  return (
    <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3.5">
      <div className="mb-1.5 flex flex-wrap items-center gap-2">
        <span className="rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] font-medium tabular-nums text-[var(--accent)]">
          {item.chapterIdx > 0 ? `第${item.chapterIdx}章` : '章节已删除'}
        </span>
        <span className="min-w-0 flex-1 truncate text-sm font-semibold">{item.title || '未命名章节'}</span>
        <span className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${impactCls(item.impact)}`}>
          影响{item.impact}
        </span>
        <span className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${meta.cls}`}>{meta.label}</span>
      </div>

      <textarea
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commitNotes}
        rows={Math.max(2, Math.ceil(draft.length / 32))}
        placeholder="本章修改要点"
        disabled={disabled || executed}
        className="editor-area field-sizing-content w-full resize-y rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-xs leading-relaxed text-[var(--dim)] outline-none transition-colors focus:border-[var(--accent)] focus:text-[var(--text)] disabled:opacity-70"
      />

      {!executed && (
        <div className="mt-2 flex items-center gap-2">
          {item.state === 'planned' ? (
            <button
              onClick={() => void setRevisionItemState(planId, item.chapterId, 'approved')}
              disabled={disabled}
              className="rounded-md border border-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
            >
              ✓ 批准改稿
            </button>
          ) : (
            <button
              onClick={() => void setRevisionItemState(planId, item.chapterId, 'planned')}
              disabled={disabled}
              className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-red-400 hover:text-red-400 disabled:opacity-40"
            >
              ↩ 撤回批准
            </button>
          )}
        </div>
      )}
    </div>
  )
}

/** 单个计划详情卡：条目清单 + 执行控制 + 进度 */
function PlanCard({ plan }: { plan: RevisionPlan }) {
  const revisionRunning = useStore((s) => s.revisionRunning)
  const revisionProgress = useStore((s) => s.revisionProgress)
  const runRevision = useStore((s) => s.runRevision)
  const abortRevision = useStore((s) => s.abortRevision)
  const approveAllRevisionItems = useStore((s) => s.approveAllRevisionItems)
  const deleteRevisionPlan = useStore((s) => s.deleteRevisionPlan)

  const stats = planStats(plan)
  const statusMeta = PLAN_STATUS_META[plan.status] ?? PLAN_STATUS_META.planned
  const runningThis = revisionRunning
  const pct =
    revisionProgress && revisionProgress.total > 0
      ? Math.round((revisionProgress.current / revisionProgress.total) * 100)
      : 0
  const runningChapter = plan.items.find((i) => i.chapterIdx === revisionProgress?.chapterIdx)

  return (
    <div className="animate-rise overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)]">
      {/* 头部 */}
      <div className="border-b border-[var(--border)] p-4">
        <div className="mb-2 flex flex-wrap items-center gap-2">
          <span className="text-xs text-[var(--dim)]">{fmtTime(plan.createdAt)}</span>
          <span className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${statusMeta.cls}`}>
            {statusMeta.label}
          </span>
          {plan.snapshotTaken && (
            <span className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]" title="执行前已自动全书快照（可回滚）">
              📦 已快照
            </span>
          )}
          <span className="flex-1" />
          <span className="text-[11px] tabular-nums text-[var(--dim)]">
            {plan.items.length} 章 · 已改 {stats.executed} · 已批 {stats.approved} · 待批 {stats.planned}
          </span>
        </div>
        <p className="rounded-lg bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed">{plan.instruction}</p>

        {/* 操作条 */}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          {runningThis ? (
            <>
              <button
                onClick={abortRevision}
                className="flex items-center gap-1.5 rounded-lg border border-[var(--border)] px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:border-red-400 hover:text-red-400"
              >
                <span className="save-dot" /> 停止改稿
              </button>
              <span className="text-xs text-[var(--dim)]">
                {revisionProgress
                  ? `${revisionProgress.phase === 'saving' ? '落盘中' : '改写中'} · ${revisionProgress.current}/${revisionProgress.total}${runningChapter ? `《${runningChapter.title}》` : ''}`
                  : '准备中…'}
              </span>
            </>
          ) : (
            <>
              <button
                onClick={() => runRevision(plan.id)}
                disabled={stats.approved === 0}
                title={stats.approved === 0 ? '先把要改的章节标记为「已批准」' : '按批（≤3 章）串行改写，可随时停止后继续'}
                className="btn-grad flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
              >
                <Icon name="write" size={14} /> 执行改稿（{stats.approved} 章已批）
              </button>
              {stats.planned > 0 && (
                <button
                  onClick={() => void approveAllRevisionItems(plan.id)}
                  className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
                >
                  全部批准（{stats.planned}）
                </button>
              )}
              <span className="flex-1" />
              <button
                onClick={() => {
                  if (window.confirm('删除这份改稿计划？已改写的章节正文不受影响。')) void deleteRevisionPlan(plan.id)
                }}
                className="rounded-lg px-2.5 py-2 text-xs text-[var(--dim)] transition-colors hover:text-red-500"
              >
                删除计划
              </button>
            </>
          )}
        </div>

        {/* 进度条 */}
        {runningThis && revisionProgress && (
          <div className="mt-3">
            <div className="h-2.5 overflow-hidden rounded-full bg-[var(--panel2)]">
              <div className="btn-grad h-full transition-all duration-500" style={{ width: `${Math.max(3, pct)}%` }} />
            </div>
          </div>
        )}
      </div>

      {/* 条目清单 */}
      <div className="space-y-2.5 p-4">
        {plan.items.length === 0 ? (
          <p className="py-6 text-center text-xs text-[var(--dim)]">该计划没有受影响章节</p>
        ) : (
          plan.items.map((it) => (
            <ItemRow key={it.chapterId} item={it} planId={plan.id} disabled={runningThis} />
          ))
        )}
      </div>
    </div>
  )
}

/** 全书改稿指令（v2.5）：指令 → 受影响章节清单 → 逐章批准 → 批量执行 */
export default function RevisionView() {
  const story = useStore((s) => s.story)
  const config = useStore((s) => s.config)
  const revisionPlans = useStore((s) => s.revisionPlans)
  const activeRevisionId = useStore((s) => s.activeRevisionId)
  const revisionAnalyzing = useStore((s) => s.revisionAnalyzing)
  const revisionRunning = useStore((s) => s.revisionRunning)
  const revisionError = useStore((s) => s.revisionError)
  const analyzeRevision = useStore((s) => s.analyzeRevision)
  const setActiveRevision = useStore((s) => s.setActiveRevision)
  const loadRevisions = useStore((s) => s.loadRevisions)

  const [instruction, setInstruction] = useState('')

  // 进入视图时确保计划列表已加载（openBook 已触发一次，这里兜底切换场景）
  useEffect(() => {
    if (story && revisionPlans.length === 0) void loadRevisions()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [story?.id])

  const activePlan = useMemo(
    () => revisionPlans.find((p) => p.id === activeRevisionId) ?? revisionPlans[0] ?? null,
    [revisionPlans, activeRevisionId]
  )

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="全书改稿" desc="一句话指令，AI 找出受影响章节并逐章改写——你批准才动手" />
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
          还没有打开的作品，先去书架挑一本吧
        </div>
      </div>
    )
  }

  const chapterCount = story.volumes.flatMap((v) => v.chapters).length
  const hasKey = !!config?.apiKey

  const startAnalyze = async () => {
    const plan = await analyzeRevision(instruction)
    if (plan) setInstruction('')
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader
        title="全书改稿"
        desc="写一句改稿要求，AI 先分析出受影响章节与修改要点；你逐条批准后，才会按批（≤3 章）改写——执行前自动全书快照"
      >
        <span className="rounded-full bg-[var(--accent-soft)] px-3 py-1 text-xs font-medium text-[var(--accent)]">
          {chapterCount} 章
        </span>
      </ViewHeader>

      {/* 指令输入 */}
      <div className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
        <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
          <Icon name="spark" size={15} className="text-[var(--accent)]" /> 改稿指令
        </h3>
        <textarea
          value={instruction}
          onChange={(e) => setInstruction(e.target.value)}
          rows={3}
          disabled={revisionAnalyzing || revisionRunning}
          placeholder="例如：把主角的性格从懦弱改为沉稳果决，所有表现懦弱的段落都要调整；统一把「灵气」改称「元力」。"
          className="editor-area w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)] disabled:opacity-60"
        />
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <button
            onClick={() => void startAnalyze()}
            disabled={!instruction.trim() || revisionAnalyzing || revisionRunning || !hasKey}
            title={!hasKey ? '需要先在设置里配置 API Key' : ''}
            className="btn-grad flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            {revisionAnalyzing ? (
              <>
                <span className="save-dot" /> 分析中…
              </>
            ) : (
              <>
                <Icon name="spark" size={14} /> 分析受影响章节
              </>
            )}
          </button>
          <span className="text-xs text-[var(--dim)]">
            分析只调用一次模型，产出章节清单；不改动任何正文
          </span>
        </div>
        {revisionError && (
          <p className="mt-3 rounded-lg bg-red-400/10 px-3 py-2 text-xs text-red-500">{revisionError}</p>
        )}
      </div>

      {/* 计划选择器 */}
      {revisionPlans.length > 0 && (
        <div className="animate-fade mb-4 flex flex-wrap gap-2">
          {revisionPlans.map((p) => {
            const stats = planStats(p)
            const activePlanId = activePlan?.id === p.id
            return (
              <button
                key={p.id}
                onClick={() => setActiveRevision(p.id)}
                className={`flex items-center gap-2 rounded-xl px-3.5 py-2 text-xs transition-all duration-300 ${
                  activePlanId
                    ? 'btn-grad font-semibold text-white'
                    : 'border border-[var(--border)] bg-[var(--panel)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
                }`}
              >
                <span className={`rounded-full px-1.5 text-[10px] ${activePlanId ? 'bg-white/25' : 'bg-[var(--panel2)]'}`}>
                  {stats.executed}/{p.items.length}
                </span>
                <span className="max-w-[220px] truncate">{p.instruction}</span>
              </button>
            )
          })}
        </div>
      )}

      {/* 当前计划 */}
      {activePlan ? (
        <PlanCard plan={activePlan} />
      ) : (
        <div className="animate-rise rounded-2xl border border-dashed border-[var(--border)] p-12 text-center">
          <div className="float-soft text-5xl">✍️</div>
          <p className="mt-5 text-sm text-[var(--dim)]">还没有改稿计划。</p>
          <p className="mt-2 text-xs leading-relaxed text-[var(--dim)] opacity-80">
            在上面写一句改稿要求，点「分析受影响章节」——AI 会列出要改的章节和每章要点。
            逐条批准后点「执行改稿」，系统按 3 章一批串行改写，每批落盘，随时可停止续跑。
          </p>
        </div>
      )}
    </div>
  )
}
