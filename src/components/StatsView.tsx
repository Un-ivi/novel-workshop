import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import { ViewHeader, Icon } from './Common'
import { detectRepeats, tensionCurve, type RepeatReport } from '../shared/algorithms'
import {
  bestStreakDays,
  buildHeatmap,
  goalDays,
  heatmapTotal,
  streakDays,
  type HeatLevel
} from '../shared/heatmap'
import type { UsageSummary, WritingFile } from '../shared/types'

const fmtDate = (iso: string): string => {
  const d = new Date(iso)
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

const fmtWords = (n: number): string =>
  n >= 10000 ? `${(n / 10000).toFixed(1)} 万` : String(n)

/* ---------- 重复词检测（n-gram 本地算法，零 token） ---------- */
function RepeatSection() {
  const story = useStore((s) => s.story)
  const chapterId = useStore((s) => s.chapterId)
  const content = useStore((s) => s.content)
  const [scope, setScope] = useState<'chapter' | 'book'>('chapter')
  const [report, setReport] = useState<RepeatReport | null>(null)
  const [scanning, setScanning] = useState(false)

  const scan = async () => {
    if (!story) return
    setScanning(true)
    try {
      let text = ''
      if (scope === 'chapter') {
        text = content
      } else {
        // v2.9.6：分批加载（并发 6）并让出事件循环——此前 300 章 Promise.all + 百万字双滑窗
        // 同步跑会冻住界面几秒；现在每批之间 UI 可响应
        const ids = story.volumes.flatMap((v) => v.chapters.map((c) => c.id))
        const parts: string[] = []
        const CONCURRENCY = 6
        for (let i = 0; i < ids.length; i += CONCURRENCY) {
          const batch = ids.slice(i, i + CONCURRENCY)
          const res = await Promise.all(batch.map((id) => window.api.loadChapter(story.id, id)))
          parts.push(...res)
          await new Promise((r) => setTimeout(r, 0))
        }
        text = parts.join('\n')
      }
      // 重计算分片：让出主线程后再跑，避免长书一次卡死
      await new Promise((r) => setTimeout(r, 0))
      setReport(detectRepeats(text, 3))
    } finally {
      setScanning(false)
    }
  }

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-bold">🔍 重复词检测</h2>
        <div className="flex items-center gap-2">
          <select
            value={scope}
            onChange={(e) => setScope(e.target.value as 'chapter' | 'book')}
            className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-1.5 text-sm outline-none"
          >
            <option value="chapter">当前章节</option>
            <option value="book">全书</option>
          </select>
          <button
            onClick={() => void scan()}
            disabled={scanning || !story || (scope === 'chapter' && !content.trim())}
            className="btn-grad rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            {scanning ? '扫描中…' : '本地扫描（不耗额度）'}
          </button>
        </div>
      </div>

      {report && (
        <>
          <p className="mb-3 text-xs text-[var(--dim)]">
            {report.items.length
              ? `发现 ${report.items.length} 处高重复片段（n=4/6 滑窗，出现≥3 次）—— AI 口头禅与注水用词会在这里现形`
              : '✅ 未发现明显重复片段，干得很干净'}
          </p>
          <div className="grid gap-2 md:grid-cols-2">
            {report.items.slice(0, 24).map((it, i) => (
              <div
                key={`${it.text}-${i}`}
                className="flex items-center justify-between gap-2 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2"
              >
                <code className="truncate text-xs text-[var(--text)]">「{it.text}」</code>
                <span
                  className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                    it.count >= 5 ? 'bg-red-400/10 text-red-500' : 'bg-amber-400/10 text-amber-500'
                  }`}
                >
                  ×{it.count}
                </span>
              </div>
            ))}
          </div>
        </>
      )}
      {!report && (
        <p className="text-xs text-[var(--dim)]">
          n-gram 滑窗统计重复用词与 AI 口头禅，纯本地计算不耗额度，结果可用于修订指令。
        </p>
      )}
    </div>
  )
}

/* ---------- 张力曲线 / 节拍器 ---------- */
function TensionSection() {
  const story = useStore((s) => s.story)
  const curve = useMemo(() => {
    if (!story) return []
    return tensionCurve(story.outline.map((o) => o.tensionTarget), story.tension.beatProfile)
  }, [story])

  if (!story || curve.length === 0) return null
  const w = 720
  const h = 140
  const pad = 28
  const step = curve.length > 1 ? (w - pad * 2) / (curve.length - 1) : 0
  const y = (v: number) => h - pad - (v / 10) * (h - pad * 2)
  const points = curve.map((c, i) => `${pad + i * step},${y(c.expected)}`).join(' ')

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
      <h2 className="mb-1 flex items-center gap-2 text-lg font-bold">⚡ 张力曲线 / 节拍器</h2>
      <p className="mb-4 text-xs text-[var(--dim)]">
        按全书起承转合确定性计算每章期望强度（0-10），流水线章纲规划会以此为目标强度写入写作上下文。
      </p>
      <svg viewBox={`0 0 ${w} ${h}`} className="w-full">
        <defs>
          <linearGradient id="tension-grad" x1="0" x2="1">
            <stop offset="0" stopColor="var(--accent)" />
            <stop offset="1" stopColor="var(--accent-3)" />
          </linearGradient>
        </defs>
        {[0, 2.5, 5, 7.5, 10].map((v) => (
          <g key={v}>
            <line x1={pad} x2={w - pad} y1={y(v)} y2={y(v)} stroke="var(--border)" strokeWidth="1" />
            <text x={pad - 6} y={y(v) + 3} textAnchor="end" fontSize="9" fill="var(--dim)">
              {v}
            </text>
          </g>
        ))}
        <polyline points={points} fill="none" stroke="url(#tension-grad)" strokeWidth="2.5" strokeLinejoin="round" />
        {curve.map((c, i) => (
          <g key={i}>
            <circle cx={pad + i * step} cy={y(c.expected)} r="3.5" fill="var(--accent)" />
            {i % 3 === 0 && (
              <text x={pad + i * step} y={h - 8} textAnchor="middle" fontSize="9" fill="var(--dim)">
                {i + 1}章·{c.role}
              </text>
            )}
          </g>
        ))}
      </svg>
    </div>
  )
}

/* ---------- 写作目标（v2.3 N1：Rust 侧 writing.json 每日增量 + 7 日迷你柱状图） ---------- */
function GoalSection() {
  const story = useStore((s) => s.story)
  const savedContentVersion = useStore((s) => s.lastSavedAt)
  // v2.4：日目标迁移到 config.json dailyGoal（全局生效，多书共享）
  const goal = useStore((s) => s.dailyGoal)
  const saveDailyGoal = useStore((s) => s.saveDailyGoal)
  const [goalDraft, setGoalDraft] = useState<number | null>(null)
  const [stats, setStats] = useState<WritingFile>({ days: {}, total: 0 })

  // 读写入统计：书变化或每次保存后刷新
  useEffect(() => {
    if (!story) return
    let cancelled = false
    window.api
      .getWritingStats(story.id)
      .then((s) => !cancelled && setStats(s))
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [story?.id, savedContentVersion])

  const shownGoal = goalDraft ?? Math.max(1, goal || 2000)

  // 今日键用本地时区（与 Rust 侧 chrono::Local 的 YYYY-MM-DD 一致，避免跨午夜 UTC 偏差）
  const now = new Date()
  const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`
  const todayWords = Math.max(0, stats.days[today] ?? 0)
  const pct = Math.min(100, Math.round((todayWords / Math.max(1, shownGoal)) * 100))
  // 最近 7 天（含今天）每日净增
  const last7: { day: string; words: number }[] = []
  for (let i = 6; i >= 0; i--) {
    const d = new Date()
    d.setDate(d.getDate() - i)
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
    last7.push({ day: key, words: Math.max(0, stats.days[key] ?? 0) })
  }
  const weekWords = last7.reduce((n, d) => n + d.words, 0)
  const maxDay = Math.max(1, ...last7.map((d) => d.words))
  const dayLabel = (key: string) => `${Number(key.slice(5, 7))}/${Number(key.slice(8, 10))}`

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-bold">🎯 写作目标</h2>
        <label className="flex items-center gap-2 text-xs text-[var(--dim)]">
          日目标（字）
          <input
            type="number"
            value={shownGoal}
            onChange={(e) => setGoalDraft(Math.max(100, Number(e.target.value) || 100))}
            onBlur={() => {
              if (goalDraft !== null) void saveDailyGoal(goalDraft)
              setGoalDraft(null)
            }}
            onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
            title="全局日目标（保存到 config.json，多书共享）"
            className="w-24 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 py-1 text-xs outline-none"
          />
        </label>
      </div>

      {/* 今日进度条 */}
      <div className="h-3 overflow-hidden rounded-full bg-[var(--panel2)]">
        <div
          className="btn-grad h-full transition-all duration-700"
          style={{ width: `${Math.max(2, pct)}%` }}
        />
      </div>
      <div className="mt-2 flex flex-wrap justify-between gap-2 text-[11px] text-[var(--dim)]">
        <span>今日已写 {todayWords.toLocaleString()} 字</span>
        <span>
          {pct}% {todayWords >= shownGoal ? '🎉 已达成' : ''}
        </span>
        <span>本周净增 {weekWords.toLocaleString()} 字 · 累计净增 {Math.max(0, stats.total).toLocaleString()} 字</span>
      </div>

      {/* 最近 7 天迷你柱状图 */}
      <div className="mt-5 flex h-28 items-end justify-between gap-2">
        {last7.map((d, i) => {
          const h = Math.round((d.words / maxDay) * 88)
          const isToday = i === last7.length - 1
          return (
            <div key={d.day} className="flex min-w-0 flex-1 flex-col items-center gap-1.5">
              <span className={`text-[10px] tabular-nums ${isToday ? 'font-bold text-[var(--accent)]' : 'text-[var(--dim)]'}`}>
                {d.words > 0 ? d.words.toLocaleString() : ''}
              </span>
              <div
                title={`${d.day}：${d.words} 字`}
                className={`w-full max-w-[36px] rounded-t-md transition-all duration-700 ${
                  isToday ? 'btn-grad' : 'bg-[var(--accent-2)] opacity-45'
                }`}
                style={{ height: `${Math.max(3, h)}px` }}
              />
              <span className={`text-[10px] tabular-nums ${isToday ? 'font-semibold text-[var(--text)]' : 'text-[var(--dim)]'}`}>
                {dayLabel(d.day)}
              </span>
            </div>
          )
        })}
      </div>
      <p className="mt-2 text-[11px] text-[var(--dim)] opacity-70">
        数据来自 Rust 侧 novels/{story?.id ?? ''}/writing.json（保存章节时按字数增量记录，删字记负值）
      </p>
    </div>
  )
}

/* ---------- 写作目标热力图（v2.4：26 周网格 + 连续天数，纯本地计算） ---------- */

/** 热力图色阶（GitHub 风格，跟随主题 accent） */
const HEAT_LEVELS: HeatLevel[] = [0, 1, 2, 3, 4]
const HEAT_CLASSES: Record<HeatLevel, string> = {
  0: 'bg-[var(--panel2)]',
  1: 'bg-[var(--accent)] opacity-25',
  2: 'bg-[var(--accent)] opacity-45',
  3: 'bg-[var(--accent)] opacity-70',
  4: 'bg-[var(--accent)]'
}

function HeatmapSection() {
  const story = useStore((s) => s.story)
  const savedContentVersion = useStore((s) => s.lastSavedAt)
  const goal = useStore((s) => s.dailyGoal)
  const [stats, setStats] = useState<WritingFile>({ days: {}, total: 0 })

  useEffect(() => {
    if (!story) return
    let cancelled = false
    window.api
      .getWritingStats(story.id)
      .then((s) => !cancelled && setStats(s))
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [story?.id, savedContentVersion])

  const today = useMemo(() => new Date(), [])
  const grid = useMemo(() => buildHeatmap(stats, today, goal), [stats, today, goal])
  const total = useMemo(() => heatmapTotal(grid), [grid])
  const reached = useMemo(() => goalDays(grid, goal), [grid, goal])
  const streak = useMemo(() => streakDays(stats, today), [stats, today])
  const best = useMemo(() => bestStreakDays(stats, today), [stats, today])

  if (!story) return null

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
      <div className="mb-1 flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-bold">🗓️ 写作热力图</h2>
        <span className="text-[11px] text-[var(--dim)]">
          最近 26 周（{today.getFullYear()} 年）· 日目标 {goal > 0 ? `${goal.toLocaleString()} 字` : '未设置'}
        </span>
      </div>
      <p className="mb-4 text-xs text-[var(--dim)]">
        绿色越深 = 当日产出越接近/超过目标（纯本地计算，不耗额度）。
      </p>

      {/* 统计行 */}
      <div className="mb-5 grid grid-cols-2 gap-3 text-center sm:grid-cols-4">
        {[
          { label: '26 周净增', value: `${total.toLocaleString()} 字` },
          { label: '写作天数', value: `${grid.flatMap((w) => w.days).filter((c) => c && c.count > 0).length} 天` },
          { label: '连续写作', value: `${streak} 天` },
          { label: '最长连续', value: `${best} 天` }
        ].map((s) => (
          <div key={s.label} className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-2 py-2.5">
            <div className="text-sm font-bold tabular-nums text-[var(--accent)]">{s.value}</div>
            <div className="mt-0.5 text-[10px] text-[var(--dim)]">{s.label}</div>
          </div>
        ))}
      </div>

      {/* 26 周网格（周一 → 周日；列 = 周） */}
      <div className="overflow-x-auto pb-1">
        <div className="flex gap-[3px]">
          {grid.map((week) => (
            <div key={week.start} className="flex flex-col gap-[3px]">
              {week.days.map((cell) =>
                cell ? (
                  <div
                    key={cell.date}
                    title={`${cell.date}：${cell.count} 字${goal > 0 ? `（目标 ${goal}）` : ''}`}
                    className={`h-[13px] w-[13px] rounded-[3px] ${HEAT_CLASSES[cell.level]}`}
                  />
                ) : (
                  <div key={`f-${week.start}`} className="h-[13px] w-[13px] rounded-[3px] opacity-0" />
                )
              )}
            </div>
          ))}
        </div>
      </div>

      {/* 图例 */}
      <div className="mt-3 flex items-center justify-between text-[10px] text-[var(--dim)]">
        <span>少</span>
        <div className="flex items-center gap-1">
          {HEAT_LEVELS.map((lv) => (
            <span key={lv} className={`h-[11px] w-[11px] rounded-[3px] ${HEAT_CLASSES[lv]}`} />
          ))}
        </div>
        <span>多</span>
      </div>
      {goal > 0 && (
        <p className="mt-2 text-[11px] text-[var(--dim)] opacity-80">26 周内达标 {reached} 天（当日 ≥ {goal.toLocaleString()} 字）。</p>
      )}
      <p className="mt-1 text-[11px] text-[var(--dim)] opacity-70">
        数据来自 novels/{story.id}/writing.json（保存章节时按字数增量记录）。
      </p>
    </div>
  )
}

/* ---------- 用量看板（v2.2）：token 统计（不做价格换算） ---------- */

/** 阶段名中英对照 */
const STAGE_NAMES: Record<string, string> = {
  plan: '章纲规划',
  draft: '初稿',
  critique: '毒舌编辑',
  revise: '修订',
  finalize: '章末钩子',
  hook: '章末钩子',
  summarize: '摘要入链',
  foreshadow: '伏笔识别',
  extract_characters: '人物状态',
  write: '续写',
  polish: '润色',
  expand: '扩写',
  audit: '一致性审计'
}

const stageLabel = (stage: string): string => STAGE_NAMES[stage] ?? stage

const fmtTokens = (n: number): string => (n >= 10000 ? `${(n / 10000).toFixed(1)} 万` : n.toLocaleString())

const fmtTs = (ts: string): string => ts.replace('T', ' ').slice(0, 19)

function UsageSection() {
  const story = useStore((s) => s.story)
  const [summary, setSummary] = useState<UsageSummary | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!story) return
    setLoading(true)
    setError(null)
    window.api
      .getUsage(story.id)
      .then(setSummary)
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false))
  }, [story?.id])

  const totalTokens = summary ? summary.totalPromptTokens + summary.totalCompletionTokens : 0
  const maxStageTokens = useMemo(
    () => Math.max(1, ...(summary?.stages ?? []).map((s) => s.promptTokens + s.completionTokens)),
    [summary]
  )

  if (!story) return null
  if (loading) return <p className="text-sm text-[var(--dim)]">读取用量记录…</p>
  if (error) return <p className="text-sm text-red-500">用量读取失败：{error}</p>

  return (
    <>
      {/* v2.10：本月预算进度条（跨书汇总；单价未知时按"万 token"计） */}
      <BudgetBar />
      {/* 总消耗卡片 */}
      <div className="animate-rise mb-8 grid grid-cols-2 gap-3 sm:grid-cols-4 sm:gap-4">
        {[
          { label: '总消耗', value: fmtTokens(totalTokens), sub: '输入 + 输出' },
          { label: '输入消耗', value: fmtTokens(summary!.totalPromptTokens), sub: '送入模型' },
          { label: '输出消耗', value: fmtTokens(summary!.totalCompletionTokens), sub: '模型产出' },
          { label: '调用次数', value: summary!.totalCalls.toLocaleString(), sub: '次' }
        ].map((s) => (
          <div
            key={s.label}
            className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6 text-center transition-all duration-300 hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
          >
            <div className="text-gradient text-3xl font-bold tabular-nums">{s.value}</div>
            <div className="mt-1.5 text-xs text-[var(--dim)]">
              {s.label}（{s.sub}）
            </div>
          </div>
        ))}
      </div>

      {/* 按 stage 分布（纯 CSS 条形） */}
      <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <h2 className="mb-1 text-lg font-bold">📊 按阶段分布</h2>
        <p className="mb-4 text-xs text-[var(--dim)]">
          流水线各阶段（章纲/初稿/毒舌/修订/钩子/摘要/伏笔/人物状态）、编辑器续写润色扩写与审计的消耗占比
        </p>
        {(summary?.stages.length ?? 0) === 0 ? (
          <p className="py-4 text-center text-xs text-[var(--dim)] opacity-70">
            暂无用量记录——写作、生成或审计之后这里会出现统计。
          </p>
        ) : (
          <div className="space-y-3">
            {summary!.stages.map((s) => {
              const tokens = s.promptTokens + s.completionTokens
              return (
                <div key={s.stage}>
                  <div className="mb-1 flex items-center justify-between text-xs">
                    <span className="font-medium">
                      {stageLabel(s.stage)}
                      <span className="ml-1.5 text-[10px] text-[var(--dim)]">×{s.calls}</span>
                    </span>
                    <span className="tabular-nums text-[var(--dim)]">{fmtTokens(tokens)} 消耗</span>
                  </div>
                  <div className="h-2.5 overflow-hidden rounded-full bg-[var(--panel2)]">
                    <div
                      className="h-full rounded-full"
                      style={{
                        width: `${Math.max(2, Math.round((tokens / maxStageTokens) * 100))}%`,
                        background: 'linear-gradient(90deg, var(--accent), var(--accent-2))',
                        transition: 'width .6s cubic-bezier(.16,1,.3,1)'
                      }}
                    />
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </div>

      {/* 最近 20 条明细 */}
      <div className="animate-rise rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <h2 className="mb-4 text-lg font-bold">🧾 最近 20 条明细</h2>
        {(summary?.recent.length ?? 0) === 0 ? (
          <p className="py-4 text-center text-xs text-[var(--dim)] opacity-70">暂无明细记录。</p>
        ) : (
          <table className="w-full text-left text-xs">
            <thead>
              <tr className="border-b border-[var(--border)] text-[var(--dim)]">
                <th className="py-2 pr-3 font-medium">时间</th>
                <th className="py-2 pr-3 font-medium">阶段</th>
                <th className="py-2 pr-3 font-medium">章</th>
                <th className="py-2 pr-3 font-medium">模型</th>
                <th className="py-2 pr-3 text-right font-medium">输入</th>
                <th className="py-2 pr-3 text-right font-medium">输出</th>
                <th className="py-2 font-medium">备注</th>
              </tr>
            </thead>
            <tbody>
              {summary!.recent.map((e, i) => (
                <tr key={i} className="border-b border-[var(--border)] last:border-0">
                  <td className="py-2 pr-3 tabular-nums text-[var(--dim)]">{fmtTs(e.ts)}</td>
                  <td className="py-2 pr-3">{stageLabel(e.stage)}</td>
                  <td className="py-2 pr-3 tabular-nums">{e.chapterIdx ? `第${e.chapterIdx}章` : '—'}</td>
                  <td className="py-2 pr-3 max-w-[160px] truncate text-[var(--dim)]">{e.model}</td>
                  <td className="py-2 pr-3 text-right tabular-nums">{e.promptTokens.toLocaleString()}</td>
                  <td className="py-2 pr-3 text-right tabular-nums">{e.completionTokens.toLocaleString()}</td>
                  <td className="py-2 text-[10px] text-[var(--dim)]">{e.estimated ? '~ 估算' : ''}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </>
  )
}

/** 统计视图：全书进度（对标 50 万字长篇目标）+ 用量看板 */
export default function StatsView() {
  const books = useStore((s) => s.books)
  const story = useStore((s) => s.story)
  const [tab, setTab] = useState<'overview' | 'heatmap' | 'usage'>('overview')

  const totalWords = books.reduce((n, b) => n + b.totalWords, 0)
  const totalChapters = books.reduce((n, b) => n + b.totalChapters, 0)

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="写作统计" desc="目标：把每一个想法都写完整">
        <div className="flex rounded-full border border-[var(--border)] bg-[var(--panel2)] p-1 text-xs">
          {(
            [
              ['overview', '总览'],
              ['heatmap', '热力图'],
              ['usage', '用量']
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              onClick={() => setTab(key)}
              className={`rounded-full px-4 py-1.5 font-medium transition-all ${
                tab === key ? 'bg-[var(--panel)] text-[var(--accent)] shadow-sm' : 'text-[var(--dim)] hover:text-[var(--text)]'
              }`}
            >
              {label}
            </button>
          ))}
        </div>
      </ViewHeader>

      {tab === 'overview' && (
        <>
          {/* 总览 */}
          <div className="animate-rise mb-8 grid grid-cols-1 gap-3 sm:grid-cols-3 sm:gap-4">
        {[
          { label: '累计字数', value: fmtWords(totalWords), sub: '字' },
          { label: '章节总数', value: String(totalChapters), sub: '章' },
          { label: '作品数量', value: String(books.length), sub: '本' }
        ].map((s) => (
          <div
            key={s.label}
            className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6 text-center transition-all duration-300 hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
          >
            <div className="text-gradient text-4xl font-bold tabular-nums">{s.value}</div>
            <div className="mt-1.5 text-xs text-[var(--dim)]">
              {s.label}（{s.sub}）
            </div>
          </div>
        ))}
      </div>

      {/* 每本书进度 */}
      <div className="animate-rise mb-8 space-y-4" style={{ animationDelay: '0.1s' }}>
        <h2 className="flex items-center gap-2 text-sm font-semibold text-[var(--dim)]">
          <Icon name="stats" size={15} /> 长篇进度（对标 50 万字）
        </h2>
        {books.map((b, i) => (
          <div
            key={b.id}
            className="animate-rise rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5"
            style={{ animationDelay: `${0.15 + i * 0.08}s` }}
          >
            <div className="mb-3 flex items-center justify-between">
              <span className="font-semibold">{b.title}</span>
              <span className="text-xs tabular-nums text-[var(--dim)]">
                {fmtWords(b.totalWords)} 字 · {b.totalChapters} 章 · 更新 {fmtDate(b.updatedAt)}
              </span>
            </div>
            <div className="h-2.5 overflow-hidden rounded-full bg-[var(--panel2)]">
              <div
                className="h-full rounded-full"
                style={{
                  width: `${Math.max(2, Math.min(100, (b.totalWords / 500000) * 100))}%`,
                  background: 'linear-gradient(90deg, var(--accent), var(--accent-2))',
                  transition: 'width .8s cubic-bezier(.16,1,.3,1)'
                }}
              />
            </div>
            <div className="mt-2 flex justify-between text-[10px] text-[var(--dim)]">
              <span>{((b.totalWords / 500000) * 100).toFixed(1)}%</span>
              <span>剩余 {fmtWords(Math.max(0, 500000 - b.totalWords))} 字</span>
            </div>
          </div>
        ))}
        {books.length === 0 && <p className="text-sm text-[var(--dim)]">还没有作品，先去书架创建第一本吧。</p>}
      </div>
        </>
      )}

      {story && tab === 'overview' && (
        <>
          <GoalSection />
          <TensionSection />
          <RepeatSection />
        </>
      )}

      {story && tab === 'heatmap' && <HeatmapSection />}
      {tab === 'heatmap' && !story && (
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
          还没有打开的作品，先去书架挑一本吧（热力图按书记录）
        </div>
      )}

      {tab === 'usage' && story && <UsageSection />}
      {tab === 'usage' && !story && (
        <div className="rounded-2xl border border-dashed border-[var(--border)] p-12 text-center text-sm text-[var(--dim)]">
          还没有打开的作品，先去书架挑一本吧（用量按书记录）
        </div>
      )}
    </div>
  )
}
/**
 * v2.10：本月预算进度条（跨书汇总）。
 * 预算为 0 显示"未设置预算"引导；≥80% 黄、≥100% 红；单价未知时单位自动为"万 token"。
 * 同时显示撞顶（输出被截断）次数——这是"钱花了但没写完"的直接指标。
 */
function BudgetBar() {
  const budget = useStore((s) => s.budget)
  const loadBudget = useStore((s) => s.loadBudget)
  useEffect(() => {
    void loadBudget()
  }, [loadBudget])
  if (!budget) return null
  if (budget.budget <= 0) {
    return (
      <div className="mb-6 rounded-xl border border-dashed border-[var(--border)] px-4 py-3 text-xs text-[var(--dim)]">
        本月已用 {budget.usedTokens.toLocaleString()} 消耗 · {budget.calls} 次调用 · {budget.truncated} 次撞顶。
        可在「设置 → 预算与用量」设置月预算，达 80% 预警、100% 可选拦截。
      </div>
    )
  }
  const pct = Math.min(100, Math.round(budget.ratio * 100))
  const color = budget.ratio >= 1.0 ? 'bg-red-500' : budget.ratio >= 0.8 ? 'bg-amber-400' : 'bg-[var(--accent)]'
  const usedLabel = budget.unit === 'cny' ? `¥${budget.usedCny.toFixed(2)}` : `${(budget.usedTokens / 10000).toFixed(1)} 万 token`
  const budgetLabel = budget.unit === 'cny' ? `¥${budget.budget.toFixed(0)}` : `${budget.budget.toFixed(0)} 万 token`
  return (
    <div className="mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] px-5 py-4">
      <div className="flex items-center justify-between text-xs">
        <span className="font-semibold">本月用量（{budget.monthLabel}）</span>
        <span className={budget.ratio >= 1.0 ? 'text-red-500' : budget.ratio >= 0.8 ? 'text-amber-500' : 'text-[var(--dim)]'}>
          {usedLabel} / {budgetLabel} · {pct}%
          {budget.blockEnabled && budget.blocked && <span className="ml-2 rounded bg-red-500/15 px-1.5 py-0.5 text-red-500">已拦截</span>}
        </span>
      </div>
      <div className="mt-2.5 h-2 overflow-hidden rounded-full bg-[var(--panel2)]">
        <div className={`h-full rounded-full transition-all duration-700 ${color}`} style={{ width: `${pct}%` }} />
      </div>
      <div className="mt-2 flex gap-4 text-[11px] text-[var(--dim)]">
        <span>{budget.calls} 次调用</span>
        <span className={budget.truncated > 0 ? 'text-amber-500' : ''}>{budget.truncated} 次撞顶（输出被截断）</span>
        {budget.unit === 'token' && <span>未配置单价，按 token 计</span>}
      </div>
    </div>
  )
}