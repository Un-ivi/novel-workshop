/**
 * v2.5 前端单测（vitest，零 DOM 依赖）：
 * - visibleRange：虚拟滚动窗口计算（纯函数）
 * - measureWithFrame：rAF 含首帧计时 wrapper（注入 frameFn）
 */
import { describe, it, expect, vi } from 'vitest'
import { visibleRange, DEFAULT_OVERSCAN } from './VirtualList'
import { measureWithFrame } from './perf'

describe('visibleRange：虚拟滚动窗口计算', () => {
  const H = 400 // 视口高
  const RH = 40 // 行高 → 每屏 10 行

  it('顶部无滚动：含上下 overscan', () => {
    const r = visibleRange(0, H, 1000, RH)
    expect(r.start).toBe(0)
    // first=0, visible=10, end=min(1000, 0+10+5)=15
    expect(r.end).toBe(10 + DEFAULT_OVERSCAN)
    expect(r.end - r.start).toBeLessThanOrEqual(10 + DEFAULT_OVERSCAN * 2)
  })

  it('中部滚动：start/end 随 scrollTop 平移', () => {
    // scrollTop=2000 → first=50，start=45，end=50+10+5=65
    const r = visibleRange(2000, H, 1000, RH)
    expect(r.start).toBe(50 - DEFAULT_OVERSCAN)
    expect(r.end).toBe(50 + 10 + DEFAULT_OVERSCAN)
  })

  it('滚动到底：end 不越过 itemCount', () => {
    // 1000 行 × 40 = 40000 总高；滚到底 scrollTop = 40000-400 = 39600 → first=990
    const r = visibleRange(39600, H, 1000, RH)
    expect(r.start).toBe(990 - DEFAULT_OVERSCAN)
    expect(r.end).toBe(1000)
  })

  it('负 scrollTop（浏览器回弹）clamp 到 0', () => {
    const r = visibleRange(-100, H, 100, RH)
    expect(r.start).toBe(0)
    expect(r.end).toBeGreaterThan(0)
  })

  it('空列表 / 非法行高 / 零视口 → 空窗口', () => {
    expect(visibleRange(0, H, 0, RH)).toEqual({ start: 0, end: 0 })
    expect(visibleRange(0, H, 100, 0)).toEqual({ start: 0, end: 0 })
    expect(visibleRange(0, 0, 100, RH)).toEqual({ start: 0, end: 0 })
  })

  it('overscan=0 时只渲染可见行', () => {
    const r = visibleRange(400, H, 1000, RH, 0)
    expect(r.start).toBe(10)
    expect(r.end).toBe(20)
  })

  it('项目数小于一屏：全量渲染', () => {
    const r = visibleRange(0, H, 8, RH)
    expect(r.start).toBe(0)
    expect(r.end).toBe(8)
  })

  it('窗口大小上界：end-start ≤ 可见行 + 2×overscan', () => {
    for (const st of [0, 333, 2000, 39600]) {
      const r = visibleRange(st, H, 1000, RH)
      expect(r.end - r.start).toBeLessThanOrEqual(Math.ceil(H / RH) + DEFAULT_OVERSCAN * 2)
    }
  })
})

describe('measureWithFrame：rAF 含首帧计时 wrapper', () => {
  it('返回耗时毫秒数与操作结果', async () => {
    const frame = vi.fn(async () => {})
    const { ms, result } = await measureWithFrame(async () => 42, frame)
    expect(result).toBe(42)
    expect(ms).toBeGreaterThanOrEqual(0)
    expect(frame).toHaveBeenCalledTimes(1)
  })

  it('耗时包含异步操作的真实时长（≥ op 内的 sleep）', async () => {
    const op = () => new Promise<number>((res) => setTimeout(() => res(1), 30))
    const { ms } = await measureWithFrame(op, async () => {})
    expect(ms).toBeGreaterThanOrEqual(25)
  })

  it('op 抛错时向上抛出，不吞异常', async () => {
    const boom = async () => {
      throw new Error('boom')
    }
    await expect(measureWithFrame(boom, async () => {})).rejects.toThrow('boom')
  })
})
