import { useEffect, useMemo, useState } from 'react'
import { diffLinesEx } from '../shared/diff'
import type { DiffRow } from '../shared/types'
import { Icon } from './Common'

/**
 * v2.4 初稿 vs 终稿对比面板（只读双栏）。
 * 铁律：绝不写 meta.draft——关闭面板只恢复 UI 状态，不动任何数据。
 * 渲染：同一 DiffRow 双栏同行渲染（左=初稿/右=终稿）；
 * 连续相同行超过 2 行折叠为「… N 行相同 …」占位（点击展开），聚焦差异。
 */

/** 折叠阈值：连续 same 行超过该数才折叠 */
const FOLD_THRESHOLD = 6

/** 折叠后保留的首尾 same 行数（上下文） */
const FOLD_CONTEXT = 2

interface FoldBlock {
  kind: 'rows'
  rows: DiffRow[]
}

interface FoldGap {
  kind: 'gap'
  count: number
  /** 被折叠的 same 行（展开时显示） */
  hidden: DiffRow[]
}

type Segment = FoldBlock | FoldGap

/** 把长串 same 行折叠为 gap 段（保留首尾 FOLD_CONTEXT 行上下文） */
function foldSegments(rows: DiffRow[]): Segment[] {
  const segs: Segment[] = []
  let buf: DiffRow[] = []
  let sameRun: DiffRow[] = []
  const flushBuf = () => {
    if (buf.length) {
      segs.push({ kind: 'rows', rows: buf })
      buf = []
    }
  }
  const flushSame = () => {
    if (!sameRun.length) return
    if (sameRun.length > FOLD_THRESHOLD) {
      // 折叠态保留首尾各 FOLD_CONTEXT 行，按钮上的计数只算被隐藏的中间部分
      segs.push({ kind: 'gap', count: sameRun.length - FOLD_CONTEXT * 2, hidden: sameRun })
      sameRun = []
      return
    }
    buf = buf.concat(sameRun)
    sameRun = []
  }
  for (const r of rows) {
    if (r.type === 'same') sameRun.push(r)
    else {
      flushSame()
      flushBuf()
      buf.push(r)
    }
  }
  flushSame()
  flushBuf()
  return segs
}

export default function DiffPanel({
  open,
  draft,
  current,
  chapterTitle,
  leftTitle = '初稿',
  rightTitle = '终稿',
  onClose
}: {
  open: boolean
  draft: string
  current: string
  chapterTitle: string
  /** 左栏标题（v4.1：历史备份对比时为「备份 <时间>」） */
  leftTitle?: string
  /** 右栏标题（v4.1：历史备份对比时为「当前正文」） */
  rightTitle?: string
  onClose(): void
}) {
  const [expanded, setExpanded] = useState<Set<number>>(new Set())
  // 每次打开重置折叠展开态（防上一章的展开残留）
  useEffect(() => {
    if (open) setExpanded(new Set())
  }, [open, draft, current])

  const rows = useMemo(() => (open ? diffLinesEx(draft, current) : []), [open, draft, current])
  const segs = useMemo(() => (open ? foldSegments(rows) : []), [open, rows])

  const stats = useMemo(() => {
    const add = rows.filter((r) => r.type === 'add').length
    const del = rows.filter((r) => r.type === 'del').length
    const same = rows.filter((r) => r.type === 'same').length
    return { add, del, same }
  }, [rows])

  // Esc 关闭
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, onClose])

  if (!open) return null

  const added = stats.add
  const removed = stats.del

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-8" onClick={onClose}>
      <div
        className="animate-scale flex h-full max-h-[90vh] w-full max-w-6xl flex-col rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* 头部 */}
        <div className="flex shrink-0 items-center justify-between border-b border-[var(--border)] px-5 py-3">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="history" size={15} className="text-[var(--accent)]" />
            {leftTitle} vs {rightTitle} · {chapterTitle}
            <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">
              +{added} / −{removed} · 相同 {stats.same} 行
            </span>
          </h3>
          <button
            onClick={onClose}
            title="关闭（Esc）"
            className="rounded-lg px-2 py-1 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
          >
            ✕
          </button>
        </div>

        {/* 双栏表头 */}
        <div className="flex shrink-0 border-b border-[var(--border)] text-[11px] font-semibold text-[var(--dim)]">
          <div className="flex-1 border-r border-[var(--border)] px-4 py-1.5">{leftTitle}（只读）</div>
          <div className="flex-1 px-4 py-1.5">{rightTitle}</div>
        </div>

        {/* 双栏内容 */}
        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* 左栏：初稿 */}
          <div className="flex-1 overflow-y-auto border-r border-[var(--border)] px-4 py-3 text-xs leading-relaxed">
            {renderColumn(segs, 'del', expanded, setExpanded)}
          </div>
          {/* 右栏：终稿 */}
          <div className="flex-1 overflow-y-auto px-4 py-3 text-xs leading-relaxed">
            {renderColumn(segs, 'add', expanded, setExpanded)}
          </div>
        </div>

        <p className="shrink-0 border-t border-[var(--border)] px-5 py-2 text-[10px] text-[var(--dim)] opacity-70">
          对比面板为只读视图，不会修改任一版本；Esc 或点击遮罩关闭。
        </p>
      </div>
    </div>
  )
}

/** 单栏渲染：del 行只进左栏，add 行只进右栏，same 行两栏都进 */
function renderColumn(
  segs: Segment[],
  mine: 'del' | 'add',
  expanded: Set<number>,
  setExpanded: (s: Set<number>) => void
) {
  const out: JSX.Element[] = []
  let gapIdx = 0
  segs.forEach((seg) => {
    if (seg.kind === 'gap') {
      const idx = gapIdx++
      if (expanded.has(idx)) {
        seg.hidden.forEach((r, i) =>
          out.push(
            <p key={`g${idx}-${i}`} className="rounded bg-[var(--panel2)] px-2 py-0.5 text-[var(--dim)]">
              {r.text || '\u00A0'}
            </p>
          )
        )
      } else {
        out.push(
          <button
            key={`g${idx}`}
            onClick={() => setExpanded(new Set(expanded).add(idx))}
            className="my-0.5 block w-full rounded border border-dashed border-[var(--border)] px-2 py-0.5 text-center text-[10px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
          >
            ⋯ {seg.count} 行相同（点击展开）⋯
          </button>
        )
        // v2.9.6：保留首部上下文——此前只渲染尾部，首部 2 行被吞，左右栏行数与统计不自洽
        seg.hidden.slice(0, FOLD_CONTEXT).forEach((r, i) =>
          out.push(
            <p key={`gh${idx}-${i}`} className="rounded bg-[var(--panel2)] px-2 py-0.5 text-[var(--dim)]">
              {r.text || '\u00A0'}
            </p>
          )
        )
        // 保留尾上下文
        seg.hidden.slice(-FOLD_CONTEXT).forEach((r, i) =>
          out.push(
            <p key={`gt${idx}-${i}`} className="rounded bg-[var(--panel2)] px-2 py-0.5 text-[var(--dim)]">
              {r.text || '\u00A0'}
            </p>
          )
        )
      }
      return
    }
    for (const r of seg.rows) {
      if (r.type === 'same') {
        out.push(
          <p key={`${mine}-${out.length}`} className="rounded bg-[var(--panel2)] px-2 py-0.5 text-[var(--dim)]">
            {r.text || '\u00A0'}
          </p>
        )
      } else if (r.type === mine) {
        out.push(
          <p
            key={`${mine}-${out.length}`}
            className={`rounded px-2 py-0.5 font-medium ${
              mine === 'add' ? 'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400' : 'bg-red-500/10 text-red-500'
            }`}
          >
            {mine === 'add' ? '+ ' : '− '}
            {r.text || '\u00A0'}
          </p>
        )
      }
      // 不是本栏的差异行跳过（另一栏渲染）
    }
  })
  return out.length ? out : <p className="py-4 text-center text-[var(--dim)]">（无内容）</p>
}
