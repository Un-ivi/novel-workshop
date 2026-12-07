import { useEffect, useState } from 'react'
import { pendingOutlineItems, useStore } from '../store'

/**
 * v4.3：全局生成中心。
 * 把「一键成书」的后台进度从大纲页解放出来：任何视图都能看到当前章、阶段、进度，
 * 支持停止、暂停后续跑、失败重试；不取代大纲页原有的流水线面板。
 */

const STAGE_LABEL: Record<string, string> = {
  plan: '规划章纲',
  draft: '撰写初稿',
  critique: '审稿',
  revise: '修订',
  finalize: '定稿',
  foreshadow: '登记伏笔',
  summarize: '更新摘要',
  characters: '更新人物',
  done: '完成'
}

export default function GenerationCenter() {
  const story = useStore((s) => s.story)
  const genState = useStore((s) => s.genState)
  const pipelineStage = useStore((s) => s.pipelineStage)
  const stopGenerate = useStore((s) => s.stopGenerate)
  const generateAll = useStore((s) => s.generateAll)
  const setView = useStore((s) => s.setView)
  const autoQuality = useStore((s) => s.autoQuality)
  const auditProgress = useStore((s) => s.auditProgress)
  const runAutoQuality = useStore((s) => s.runAutoQuality)
  const dismissAutoQuality = useStore((s) => s.dismissAutoQuality)
  const createQualityRevision = useStore((s) => s.createQualityRevision)
  const abortAudit = useStore((s) => s.abortAudit)
  const autoRunPlan = useStore((s) => s.autoRunPlan)
  const setAutoRunPlan = useStore((s) => s.setAutoRunPlan)
  const revisionRunning = useStore((s) => s.revisionRunning)
  const revisionProgress = useStore((s) => s.revisionProgress)
  const revisionError = useStore((s) => s.revisionError)
  const activeRevisionId = useStore((s) => s.activeRevisionId)
  const abortRevision = useStore((s) => s.abortRevision)
  const autoRevisionPlanId = useStore((s) => s.autoRevisionPlanId)
  const setAutoRevisionPlanId = useStore((s) => s.setAutoRevisionPlanId)

  const [collapsed, setCollapsed] = useState(false)
  const [dismissed, setDismissed] = useState(false)
  const [continuing, setContinuing] = useState(false)
  const [planning, setPlanning] = useState(false)
  /** 运行中每 10 秒刷一次界面，让「已用时 / 预计剩余」持续更新 */
  const [, setTick] = useState(0)

  useEffect(() => {
    if (genState.running) {
      setDismissed(false)
      setCollapsed(false)
    }
  }, [genState.running])

  useEffect(() => {
    if (!genState.running) return
    const t = window.setInterval(() => setTick((n) => n + 1), 10000)
    return () => window.clearInterval(t)
  }, [genState.running])

  if (!story || genState.total <= 0) return null

  const finished = !genState.running && genState.done >= genState.total && !genState.lastError
  const paused = !genState.running && !finished
  /** 打开书时恢复的待生成状态：还没点过「继续生成」 */
  const waiting = paused && genState.startedAt === 0 && genState.done === 0
  const percent = genState.total > 0 ? Math.min(100, Math.round((genState.done / genState.total) * 100)) : 0
  const pending = pendingOutlineItems(story).length
  const stageText =
    pipelineStage?.message ||
    (pipelineStage?.stage ? STAGE_LABEL[pipelineStage.stage] ?? pipelineStage.stage : '准备中')
  const elapsed = genState.startedAt > 0 ? Date.now() - genState.startedAt : 0
  const eta =
    genState.running && genState.done > 0 && elapsed > 0
      ? (elapsed / genState.done) * (genState.total - genState.done)
      : 0
  const fmtDuration = (ms: number): string => {
    if (!ms || ms < 0) return '—'
    const min = Math.round(ms / 60000)
    if (min < 1) return '不到 1 分钟'
    if (min < 60) return `${min} 分钟`
    return `${Math.floor(min / 60)} 小时 ${min % 60} 分钟`
  }

  if (dismissed) return null

  const resume = async () => {
    if (continuing) return
    setContinuing(true)
    try {
      await generateAll()
    } finally {
      setContinuing(false)
    }
  }

  /** 把自动质检问题打包进改稿计划；执行计划开启时自动批准并改写，留在生成中心看进度 */
  const makeQualityPlan = async () => {
    if (planning) return
    setPlanning(true)
    try {
      const id = await createQualityRevision()
      if (id) {
        dismissAutoQuality()
        if (autoRunPlan) {
          // 自动改写：不跳页，改由下方的改稿进度卡片接管展示
          setAutoRevisionPlanId(id)
          setDismissed(false)
        } else {
          setView('revision')
        }
      }
    } finally {
      setPlanning(false)
    }
  }

  const qualityHasIssues = !!autoQuality && (autoQuality.lintCount > 0 || autoQuality.auditCount > 0)

  /* 收起后的小胶囊：仍在运行或还有未生成章节时保留入口 */
  if (collapsed) {
    return (
      <button
        onClick={() => setCollapsed(false)}
        className="fixed bottom-20 right-3 z-40 flex items-center gap-2 rounded-full border border-[var(--accent)]/40 bg-[var(--panel)] px-4 py-2 text-xs font-semibold text-[var(--accent)] shadow-[var(--shadow)] transition-transform hover:-translate-y-0.5 md:bottom-5 md:right-5"
      >
        <span className={`h-2 w-2 rounded-full ${genState.running ? 'animate-pulse bg-[var(--accent)]' : 'bg-amber-400'}`} />
        {genState.running
          ? `生成中 ${genState.done}/${genState.total}`
          : waiting
            ? `待生成 ${pending} 章`
            : paused
              ? `已暂停 ${genState.done}/${genState.total}`
              : '生成完成'}
      </button>
    )
  }

  return (
    <div className="animate-rise fixed bottom-20 left-3 right-3 z-40 w-auto overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-[var(--shadow)] md:bottom-5 md:left-auto md:right-5 md:w-[360px]">
      <div className="flex items-center justify-between gap-3 border-b border-[var(--border)] px-4 py-3">
        <div className="flex items-center gap-2">
          <span className={`h-2 w-2 rounded-full ${genState.running ? 'animate-pulse bg-[var(--accent)]' : finished ? 'bg-emerald-400' : 'bg-amber-400'}`} />
          <span className="text-sm font-bold">
            {genState.running
              ? '生成中心 · 正在写作'
              : finished
                ? '生成中心 · 全书完成'
                : waiting
                  ? '生成中心 · 待生成'
                  : '生成中心 · 已暂停'}
          </span>
        </div>
        <button
          onClick={() => setCollapsed(true)}
          title="收起"
          className="rounded px-1 text-xs text-[var(--dim)] hover:text-[var(--text)]"
        >
          —
        </button>
      </div>

      <div className="space-y-3 px-4 py-3">
        <div>
          <div className="mb-1 flex items-center justify-between text-[11px]">
            <span className="text-[var(--dim)]">
              已完成 {genState.done} / {genState.total} 章
              {pending > 0 ? ` · 剩余 ${pending} 章` : ''}
            </span>
            <span className="font-semibold tabular-nums text-[var(--accent)]">{percent}%</span>
          </div>
          <div className="h-2 overflow-hidden rounded-full bg-[var(--panel2)]">
            <div
              className="h-full rounded-full bg-[var(--accent)] transition-all duration-500"
              style={{ width: `${Math.max(2, percent)}%` }}
            />
          </div>
          {/* v4.3：一眼看清投入与产出 */}
          {(elapsed > 0 || genState.addedWords > 0) && (
            <div className="mt-1 flex items-center justify-between text-[10px] text-[var(--dim)]">
              <span>{elapsed > 0 ? `已用时 ${fmtDuration(elapsed)}` : '刚刚开始'}</span>
              <span>
                {eta > 0 ? `预计还需约 ${fmtDuration(eta)}` : ''}
                {genState.addedWords > 0 ? ` · 本次新增 ${genState.addedWords.toLocaleString()} 字` : ''}
              </span>
            </div>
          )}
        </div>

        {genState.running ? (
          <div className="rounded-xl bg-[var(--panel2)] px-3 py-2">
            <p className="truncate text-xs font-semibold">{genState.currentTitle || '准备中…'}</p>
            <p className={`mt-0.5 truncate text-[11px] ${genState.retryNote ? 'text-amber-500' : 'text-[var(--dim)]'}`}>
              {genState.retryNote ?? stageText}
            </p>
          </div>
        ) : (
          <div className="rounded-xl bg-[var(--panel2)] px-3 py-2 text-[11px] leading-relaxed text-[var(--dim)]">
            {finished
              ? '全书章节已生成完毕，可以开始通读或局部修改。'
              : genState.lastError
                ? `生成中断：${genState.lastError}。点「继续生成」会自动跳过已完成的章节接着写。`
                : waiting
                  ? `还有 ${pending} 章没有正文。点「开始生成」，AI 会从第一个空章开始逐章写完整本。`
                  : '已停止。继续时会跳过已有正文的章节，从下一章接着写。'}
          </div>
        )}

        {/* v4.3：章节质量兜底——补写后仍偏短的章节在这里集中提示 */}
        {finished && genState.shortChapters.length > 0 && (
          <div className="rounded-xl border border-amber-400/40 bg-amber-400/10 px-3 py-2">
            <p className="text-[11px] font-semibold text-amber-500">
              {genState.shortChapters.length} 章补写后仍偏短
            </p>
            <p className="mt-0.5 text-[11px] leading-relaxed text-[var(--dim)]">
              {genState.shortChapters.slice(0, 3).join('、')}
              {genState.shortChapters.length > 3 ? ' 等章' : ''}
              篇幅不足，建议到大纲页单独重跑，或在写作页手动续写。
            </p>
          </div>
        )}

        {/* v4.3：执行计划——自动改写的进度与结果 */}
        {autoRevisionPlanId && (
          <div className="rounded-xl border border-[var(--accent)]/40 bg-[var(--panel2)] px-3 py-2.5">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-bold">自动改写</span>
              <span className="text-[10px] text-[var(--dim)]">
                {revisionRunning && activeRevisionId === autoRevisionPlanId
                  ? revisionProgress
                    ? `${revisionProgress.phase === 'saving' ? '落盘中' : '改写中'} ${revisionProgress.current}/${revisionProgress.total}`
                    : '准备中…'
                  : revisionError
                    ? '未完成'
                    : '已完成'}
              </span>
            </div>
            {revisionRunning && activeRevisionId === autoRevisionPlanId ? (
              <>
                <div className="mt-1.5 h-2 overflow-hidden rounded-full bg-[var(--panel)]">
                  <div
                    className="h-full rounded-full bg-[var(--accent)] transition-all duration-500"
                    style={{
                      width: `${Math.max(
                        2,
                        revisionProgress && revisionProgress.total > 0
                          ? Math.round((revisionProgress.current / revisionProgress.total) * 100)
                          : 2
                      )}%`
                    }}
                  />
                </div>
                <button
                  onClick={() => abortRevision()}
                  className="mt-2 rounded-lg border border-red-400/40 px-3 py-1 text-[11px] text-red-400 hover:bg-red-400/10"
                >
                  停止改写
                </button>
              </>
            ) : revisionError ? (
              <>
                <p className="mt-1 text-[11px] leading-relaxed text-amber-500">自动改写失败：{revisionError}</p>
                <div className="mt-2 flex items-center gap-2">
                  <button
                    onClick={() => setView('revision')}
                    className="rounded-lg border border-[var(--border)] px-3 py-1 text-[11px] text-[var(--dim)] hover:text-[var(--accent)]"
                  >
                    去改稿页重试
                  </button>
                  <button
                    onClick={() => setAutoRevisionPlanId(null)}
                    className="rounded-lg px-2 py-1 text-[11px] text-[var(--dim)] hover:bg-[var(--panel)]"
                  >
                    关闭
                  </button>
                </div>
              </>
            ) : (
              <>
                <p className="mt-1 text-[11px] leading-relaxed text-[var(--dim)]">质检问题已按计划自动改写完成。</p>
                <div className="mt-2 flex items-center gap-2">
                  <button
                    onClick={() => setView('revision')}
                    className="rounded-lg border border-[var(--border)] px-3 py-1 text-[11px] text-[var(--dim)] hover:text-[var(--accent)]"
                  >
                    查看改动
                  </button>
                  <button
                    onClick={() => setAutoRevisionPlanId(null)}
                    className="rounded-lg px-2 py-1 text-[11px] text-[var(--dim)] hover:bg-[var(--panel)]"
                  >
                    关闭
                  </button>
                </div>
              </>
            )}
          </div>
        )}

        {/* v4.3：生成完成后的自动质检 */}
        {finished && (
          <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2.5">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-bold">自动质检</span>
              {autoQuality?.running && (
                <span className="text-[10px] text-[var(--accent)]">
                  {autoQuality.phase === 'lint' ? '本地扫描' : '一致性检查'}
                </span>
              )}
            </div>

            {!autoQuality && (
              <>
                <p className="mt-1 text-[11px] leading-relaxed text-[var(--dim)]">
                  生成完成。建议立即检查前后设定是否一致。
                </p>
                <button
                  onClick={() => void runAutoQuality()}
                  className="mt-2 rounded-lg border border-[var(--accent)]/50 px-3 py-1 text-[11px] font-semibold text-[var(--accent)] hover:bg-[var(--accent-soft)]"
                >
                  立即质检
                </button>
              </>
            )}

            {autoQuality?.running && (
              <div className="mt-1.5">
                <p className="text-[11px] text-[var(--dim)]">
                  {autoQuality.phase === 'lint'
                    ? '正在扫描全书设定矛盾…'
                    : auditProgress
                      ? `一致性检查 ${auditProgress.batch}/${auditProgress.totalBatches} 批…`
                      : '正在做全书一致性检查…'}
                </p>
                <button
                  onClick={() => abortAudit()}
                  className={`mt-2 rounded-lg border border-red-400/40 px-3 py-1 text-[11px] text-red-400 hover:bg-red-400/10 ${
                    autoQuality.phase === 'audit' ? '' : 'hidden'
                  }`}
                >
                  停止质检
                </button>
              </div>
            )}

            {autoQuality && !autoQuality.running && (
              <>
                {autoQuality.error ? (
                  <p className="mt-1 text-[11px] leading-relaxed text-amber-500">质检未完成：{autoQuality.error}</p>
                ) : (
                  <p className="mt-1 text-[11px] leading-relaxed text-[var(--dim)]">
                    可疑项 {autoQuality.lintCount}（高置信 {autoQuality.highLintCount}） · 一致性问题{' '}
                    {autoQuality.auditCount}
                  </p>
                )}
                {autoQuality.topIssues.length > 0 && (
                  <ul className="mt-1.5 space-y-1">
                    {autoQuality.topIssues.map((t, i) => (
                      <li key={i} className="truncate text-[11px] text-[var(--text)]" title={t}>
                        · {t}
                      </li>
                    ))}
                  </ul>
                )}
                <label className="mt-2 flex cursor-pointer items-center justify-between rounded-lg bg-[var(--panel)] px-2 py-1.5">
                  <span className="text-[11px] text-[var(--dim)]">执行计划（开启后自动改写，需已配置 API Key）</span>
                  <input
                    type="checkbox"
                    checked={autoRunPlan}
                    onChange={(e) => setAutoRunPlan(e.target.checked)}
                    className="h-3.5 w-3.5 accent-[var(--accent)]"
                  />
                </label>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  {autoQuality.error ? (
                    <button
                      onClick={() => void runAutoQuality()}
                      className="rounded-lg border border-[var(--accent)]/50 px-3 py-1 text-[11px] font-semibold text-[var(--accent)] hover:bg-[var(--accent-soft)]"
                    >
                      重试质检
                    </button>
                  ) : (
                    <>
                      <button
                        onClick={() => {
                          dismissAutoQuality()
                          setView('audit')
                        }}
                        className="rounded-lg border border-[var(--border)] px-3 py-1 text-[11px] text-[var(--dim)] hover:text-[var(--accent)]"
                      >
                        查看问题
                      </button>
                      {qualityHasIssues && !autoRevisionPlanId && (
                        <button
                          onClick={() => void makeQualityPlan()}
                          disabled={planning}
                          className="btn-grad rounded-lg px-3 py-1 text-[11px] font-semibold text-white disabled:opacity-40"
                        >
                          {planning ? '正在整理…' : autoRunPlan ? '自动改稿' : '生成改稿计划'}
                        </button>
                      )}
                    </>
                  )}
                </div>
              </>
            )}
          </div>
        )}

        <div className="flex items-center justify-between gap-2 pt-0.5">
          <button
            onClick={() => setView('outline')}
            className="rounded-lg px-2.5 py-1.5 text-[11px] text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--accent)]"
          >
            打开大纲
          </button>
          <div className="flex items-center gap-2">
            {genState.running ? (
              <button
                onClick={() => stopGenerate()}
                disabled={genState.stopRequested}
                className="rounded-lg border border-red-400/50 px-3 py-1.5 text-[11px] font-semibold text-red-400 transition-colors hover:bg-red-400/10 disabled:opacity-40"
              >
                {genState.stopRequested ? '停止中…' : '停止'}
              </button>
            ) : finished ? (
              <>
                <button
                  onClick={() => setDismissed(true)}
                  className="rounded-lg px-3 py-1.5 text-[11px] text-[var(--dim)] hover:bg-[var(--panel2)]"
                >
                  关闭
                </button>
                <button
                  onClick={() => {
                    setDismissed(true)
                    setView('read')
                  }}
                  className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-[11px] text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
                >
                  阅读成品
                </button>
                <button
                  onClick={() => {
                    setDismissed(true)
                    setView('write')
                  }}
                  className="btn-grad rounded-lg px-3 py-1.5 text-[11px] font-semibold text-white"
                >
                  去写作
                </button>
              </>
            ) : (
              <>
                <button
                  onClick={() => setDismissed(true)}
                  className="rounded-lg px-3 py-1.5 text-[11px] text-[var(--dim)] hover:bg-[var(--panel2)]"
                >
                  关闭
                </button>
                <button
                  onClick={() => void resume()}
                  disabled={continuing}
                  className="btn-grad rounded-lg px-3 py-1.5 text-[11px] font-semibold text-white disabled:opacity-40"
                >
                  {continuing ? '正在继续…' : waiting ? '开始生成' : '继续生成'}
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
