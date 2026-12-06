/**
 * v2.4 写作目标热力图（纯函数，无副作用）。
 * 数据来源：writing.json 的 days（日期 → 当日净增字数）。
 * 输出：GitHub 风格 26 周网格（周一 → 周日），周合计与连续天数。
 */

import type { WritingFile } from './types'

/** 热力图强度档位（0-4，对应 CSS class：hm-l0..hm-l4） */
export type HeatLevel = 0 | 1 | 2 | 3 | 4

/** 网格单元：一天 */
export interface HeatCell {
  /** YYYY-MM-DD */
  date: string
  /** 当日净增字数（可负） */
  count: number
  /** 强度档位 0-4 */
  level: HeatLevel
  /** 是否未来日期（网格补齐用，渲染为空槽） */
  future: boolean
}

/** 网格列：一周 */
export interface HeatWeek {
  /** 周起始日 YYYY-MM-DD */
  start: string
  /** 7 格（周一 → 周日；首尾周可能含 null 补位） */
  days: (HeatCell | null)[]
  /** 本周净增合计 */
  total: number
}

/** 本地日期 → YYYY-MM-DD */
export function fmtDate(d: Date): string {
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

/** 解析 YYYY-MM-DD 为本地 Date（当日 0 点） */
export function parseDate(s: string): Date {
  const [y, m, d] = s.split('-').map(Number)
  return new Date(y, (m ?? 1) - 1, d ?? 1)
}

/** 该周周一（本周从周一开始）0 点 */
function mondayOf(d: Date): Date {
  const day = d.getDay() === 0 ? 7 : d.getDay()
  const mon = new Date(d.getFullYear(), d.getMonth(), d.getDate() - (day - 1))
  return mon
}

/**
 * 强度档位：0 = 无写作；1-4 按相对目标比例（goal 为 0 时用绝对档位）。
 * - goal > 0：1 = ≥10% 目标，2 = ≥40%，3 = ≥70%，4 = ≥100%
 * - goal = 0：1 = ≥1 字，2 = ≥500，3 = ≥1500，4 = ≥3000
 */
export function heatLevel(count: number, goal: number): HeatLevel {
  if (count <= 0) return 0
  if (goal > 0) {
    const ratio = count / goal
    if (ratio >= 1) return 4
    if (ratio >= 0.7) return 3
    if (ratio >= 0.4) return 2
    return 1
  }
  if (count >= 3000) return 4
  if (count >= 1500) return 3
  if (count >= 500) return 2
  return 1
}

/**
 * 构建以 today 结尾的 26 周热力图网格（周一 → 周日）。
 * 末周不足 7 天用 null 补位（未来日期槽）；writing.days 缺失的日子 count=0。
 */
export function buildHeatmap(writing: WritingFile, today: Date, goal: number, weeks = 26): HeatWeek[] {
  const days = writing?.days ?? {}
  const today0 = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  // 末周周一
  const lastMonday = mondayOf(today0)
  // 起始 = 末周往前推 (weeks-1) 周
  const firstMonday = new Date(lastMonday)
  firstMonday.setDate(firstMonday.getDate() - 7 * (weeks - 1))

  const grid: HeatWeek[] = []
  for (let w = 0; w < weeks; w++) {
    const start = new Date(firstMonday)
    start.setDate(start.getDate() + 7 * w)
    const cells: (HeatCell | null)[] = []
    let total = 0
    for (let d = 0; d < 7; d++) {
      const cur = new Date(start)
      cur.setDate(cur.getDate() + d)
      if (cur > today0) {
        cells.push(null)
        continue
      }
      const key = fmtDate(cur)
      const count = days[key] ?? 0
      total += count
      cells.push({ date: key, count, level: heatLevel(count, goal), future: false })
    }
    grid.push({ start: fmtDate(start), days: cells, total })
  }
  return grid
}

/** 网格总字数（全部有效格合计） */
export function heatmapTotal(grid: HeatWeek[]): number {
  return grid.reduce((sum, w) => sum + w.total, 0)
}

/** 达标天数（count ≥ goal；goal=0 时按有写作即达标） */
export function goalDays(grid: HeatWeek[], goal: number): number {
  let n = 0
  for (const w of grid) {
    for (const c of w.days) {
      if (!c) continue
      if (goal > 0 ? c.count >= goal : c.count > 0) n++
    }
  }
  return n
}

/**
 * 连续写作天数（截至 today 的连续 count > 0 天数；今天没写不打断——
 * 从 yesterday 开始往回数，允许今天还在路上）。
 */
export function streakDays(writing: WritingFile, today: Date): number {
  const days = writing?.days ?? {}
  let streak = 0
  const cur = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  // 今天写了则计入，否则从昨天起算（不打断今天进行中的写作）
  const todayKey = fmtDate(cur)
  if (!((days[todayKey] ?? 0) > 0)) cur.setDate(cur.getDate() - 1)
  for (;;) {
    const v = days[fmtDate(cur)] ?? 0
    if (v > 0) {
      streak++
      cur.setDate(cur.getDate() - 1)
    } else {
      break
    }
  }
  return streak
}

/** 最长连续写作天数（在网格时间窗内回溯全部 days） */
export function bestStreakDays(writing: WritingFile, today: Date, weeks = 26): number {
  const days = writing?.days ?? {}
  const start = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  start.setDate(start.getDate() - 7 * weeks)
  let best = 0
  let cur = 0
  const it = new Date(start)
  while (it <= today) {
    if ((days[fmtDate(it)] ?? 0) > 0) {
      cur++
      best = Math.max(best, cur)
    } else {
      cur = 0
    }
    it.setDate(it.getDate() + 1)
  }
  return best
}
