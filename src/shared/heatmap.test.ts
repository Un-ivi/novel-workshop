/**
 * v2.4 heatmap.ts 单元测试：26 周网格 / 强度档位 / 连续天数。
 */
import { describe, expect, it } from 'vitest'

import {
  bestStreakDays,
  buildHeatmap,
  fmtDate,
  goalDays,
  heatmapTotal,
  heatLevel,
  parseDate,
  streakDays,
} from './heatmap'
import type { HeatLevel, HeatWeek } from './heatmap'
import type { WritingFile } from './types'

describe('heatmap（写作目标热力图）', () => {
  it('heatLevel 按目标比例分档', () => {
    expect(heatLevel(0, 2000)).toBe(0)
    expect(heatLevel(-100, 2000)).toBe(0)
    expect(heatLevel(200, 2000)).toBe(1) // 10%
    expect(heatLevel(800, 2000)).toBe(2) // 40%
    expect(heatLevel(1400, 2000)).toBe(3) // 70%
    expect(heatLevel(2000, 2000)).toBe(4) // 100%
    expect(heatLevel(3500, 2000)).toBe(4)
    // 无目标时用绝对档位
    expect(heatLevel(1, 0)).toBe(1)
    expect(heatLevel(500, 0)).toBe(2)
    expect(heatLevel(1500, 0)).toBe(3)
    expect(heatLevel(3000, 0)).toBe(4)
  })

  it('fmtDate / parseDate 往返一致（本地时区）', () => {
    const d = parseDate('2026-01-05')
    expect(fmtDate(d)).toBe('2026-01-05')
    expect(fmtDate(new Date(2026, 0, 1))).toBe('2026-01-01')
  })

  it('buildHeatmap 输出 26 周 × 7 格，末周未来补 null', () => {
    const today = parseDate('2026-01-10') // 周六
    const writing: WritingFile = { days: { '2026-01-10': 1200 }, total: 1200 }
    const grid = buildHeatmap(writing, today, 2000)
    expect(grid).toHaveLength(26)
    for (const w of grid) expect(w.days).toHaveLength(7)
    // 末周：周六有格子，周日为 null
    const last = grid[grid.length - 1]
    expect(last.days[5]).not.toBeNull()
    expect(last.days[6]).toBeNull()
    // 首格 = today 往前 25 周的周一
    expect(grid[0].days[0]?.date).toBe('2025-07-14')
    // 只有 2026-01-10 有数据
    const withData = grid.flatMap((w) => w.days).filter((c) => c && c.count > 0)
    expect(withData).toHaveLength(1)
    expect(withData[0]?.date).toBe('2026-01-10')
    expect(withData[0]?.level).toBe(2) // 1200/2000 = 60%，≥40% 且 <70% → 档 2
  })

  it('buildHeatmap 缺失日期按 0 处理，周合计正确（负数也计入）', () => {
    const today = parseDate('2026-01-05') // 周一
    const writing: WritingFile = {
      days: { '2025-12-29': 500, '2025-12-30': 700, '2026-01-01': -100 },
      total: 1100,
    }
    const grid = buildHeatmap(writing, today, 2000, 2)
    expect(grid).toHaveLength(2)
    // 网格按时间升序：grid[0] = 上周（含数据的 12-29 周），grid[1] = 本周
    expect(grid[0].start).toBe('2025-12-29')
    expect(grid[0].total).toBe(1100)
    expect(grid[1].total).toBe(0)
  })

  it('goalDays：达标天数（负数不计；goal=0 有写作即达标）', () => {
    const days = [3000, 2000, 1000, 0, 0, 0, -50].map((count, i) => ({
      date: `2025-12-${29 + i}`,
      count,
      level: 0 as HeatLevel,
      future: false,
    }))
    const grid: HeatWeek[] = [{ start: '2025-12-29', total: 0, days }]
    expect(goalDays(grid, 2000)).toBe(2)
    expect(goalDays(grid, 1000)).toBe(3)
    expect(goalDays(grid, 0)).toBe(3)
  })

  it('streakDays：截至今天的连续写作天数（今天没写不打断）', () => {
    const today = parseDate('2026-01-10')
    const w1: WritingFile = { days: { '2026-01-07': 100, '2026-01-08': 200, '2026-01-09': 300 }, total: 600 }
    expect(streakDays(w1, today)).toBe(3)
    const w2: WritingFile = { ...w1, days: { ...w1.days, '2026-01-10': 400 } }
    expect(streakDays(w2, today)).toBe(4)
    const w3: WritingFile = { days: { '2026-01-07': 100, '2026-01-08': 200 }, total: 300 }
    expect(streakDays(w3, today)).toBe(0)
  })

  it('bestStreakDays：窗口内最长连续天数', () => {
    const today = parseDate('2026-01-10')
    const days: Record<string, number> = {}
    for (let i = 20; i <= 24; i++) days[`2025-12-${i}`] = 100 // 连续 5 天
    days['2026-01-09'] = 100
    expect(bestStreakDays({ days, total: 600 }, today)).toBe(5)
  })

  it('heatmapTotal 合计全部周', () => {
    const grid: HeatWeek[] = [
      { start: '2025-12-29', total: 500, days: [] },
      { start: '2026-01-05', total: 700, days: [] },
    ]
    expect(heatmapTotal(grid)).toBe(1200)
  })
})
