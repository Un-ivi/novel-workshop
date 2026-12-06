/**
 * VirtualList（v2.5）：固定行高窗口化列表（自研，零依赖）
 * - 纯函数 visibleRange 承担全部窗口计算（可单测）
 * - 容器 scroll → 计算 [start, end) 可见区间（含 overscan 上下缓冲）→ 只渲染该区间
 * - 渲染：外层撑总高度 + 内层 translateY 定位，避免 thousand-node DOM
 */
import { useCallback, useMemo, useRef, useState, type ReactNode } from 'react'

/** 默认上下缓冲行数 */
export const DEFAULT_OVERSCAN = 5

/**
 * 计算可见窗口 [start, end)：end 为排他索引，保证 ≤ itemCount。
 * scrollTop 可能为负（浏览器回弹）→ clamp 到 0；空列表返回 [0,0)。
 */
export function visibleRange(
  scrollTop: number,
  viewportHeight: number,
  itemCount: number,
  rowHeight: number,
  overscan: number = DEFAULT_OVERSCAN
): { start: number; end: number } {
  if (itemCount <= 0 || rowHeight <= 0 || viewportHeight <= 0) {
    return { start: 0, end: 0 }
  }
  const st = Math.max(0, scrollTop)
  const first = Math.floor(st / rowHeight)
  const start = Math.max(0, first - overscan)
  const visibleCount = Math.ceil(viewportHeight / rowHeight)
  const end = Math.min(itemCount, first + visibleCount + overscan)
  return { start, end }
}

interface VirtualListProps<T> {
  items: T[]
  /** 固定行高（px），窗口计算依赖 */
  rowHeight: number
  /** 视口高度（px） */
  height: number
  /** 行渲染器 */
  renderRow: (item: T, index: number) => ReactNode
  /** 上下缓冲行数（默认 5） */
  overscan?: number
  className?: string
  onScrollTo?: (scrollTop: number) => void
}

export default function VirtualList<T>({
  items,
  rowHeight,
  height,
  renderRow,
  overscan = DEFAULT_OVERSCAN,
  className,
  onScrollTo
}: VirtualListProps<T>) {
  const [scrollTop, setScrollTop] = useState(0)
  const rafRef = useRef(0)

  const { start, end } = useMemo(
    () => visibleRange(scrollTop, height, items.length, rowHeight, overscan),
    [scrollTop, height, items.length, rowHeight, overscan]
  )

  const handleScroll = useCallback(
    (e: React.UIEvent<HTMLDivElement>) => {
      const top = e.currentTarget.scrollTop
      // rAF 合帧：高频 scroll 事件每帧只算一次
      cancelAnimationFrame(rafRef.current)
      rafRef.current = requestAnimationFrame(() => {
        setScrollTop(top)
        onScrollTo?.(top)
      })
    },
    [onScrollTo]
  )

  const rows = useMemo(
    () =>
      items.slice(start, end).map((item, i) => (
        <div
          key={start + i}
          style={{ position: 'absolute', top: (start + i) * rowHeight, left: 0, right: 0, height: rowHeight }}
        >
          {renderRow(item, start + i)}
        </div>
      )),
    [items, start, end, rowHeight, renderRow]
  )

  return (
    <div
      className={className}
      style={{ height, overflowY: 'auto', position: 'relative' }}
      onScroll={handleScroll}
    >
      <div style={{ height: items.length * rowHeight, position: 'relative' }}>{rows}</div>
    </div>
  )
}
