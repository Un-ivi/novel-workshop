import { useMemo, useState } from 'react'
import { useStore, lintKey } from '../store'
import { ViewHeader, Icon } from './Common'
import type { AuditIssue, LintFinding } from '../shared/types'

/** v2.5 本地筛查规则 id → 中文名与着色 */
const LINT_RULES: Record<string, { label: string; cls: string; dot: string }> = {
  body_state: { label: '身体状态矛盾', cls: 'bg-rose-400/10 text-rose-500', dot: 'bg-rose-400' },
  location_jump: { label: '位置瞬移', cls: 'bg-amber-400/10 text-amber-500', dot: 'bg-amber-400' },
  dead_reappear: { label: '死亡后复现', cls: 'bg-red-400/10 text-red-500', dot: 'bg-red-400' },
  possession_shift: { label: '持有物突变', cls: 'bg-sky-400/10 text-sky-500', dot: 'bg-sky-400' },
  identity_drift: { label: '身份漂移', cls: 'bg-violet-400/10 text-violet-500', dot: 'bg-violet-400' },
  foreshadow_timeline: { label: '伏笔时间线冲突', cls: 'bg-emerald-400/10 text-emerald-500', dot: 'bg-emerald-400' }
}

const lintRuleOf = (rule: string) => LINT_RULES[rule] ?? { label: rule, cls: FALLBACK_COLOR.chip, dot: FALLBACK_COLOR.dot }

/** 问题类型分组着色（chip / 端点圆点） */
const TYPE_COLORS: Record<string, { chip: string; dot: string }> = {
  人设: { chip: 'bg-rose-400/10 text-rose-500', dot: 'bg-rose-400' },
  时间线: { chip: 'bg-amber-400/10 text-amber-500', dot: 'bg-amber-400' },
  伏笔: { chip: 'bg-violet-400/10 text-violet-500', dot: 'bg-violet-400' },
  设定矛盾: { chip: 'bg-sky-400/10 text-sky-500', dot: 'bg-sky-400' },
  文风: { chip: 'bg-emerald-400/10 text-emerald-500', dot: 'bg-emerald-400' }
}
const FALLBACK_COLOR = { chip: 'bg-[var(--panel2)] text-[var(--dim)]', dot: 'bg-[var(--dim)]' }

const colorOf = (type: string) => TYPE_COLORS[type] ?? FALLBACK_COLOR

const fmtTime = (iso: string): string => {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

/** 按问题类型分组（保持出现顺序） */
function groupByType(issues: AuditIssue[]): [string, AuditIssue[]][] {
  const map = new Map<string, AuditIssue[]>()
  for (const issue of issues) {
    const list = map.get(issue.type) ?? []
    list.push(issue)
    map.set(issue.type, list)
  }
  return [...map.entries()]
}

/** 成稿体检（v4.3）+ 全书一致性审计（v2.2）+ 本地筛查（v2.5）三页签 */
export default function AuditView() {
  const story = useStore((s) => s.story)
  const [tab, setTab] = useState<'checkup' | 'ai' | 'local'>('checkup')

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-8 py-10">
        <ViewHeader title="成稿体检" desc="一次跑完本地规则与全书深审，按章节列出问题并一键修复" />
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
          还没有打开的作品，先去书架挑一本吧
        </div>
      </div>
    )
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="成稿体检" desc="一键体检人物 / 伏笔 / 时间线 / 设定一致性，标出问题章节并批量修复">
        <div className="flex gap-2">
          <button
            onClick={() => setTab('checkup')}
            className={`rounded-xl px-3.5 py-2 text-xs transition-all duration-300 ${
              tab === 'checkup'
                ? 'btn-grad font-semibold text-white'
                : 'border border-[var(--border)] bg-[var(--panel)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            🩺 成稿体检
          </button>
          <button
            onClick={() => setTab('local')}
            className={`rounded-xl px-3.5 py-2 text-xs transition-all duration-300 ${
              tab === 'local'
                ? 'btn-grad font-semibold text-white'
                : 'border border-[var(--border)] bg-[var(--panel)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            ⚡ 本地筛查
          </button>
          <button
            onClick={() => setTab('ai')}
            className={`rounded-xl px-3.5 py-2 text-xs transition-all duration-300 ${
              tab === 'ai'
                ? 'btn-grad font-semibold text-white'
                : 'border border-[var(--border)] bg-[var(--panel)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            🛡️ AI 深审
          </button>
        </div>
      </ViewHeader>

      {tab === 'checkup' ? <CheckupPanel /> : tab === 'ai' ? <AiAuditPanel /> : <LintPanel />}
    </div>
  )
}

/** v2.5 本地规则筛查：6 条规则零 LLM 扫描 → 可疑项 + 证据 + 按项 AI 复核 */
function LintPanel() {
  const story = useStore((s) => s.story)
  const config = useStore((s) => s.config)
  const lintFindings = useStore((s) => s.lintFindings)
  const lintRunning = useStore((s) => s.lintRunning)
  const lintError = useStore((s) => s.lintError)
  const lintReviewing = useStore((s) => s.lintReviewing)
  const lintReviews = useStore((s) => s.lintReviews)
  const lintBook = useStore((s) => s.lintBook)
  const lintAiReview = useStore((s) => s.lintAiReview)
  const dismissedLint = useStore((s) => s.dismissedLint)
  const dismissLintFinding = useStore((s) => s.dismissLintFinding)
  const createRevisionFromChapters = useStore((s) => s.createRevisionFromChapters)
  const selectChapter = useStore((s) => s.selectChapter)
  const setView = useStore((s) => s.setView)

  const chapters = story?.volumes.flatMap((v) => v.chapters) ?? []
  const chapterCount = chapters.length
  const hasKey = !!config?.apiKey
  const visibleFindings = useMemo(
    () => lintFindings.filter((f) => !dismissedLint.includes(lintKey(f))),
    [lintFindings, dismissedLint]
  )

  // 按规则分组（保持出现顺序）
  const groups = useMemo(() => {
    const map = new Map<string, LintFinding[]>()
    for (const f of visibleFindings) {
      const list = map.get(f.rule) ?? []
      list.push(f)
      map.set(f.rule, list)
    }
    return [...map.entries()]
  }, [visibleFindings])

  const jumpTo = (f: LintFinding) => {
    const ch = chapters[f.chapterIdx - 1]
    if (!ch) return
    void selectChapter(ch.id)
    setView('write')
  }

  const toRevision = async (f: LintFinding) => {
    const ch = chapters[f.chapterIdx - 1]
    if (!ch) return
    const review = lintReviews[lintKey(f)]
    const note = [f.evidence.join('；'), review?.suggestion].filter(Boolean).join('；')
    const id = await createRevisionFromChapters([ch.id], `处理 lint 可疑项（${f.rule}）`, { [ch.id]: note })
    if (id) setView('revision')
  }

  return (
    <>
      <div className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-sm font-semibold">6 条本地规则 · 关键词匹配 · 零模型调用</p>
            <p className="mt-1 text-xs leading-relaxed text-[var(--dim)]">
              身体状态矛盾 / 位置瞬移 / 死亡后复现 / 持有物突变 / 身份漂移 / 伏笔时间线冲突。
              扫描不花钱、秒级出结果，只是「可疑清单」——用 AI 复核确认后再动手。
            </p>
          </div>
          <button
            onClick={() => void lintBook()}
            disabled={lintRunning || chapterCount === 0}
            className="btn-grad flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            {lintRunning ? (
              <>
                <span className="save-dot" /> 扫描中…
              </>
            ) : (
              <>
                <Icon name="shield" size={14} /> {lintFindings.length ? '重新扫描' : '开始扫描'}
              </>
            )}
          </button>
        </div>
        {lintError && (
          <p className="mt-3 rounded-lg bg-red-400/10 px-3 py-2 text-xs text-red-500">{lintError}</p>
        )}
      </div>

      {visibleFindings.length > 0 ? (
        <div className="animate-rise space-y-5" style={{ animationDelay: '0.08s' }}>
          <p className="text-xs text-[var(--dim)]">
            共 {visibleFindings.length} 个可疑项
            {visibleFindings.length < lintFindings.length ? `（本会话已忽略 ${lintFindings.length - visibleFindings.length} 个）` : ''}
            ，按规则分组（置信度从高到低）。点「AI 复核」由模型结合上下文判断真伪，或直接定位/加入改稿。
          </p>
          {groups.map(([rule, findings]) => {
            const meta = lintRuleOf(rule)
            return (
              <section key={rule} className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
                <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
                  <span className={`h-2 w-2 rounded-full ${meta.dot}`} />
                  {meta.label}
                  <span className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${meta.cls}`}>
                    {findings.length}
                  </span>
                </h3>
                <div className="space-y-3">
                  {findings.map((f) => {
                    const key = lintKey(f)
                    const review = lintReviews[key]
                    const reviewing = lintReviewing === key
                    return (
                      <div key={key} className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
                        <div className="mb-2 flex flex-wrap items-center gap-1.5">
                          <button
                            onClick={() => jumpTo(f)}
                            disabled={!chapters[f.chapterIdx - 1]}
                            title={chapters[f.chapterIdx - 1] ? '跳到该章正文' : '对应章节已不存在'}
                            className="rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] font-medium tabular-nums text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
                          >
                            第{f.chapterIdx}章
                          </button>
                          {f.character && (
                            <span className="rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] text-[var(--text)]">
                              {f.character}
                            </span>
                          )}
                          <span className="rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] tabular-nums text-[var(--dim)]">
                            置信度 {f.confidence}
                          </span>
                          <span className="flex-1" />
                          <button
                            onClick={() => void lintAiReview(f)}
                            disabled={reviewing || !hasKey}
                            title={!hasKey ? '需要先配置 API Key' : '让 AI 结合上下文判断这条是否真问题'}
                            className="rounded-md border border-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
                          >
                            {reviewing ? '复核中…' : review ? '↻ 重新复核' : '✨ AI 复核'}
                          </button>
                        </div>
                        <ul className="space-y-1">
                          {f.evidence.map((ev, i) => (
                            <li key={i} className="rounded-md bg-[var(--panel)] px-2.5 py-1.5 text-xs leading-relaxed text-[var(--dim)]">
                              「{ev}」
                            </li>
                          ))}
                        </ul>
                        {review && (
                          <div className="mt-2 rounded-lg border border-[var(--accent)] bg-[var(--accent-soft)] px-3 py-2">
                            <p className="text-xs font-semibold">
                              AI 判定：
                              {review.verdict === 'confirmed'
                                ? '✅ 确认是问题'
                                : review.verdict === 'false_positive'
                                  ? '☑️ 误报'
                                  : '❓ 待定'}
                            </p>
                            {review.reason && <p className="mt-1 text-xs leading-relaxed text-[var(--dim)]">{review.reason}</p>}
                            {review.suggestion && (
                              <p className="mt-1 text-xs leading-relaxed text-[var(--dim)]">
                                <span className="font-semibold text-[var(--accent)]">建议：</span>
                                {review.suggestion}
                              </p>
                            )}
                          </div>
                        )}
                        <div className="mt-2 flex flex-wrap justify-end gap-1.5">
                          <button
                            onClick={() => jumpTo(f)}
                            disabled={!chapters[f.chapterIdx - 1]}
                            className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                          >
                            定位
                          </button>
                          <button
                            onClick={() => void toRevision(f)}
                            disabled={!chapters[f.chapterIdx - 1]}
                            className="rounded-md border border-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
                          >
                            加入改稿
                          </button>
                          <button
                            onClick={() => dismissLintFinding(key)}
                            className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-red-400 hover:text-red-400"
                          >
                            忽略
                          </button>
                        </div>
                      </div>
                    )
                  })}
                </div>
              </section>
            )
          })}
        </div>
      ) : (
        !lintRunning && (
          <div className="animate-rise rounded-2xl border border-dashed border-[var(--border)] p-12 text-center">
            <div className="float-soft text-5xl">⚡</div>
            <p className="mt-5 text-sm text-[var(--dim)]">
              {lintFindings.length === 0 && lintError ? '扫描出错，请重试' : '还没扫描过。'}
            </p>
            <p className="mt-2 text-xs leading-relaxed text-[var(--dim)] opacity-80">
              本地筛查按 6 条规则（身体状态 / 位置 / 死亡 / 持有物 / 身份 / 伏笔时间线）做关键词匹配，
              生成「可疑项 + 原文证据」清单。零模型调用、秒级出结果，再由你逐项决定是否 AI 复核。
            </p>
          </div>
        )
      )}
    </>
  )
}

/** v4.3 成稿体检：一次跑完本地筛查 + 全书深审，按章节汇总问题并一键修复 */
function CheckupPanel() {
  const story = useStore((s) => s.story)
  const autoQuality = useStore((s) => s.autoQuality)
  const runAutoQuality = useStore((s) => s.runAutoQuality)
  const createAndRunQualityRevision = useStore((s) => s.createAndRunQualityRevision)
  const lintFindings = useStore((s) => s.lintFindings)
  const dismissedLint = useStore((s) => s.dismissedLint)
  const selectChapter = useStore((s) => s.selectChapter)
  const setView = useStore((s) => s.setView)
  const [fixing, setFixing] = useState(false)

  if (!story) return null
  const chapters = story.volumes.flatMap((v) => v.chapters)
  const running = !!autoQuality?.running
  const checked = !!autoQuality && !running && autoQuality.phase === 'done'

  /** 按章节汇总：高置信本地可疑项 + 待处理一致性问题 */
  const rows = useMemo(() => {
    const map = new Map<number, { lint: number; audit: number; tags: Set<string> }>()
    const get = (idx: number) => {
      let r = map.get(idx)
      if (!r) {
        r = { lint: 0, audit: 0, tags: new Set<string>() }
        map.set(idx, r)
      }
      return r
    }
    for (const f of lintFindings) {
      if ((f.confidence ?? 0) < 80) continue
      if (dismissedLint.includes(lintKey(f))) continue
      const r = get(f.chapterIdx)
      r.lint += 1
      r.tags.add(LINT_RULES[f.rule]?.label ?? f.rule)
    }
    const idToIdx = new Map(chapters.map((c, i) => [c.id, i + 1]))
    for (const issue of story.audit?.issues ?? []) {
      if ((issue.status ?? 'pending') !== 'pending') continue
      const idxs = issue.chapterIds?.length
        ? issue.chapterIds.map((id) => idToIdx.get(id)).filter((x): x is number => !!x)
        : issue.chapterRefs.filter((r) => r >= 1 && r <= chapters.length)
      for (const idx of new Set(idxs)) {
        const r = get(idx)
        r.audit += 1
        r.tags.add(issue.type)
      }
    }
    return [...map.entries()]
      .map(([idx, v]) => ({ idx, lint: v.lint, audit: v.audit, tags: [...v.tags] }))
      .sort((a, b) => b.lint + b.audit - (a.lint + a.audit) || a.idx - b.idx)
  }, [lintFindings, dismissedLint, story.audit, chapters.length])

  const totalLint = rows.reduce((n, r) => n + r.lint, 0)
  const totalAudit = rows.reduce((n, r) => n + r.audit, 0)
  const hasIssues = rows.length > 0
  const lastAt = autoQuality?.at ?? story.audit?.runAt

  const jumpTo = (idx: number) => {
    const ch = chapters[idx - 1]
    if (!ch) return
    void selectChapter(ch.id)
    setView('write')
  }

  const fixAll = async () => {
    if (fixing || running || !hasIssues) return
    setFixing(true)
    try {
      const planId = await createAndRunQualityRevision()
      if (planId) setView('revision')
    } finally {
      setFixing(false)
    }
  }

  return (
    <>
      <div className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-sm font-semibold">一次体检：本地规则扫描 + 全书一致性深审</p>
            <p className="mt-1 text-xs leading-relaxed text-[var(--dim)]">
              本地规则秒级找出身体状态 / 位置 / 死亡 / 持有物 / 身份 / 伏笔时间线可疑点，再让 AI
              分批深审人设、时间线、伏笔与设定矛盾。结果按章节汇总，可直接一键修复。
            </p>
            {lastAt && <p className="mt-1 text-[11px] text-[var(--dim)]">上次体检：{fmtTime(lastAt)}</p>}
          </div>
          <button
            onClick={() => void runAutoQuality()}
            disabled={running || chapters.length === 0}
            className="btn-grad flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            {running ? (
              <>
                <span className="save-dot" /> 体检中…
              </>
            ) : (
              <>
                <Icon name="shield" size={14} /> {checked || autoQuality ? '重新体检' : '开始体检'}
              </>
            )}
          </button>
        </div>

        {running && (
          <div className="mt-4">
            <div className="h-2 overflow-hidden rounded-full bg-[var(--panel2)]">
              <div className="btn-grad h-full w-1/2 animate-pulse" />
            </div>
            <p className="mt-1.5 text-[11px] text-[var(--dim)]">
              {autoQuality?.phase === 'lint' ? '正在做本地规则扫描（零模型调用）…' : '正在做全书一致性深审…'}
            </p>
          </div>
        )}

        {autoQuality?.error && (
          <p className="mt-3 rounded-lg bg-amber-400/10 px-3 py-2 text-xs text-amber-500">
            体检未完成：{autoQuality.error}
          </p>
        )}
      </div>

      {hasIssues ? (
        <div className="animate-rise space-y-4" style={{ animationDelay: '0.08s' }}>
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[var(--border)] bg-[var(--panel)] px-5 py-4">
            <p className="text-sm">
              共 <span className="font-bold text-[var(--accent)]">{rows.length}</span> 章有问题 ·{' '}
              <span className="text-[var(--dim)]">
                高置信可疑项 {totalLint} · 一致性问题 {totalAudit}
              </span>
            </p>
            <button
              onClick={() => void fixAll()}
              disabled={fixing || running}
              className="btn-grad rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
            >
              {fixing ? '正在创建改稿…' : '一键修复全部问题'}
            </button>
          </div>

          <div className="overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)]">
            {rows.map((r, i) => {
              const ch = chapters[r.idx - 1]
              return (
                <div
                  key={r.idx}
                  className={`flex flex-wrap items-center gap-2 px-5 py-3 ${
                    i > 0 ? 'border-t border-[var(--border)]' : ''
                  }`}
                >
                  <button
                    onClick={() => jumpTo(r.idx)}
                    disabled={!ch}
                    className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[11px] font-semibold tabular-nums text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
                  >
                    第{r.idx}章
                  </button>
                  <span className="min-w-0 flex-1 truncate text-xs text-[var(--text)]">
                    {ch?.title || '（章节已不存在）'}
                  </span>
                  <span className="text-[11px] tabular-nums text-[var(--dim)]">
                    {r.lint > 0 && `可疑 ${r.lint}`}
                    {r.lint > 0 && r.audit > 0 && ' · '}
                    {r.audit > 0 && `一致性问题 ${r.audit}`}
                  </span>
                  <span className="flex flex-wrap gap-1">
                    {r.tags.slice(0, 3).map((t) => (
                      <span key={t} className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]">
                        {t}
                      </span>
                    ))}
                    {r.tags.length > 3 && (
                      <span className="rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] text-[var(--dim)]">
                        +{r.tags.length - 3}
                      </span>
                    )}
                  </span>
                  <button
                    onClick={() => jumpTo(r.idx)}
                    disabled={!ch}
                    className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    定位
                  </button>
                </div>
              )
            })}
          </div>
          <p className="text-[11px] leading-relaxed text-[var(--dim)]">
            「一键修复」会为以上章节创建一个改稿计划并立即开始改写，可在改稿页随时停止或逐章确认。
          </p>
        </div>
      ) : (
        !running && (
          <div className="animate-rise rounded-2xl border border-dashed border-[var(--border)] p-12 text-center">
            <div className="float-soft text-5xl">{checked ? '✅' : '🩺'}</div>
            <p className="mt-5 text-sm text-[var(--dim)]">
              {checked ? '这次体检没有发现明显问题。' : '还没有体检过。'}
            </p>
            <p className="mt-2 text-xs leading-relaxed text-[var(--dim)] opacity-80">
              {checked
                ? '可以放心通读；后续修改章节后建议再体检一次。'
                : '点上方「开始体检」，会先跑零成本的本地规则，再做一遍全书一致性深审。'}
            </p>
          </div>
        )
      )}
    </>
  )
}

/** v2.2 AI 分批深审 */
function AiAuditPanel() {
  const story = useStore((s) => s.story)
  const auditRunning = useStore((s) => s.auditRunning)
  const auditProgress = useStore((s) => s.auditProgress)
  const auditError = useStore((s) => s.auditError)
  const runAudit = useStore((s) => s.runAudit)
  const abortAudit = useStore((s) => s.abortAudit)
  const setAuditIssueStatus = useStore((s) => s.setAuditIssueStatus)
  const createRevisionFromChapters = useStore((s) => s.createRevisionFromChapters)
  const selectChapter = useStore((s) => s.selectChapter)
  const setView = useStore((s) => s.setView)
  const [scope, setScope] = useState<'whole' | 'volume'>('whole')
  const [volumeIdx, setVolumeIdx] = useState(0)
  const [showHandled, setShowHandled] = useState(false)

  const report = story?.audit ?? null
  const chapters = story?.volumes.flatMap((v) => v.chapters) ?? []
  const allIssues = report?.issues ?? []
  const pendingCount = allIssues.filter((i) => (i.status ?? 'pending') === 'pending').length
  const visibleIssues = showHandled
    ? allIssues
    : allIssues.filter((i) => (i.status ?? 'pending') === 'pending')
  const groups = useMemo(() => groupByType(visibleIssues), [visibleIssues])

  /** 问题涉及的现存章节 id（优先权威字段 chapterIds，旧报告回落到序号） */
  const issueChapterIds = (issue: { chapterIds?: string[]; chapterRefs: number[] }) => {
    const ids = issue.chapterIds?.length
      ? issue.chapterIds
      : issue.chapterRefs.map((r) => chapters[r - 1]?.id).filter((id): id is string => !!id)
    return Array.from(new Set(ids)).filter((id) => chapters.some((c) => c.id === id))
  }

  const jumpToIssue = (issue: { chapterIds?: string[]; chapterRefs: number[] }) => {
    const id = issueChapterIds(issue)[0]
    if (!id) return
    void selectChapter(id)
    setView('write')
  }

  const issueToRevision = async (issue: { chapterIds?: string[]; chapterRefs: number[]; description: string; suggestion: string }) => {
    const ids = issueChapterIds(issue)
    if (ids.length === 0) return
    const note = [issue.description, issue.suggestion].filter(Boolean).join('；')
    const notes = Object.fromEntries(ids.map((id) => [id, note]))
    const planId = await createRevisionFromChapters(ids, `审计问题：${issue.description.slice(0, 60)}`, notes)
    if (planId) setView('revision')
  }

  if (!story) return null

  const chapterCount = story.volumes.flatMap((v) => v.chapters).length
  const totalIssues = report?.issues.length ?? 0

  const start = () => {
    if (auditRunning || chapterCount === 0) return
    void runAudit(scope, scope === 'volume' ? volumeIdx : undefined)
  }

  return (
    <>
      {/* 控制条 */}
      <div className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <select
              value={scope}
              onChange={(e) => setScope(e.target.value as 'whole' | 'volume')}
              disabled={auditRunning}
              className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-1.5 text-sm outline-none disabled:opacity-50"
            >
              <option value="whole">全书（{chapterCount} 章）</option>
              <option value="volume" disabled={story.volumes.length === 0}>
                当前卷
              </option>
            </select>
            {scope === 'volume' && (
              <select
                value={volumeIdx}
                onChange={(e) => setVolumeIdx(Number(e.target.value))}
                disabled={auditRunning}
                className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-1.5 text-sm outline-none disabled:opacity-50"
              >
                {story.volumes.map((v, i) => (
                  <option key={v.id} value={i}>
                    {v.title || `第${i + 1}卷`}（{v.chapters.length} 章）
                  </option>
                ))}
              </select>
            )}
            {report && (
              <span className="text-xs text-[var(--dim)]">
                上次审计：{fmtTime(report.runAt)}（{report.scope === 'volume' ? '单卷' : '全书'}，{totalIssues} 个问题，{pendingCount} 个待处理）
              </span>
            )}
            {report && totalIssues > 0 && (
              <button
                onClick={() => setShowHandled((v) => !v)}
                className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
              >
                {showHandled ? '只看未处理' : `显示已处理（${totalIssues - pendingCount}）`}
              </button>
            )}
          </div>
          <div className="flex items-center gap-2">
            {auditRunning ? (
              <>
                <span className="flex items-center gap-1.5 text-xs text-[var(--accent)]">
                  <span className="save-dot" />
                  审计中…
                </span>
                <button
                  onClick={abortAudit}
                  className="rounded-lg border border-[var(--border)] px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:border-red-400 hover:text-red-400"
                >
                  停止
                </button>
              </>
            ) : (
              <button
                onClick={start}
                disabled={chapterCount === 0}
                className="btn-grad flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
              >
                <Icon name="shield" size={14} /> 开始审计
              </button>
            )}
          </div>
        </div>

        {/* 进度条 */}
        {auditRunning && (
          <div className="mt-4">
            <div className="h-2.5 overflow-hidden rounded-full bg-[var(--panel2)]">
              <div
                className="btn-grad h-full transition-all duration-500"
                style={{
                  width: `${Math.max(2, Math.round(((auditProgress?.batch ?? 0) / Math.max(1, auditProgress?.totalBatches ?? 1)) * 100))}%`
                }}
              />
            </div>
            <p className="mt-1.5 text-[11px] text-[var(--dim)]">
              批次 {auditProgress?.batch ?? 0} / {auditProgress?.totalBatches ?? 0}——每批 8 章正文 + 宪法 + 设定 + 人物状态 + 伏笔登记表
            </p>
          </div>
        )}

        {auditError && (
          <p className="mt-3 rounded-lg bg-red-400/10 px-3 py-2 text-xs text-red-500">审计失败：{auditError}</p>
        )}
      </div>

      {/* 问题清单 */}
      {report && totalIssues > 0 && (
        <div className="animate-rise space-y-6" style={{ animationDelay: '0.1s' }}>
          {groups.map(([type, issues]) => {
            const color = colorOf(type)
            return (
              <section key={type} className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
                <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
                  <span className={`h-2 w-2 rounded-full ${color.dot}`} />
                  {type}
                  <span className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${color.chip}`}>
                    {issues.length}
                  </span>
                </h3>
                <div className="space-y-3">
                  {issues.map((issue, i) => {
                    const status = issue.status ?? 'pending'
                    const ids = issueChapterIds(issue)
                    return (
                      <div key={issue.id ?? i} className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
                        <div className="mb-1.5 flex flex-wrap items-center gap-1.5">
                          {issue.chapterRefs.length > 0 ? (
                            issue.chapterRefs.map((r, idx) => {
                              const id = issue.chapterIds?.[idx] ?? chapters[r - 1]?.id
                              return (
                                <button
                                  key={r}
                                  onClick={() => {
                                    if (!id) return
                                    void selectChapter(id)
                                    setView('write')
                                  }}
                                  disabled={!id || !chapters.some((c) => c.id === id)}
                                  className="rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] font-medium tabular-nums text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
                                >
                                  第{r}章
                                </button>
                              )
                            })
                          ) : (
                            <span className="rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] text-[var(--dim)]">
                              全局
                            </span>
                          )}
                          {status !== 'pending' && (
                            <span
                              className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                                status === 'resolved' ? 'bg-emerald-400/15 text-emerald-500' : 'bg-[var(--panel)] text-[var(--dim)]'
                              }`}
                            >
                              {status === 'resolved' ? '已解决' : '已忽略'}
                            </span>
                          )}
                        </div>
                        <p className="text-sm leading-relaxed">{issue.description}</p>
                        {issue.suggestion && (
                          <p className="mt-1.5 text-xs leading-relaxed text-[var(--dim)]">
                            <span className="font-semibold text-[var(--accent)]">建议：</span>
                            {issue.suggestion}
                          </p>
                        )}
                        <div className="mt-2 flex flex-wrap justify-end gap-1.5">
                          <button
                            onClick={() => jumpToIssue(issue)}
                            disabled={ids.length === 0}
                            className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                          >
                            定位
                          </button>
                          <button
                            onClick={() => void issueToRevision(issue)}
                            disabled={ids.length === 0}
                            className="rounded-md border border-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:opacity-40"
                          >
                            加入改稿
                          </button>
                          {status === 'pending' ? (
                            <>
                              <button
                                onClick={() => issue.id && void setAuditIssueStatus(issue.id, 'ignored')}
                                disabled={!issue.id}
                                className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-amber-400 hover:text-amber-500 disabled:opacity-40"
                              >
                                忽略
                              </button>
                              <button
                                onClick={() => issue.id && void setAuditIssueStatus(issue.id, 'resolved')}
                                disabled={!issue.id}
                                className="rounded-md border border-emerald-400/60 px-2.5 py-1 text-[11px] text-emerald-500 transition-colors hover:bg-emerald-400/10 disabled:opacity-40"
                              >
                                标记已解决
                              </button>
                            </>
                          ) : (
                            <button
                              onClick={() => issue.id && void setAuditIssueStatus(issue.id, 'pending')}
                              disabled={!issue.id}
                              className="rounded-md border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                            >
                              重新打开
                            </button>
                          )}
                        </div>
                      </div>
                    )
                  })}
                </div>
              </section>
            )
          })}
          {visibleIssues.length === 0 && (
            <div className="rounded-2xl border border-dashed border-[var(--border)] p-8 text-center text-sm text-[var(--dim)]">
              没有待处理问题——已处理的条目可点上方「显示已处理」查看。
            </div>
          )}
        </div>
      )}

      {/* 空态 */}
      {(!report || totalIssues === 0) && !auditRunning && (
        <div className="animate-rise rounded-2xl border border-dashed border-[var(--border)] p-12 text-center">
          <div className="float-soft text-5xl">🛡️</div>
          {report ? (
            <p className="mt-5 text-sm text-[var(--dim)]">
              上次审计（{fmtTime(report.runAt)}）没有发现跨章问题——继续保持！
            </p>
          ) : (
            <>
              <p className="mt-5 text-sm text-[var(--dim)]">还没有审计报告。</p>
              <p className="mt-2 text-xs leading-relaxed text-[var(--dim)] opacity-80">
                审计会把全书正文按 8 章一批连同故事宪法、设定卡摘要、人物状态表、伏笔登记表交给模型对照，
                输出人设 / 时间线 / 伏笔 / 设定矛盾 / 文风五类问题清单，供修订与伏笔回收参考。
              </p>
            </>
          )}
        </div>
      )}
    </>
  )
}
