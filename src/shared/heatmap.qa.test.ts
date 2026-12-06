/**
 * QA 独立验收测试（v2.4 heatmap.ts）：
 * 跨年、闰年 2-29、时区/本地日界、连续天数断裂、goal=0、末周补位。
 */
import { describe, expect, it } from 'vitest'
import {
  bestStreakDays,
  buildHeatmap,
  fmtDate,
  goalDays,
  heatLevel,
  heatmapTotal,
  parseDate,
  streakDays,
} from './heatmap'
import type { WritingFile } from './types'

function wf(days: Record<string, number>): WritingFile {
  // WritingFile 其余字段按宽松构造（heatmap 只读 days）
  return { days } as unknown as WritingFile
}

describe('heatmap QA：日期工具', () => {
  it('fmtDate/parseDate 往返一致（含跨年 12-31 → 01-01）', () => {
    const d = parseDate('2024-12-31')
    expect(fmtDate(d)).toBe('2024-12-31')
    const next = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)
    expect(fmtDate(next)).toBe('2025-01-01')
  })

  it('闰年 2024-02-29 存在且 02-29 → 03-01 顺延正确', () => {
    const d = parseDate('2024-02-28')
    expect(fmtDate(new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1))).toBe('2024-02-29')
    expect(fmtDate(new Date(2024, 1, 30))).toBe('2024-03-01')
  })

  it('平年 2023-02-29 归一化为 03-01（Date 溢出行为）', () => {
    expect(fmtDate(new Date(2023, 1, 29))).toBe('2023-03-01')
  })
})

describe('heatmap QA：buildHeatmap 网格', () => {
  it('26 周网格结构：每周 7 格、末周 future 补位不含 today 之后日期', () => {
    const today = parseDate('2025-06-18') // 周三
    const grid = buildHeatmap(wf({}), today, 1000)
    expect(grid.length).toBe(26)
    for (const w of grid) {
      expect(w.days.length).toBe(7)
    }
    // 末周：周一~周三有效，周四~周日 null
    const last = grid[25]
    expect(last.days.slice(0, 3).every((c) => c !== null)).toBe(true)
    expect(last.days.slice(3).every((c) => c === null)).toBe(true)
    expect(last.start).toBe('2025-06-16') // 6-18 是周三 → 周一 6-16
  })

  it('跨年网格：起始周在上一年 12 月，日期连续无跳变', () => {
    const today = parseDate('2025-01-08') // 周三
    const grid = buildHeatmap(wf({}), today, 1000, 4)
    // 4 周回溯应覆盖 2024-12-16 → 2025-01-08
    expect(grid[0].start).toBe('2024-12-16')
    const dates: string[] = []
    for (const w of grid) for (const c of w.days) if (c) dates.push(c.date)
    for (let i = 1; i < dates.length; i++) {
      const prev = parseDate(dates[i - 1])
      const cur = parseDate(dates[i])
      expect(cur.getTime() - prev.getTime()).toBe(86400000)
    }
    expect(dates[dates.length - 1]).toBe('2025-01-08')
  })

  it('闰年 2 月网格日期连续（含 02-29）', () => {
    const today = parseDate('2024-03-06') // 周三
    const grid = buildHeatmap(wf({}), today, 1000, 3)
    const dates: string[] = []
    for (const w of grid) for (const c of w.days) if (c) dates.push(c.date)
    expect(dates).toContain('2024-02-29')
    for (let i = 1; i < dates.length; i++) {
      expect(parseDate(dates[i]).getTime() - parseDate(dates[i - 1]).getTime()).toBe(86400000)
    }
  })

  it('days 缺失日期 count=0；周合计只含有效格', () => {
    const today = parseDate('2025-06-18')
    const grid = buildHeatmap(wf({ '2025-06-16': 300, '2025-06-17': -50, '2025-06-18': 700 }), today, 1000)
    expect(grid[25].total).toBe(950) // 300 - 50 + 700
    expect(grid[24].total).toBe(0)
  })

  it('负字数 level=0（不渲染为有写作）', () => {
    expect(heatLevel(-100, 1000)).toBe(0)
  })

  it('goal>0 档位边界（≥10%/40%/70%/100%）', () => {
    expect(heatLevel(99, 1000)).toBe(1)
    expect(heatLevel(100, 1000)).toBe(1)
    expect(heatLevel(400, 1000)).toBe(2)
    expect(heatLevel(700, 1000)).toBe(3)
    expect(heatLevel(1000, 1000)).toBe(4)
    expect(heatLevel(1001, 1000)).toBe(4)
  })

  it('goal=0 绝对档位', () => {
    expect(heatLevel(1, 0)).toBe(1)
    expect(heatLevel(500, 0)).toBe(2)
    expect(heatLevel(1500, 0)).toBe(3)
    expect(heatLevel(3000, 0)).toBe(4)
  })
})

describe('heatmap QA：统计', () => {
  it('goalDays：goal=0 时有写作即达标，负数不算', () => {
    const today = parseDate('2025-06-18')
    const grid = buildHeatmap(
      wf({ '2025-06-16': 1, '2025-06-17': -30, '2025-06-18': 50 }),
      today, 0, 1,
    )
    expect(goalDays(grid, 0)).toBe(2)
  })

  it('goalDays：goal>0 按 count>=goal', () => {
    const today = parseDate('2025-06-18')
    const grid = buildHeatmap(
      wf({ '2025-06-16': 1000, '2025-06-17': 999, '2025-06-18': 1000 }),
      today, 1000, 1,
    )
    expect(goalDays(grid, 1000)).toBe(2)
  })

  it('heatmapTotal 汇总所有周', () => {
    const today = parseDate('2025-06-18')
    const grid = buildHeatmap(wf({ '2025-06-16': 100, '2025-06-18': 40 }), today, 1000)
    expect(heatmapTotal(grid)).toBe(140)
  })
})

describe('heatmap QA：连续天数', () => {
  it('今天已写：含今天连续计数', () => {
    const today = parseDate('2025-06-18')
    const days: Record<string, number> = {}
    for (let i = 0; i < 5; i++) {
      const d = new Date(2025, 5, 18 - i)
      days[fmtDate(d)] = 100
    }
    expect(streakDays(wf(days), today)).toBe(5)
  })

  it('今天未写：从昨天起算不打断', () => {
    const today = parseDate('2025-06-18')
    const days: Record<string, number> = {}
    for (let i = 1; i <= 3; i++) {
      const d = new Date(2025, 5, 18 - i)
      days[fmtDate(d)] = 100
    }
    expect(streakDays(wf(days), today)).toBe(3)
  })

  it('中间断裂：streak 截断于断裂处', () => {
    const today = parseDate('2025-06-18')
    const days: Record<string, number> = {}
    days['2025-06-18'] = 100
    days['2025-06-17'] = 100
    // 06-16 断
    days['2025-06-15'] = 100
    expect(streakDays(wf(days), today)).toBe(2)
  })

  it('跨年连续：12-31 → 01-01 连续不断', () => {
    const today = parseDate('2025-01-02')
    const days: Record<string, number> = {
      '2025-01-02': 100,
      '2025-01-01': 100,
      '2024-12-31': 100,
      '2024-12-30': 100,
    }
    expect(streakDays(wf(days), today)).toBe(4)
  })

  it('无写作：streak=0；负字数不打断也不计入', () => {
    const today = parseDate('2025-06-18')
    expect(streakDays(wf({}), today)).toBe(0)
    const days: Record<string, number> = { '2025-06-18': 100, '2025-06-17': -50 }
    expect(streakDays(wf(days), today)).toBe(1)
  })

  it('bestStreakDays：窗口内最长段（含跨年）', () => {
    const today = parseDate('2025-01-03')
    const days: Record<string, number> = {
      '2024-12-30': 100, '2024-12-31': 100, '2025-01-01': 100,
      '2025-01-03': 100, // 01-02 断
      '2024-12-25': 100, '2024-12-26': 100,
    }
    // 窗口 4 周 = 28 天，从 2024-12-06 起
    expect(bestStreakDays(wf(days), today, 4)).toBe(3)
  })
})
