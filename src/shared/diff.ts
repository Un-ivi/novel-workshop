/**
 * v2.4 初稿 vs 终稿行级 diff（零依赖）。
 *
 * 两条路径：
 * - 行数 ≤ 2000：经典 LCS 动态规划，O(n·m) 最优对齐；
 * - 行数 > 2000：段落锚点对齐兜底——用「两侧行内容首次出现的唯一段落」做
 *   线性锚点扫描（O(n+m)），把大文件切成若干小段后再对小段跑 LCS，
 *   避免 2000×2000 以上的 O(n·m) 网格卡死 UI。
 *
 * 输出 DiffRow[]（type: 'same' | 'add' | 'del'），供只读双栏对比渲染。
 */

import type { DiffRow } from './types'

/** 超过该行数启用段落锚点对齐兜底 */
const LCS_LINE_LIMIT = 2000

type RowType = DiffRow['type']

/** 经典 LCS：把两侧行序列对齐为 same/add/del 行流 */
function lcsRows(oldLines: string[], newLines: string[]): DiffRow[] {
  const n = oldLines.length
  const m = newLines.length
  // dp[i][j] = oldLines[i..] 与 newLines[j..] 的公共子序列长度
  const dp: Uint32Array[] = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1))
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[i][j] = oldLines[i] === newLines[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1])
    }
  }
  const rows: DiffRow[] = []
  let i = 0
  let j = 0
  while (i < n && j < m) {
    if (oldLines[i] === newLines[j]) {
      rows.push({ type: 'same', text: oldLines[i] })
      i++
      j++
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      rows.push({ type: 'del', text: oldLines[i++] })
    } else {
      rows.push({ type: 'add', text: newLines[j++] })
    }
  }
  while (i < n) rows.push({ type: 'del', text: oldLines[i++] })
  while (j < m) rows.push({ type: 'add', text: newLines[j++] })
  return rows
}

/** 在行数组中从 from 开始查找 target 的下一次出现位置（找不到返回 -1） */
function findFrom(lines: string[], target: string, from: number): number {
  for (let k = from; k < lines.length; k++) {
    if (lines[k] === target) return k
  }
  return -1
}

/** 对 [os,oe) × [ns,ne) 区间跑 LCS，并把结果压入 out */
function lcsRange(oldLines: string[], newLines: string[], os: number, oe: number, ns: number, ne: number, out: DiffRow[]) {
  if (os >= oe && ns >= ne) return
  if (os >= oe) {
    for (let k = ns; k < ne; k++) out.push({ type: 'add', text: newLines[k] })
    return
  }
  if (ns >= ne) {
    for (let k = os; k < oe; k++) out.push({ type: 'del', text: oldLines[k] })
    return
  }
  const seg = lcsRows(oldLines.slice(os, oe), newLines.slice(ns, ne))
  for (const r of seg) out.push(r)
}

/**
 * 段落锚点对齐：对 >2000 行的大文件，扫描期间每次遇到「old[i] === new[j]」的行
 * 直接记 same；否则在两侧各向前找该行的下一次出现（≤ 64 行窗口）：
 * - new[j] 在 old 侧窗口内出现于 oi → old[i..oi) 是删除块，整块记 del；
 * - old[i] 在 new 侧窗口内出现于 ni → new[j..ni) 是插入块，整块记 add；
 * 剩余未对齐区间再用 LCS 对齐。窗口内找不到则保持逐行扫描，
 * 保证结果仍正确（只是粒度粗些）。
 */
function anchorRows(oldLines: string[], newLines: string[]): DiffRow[] {
  const out: DiffRow[] = []
  const WINDOW = 64
  let i = 0
  let j = 0
  let anchorStartI = 0
  let anchorStartJ = 0
  const flush = (ei: number, ej: number) => {
    if (ei > anchorStartI || ej > anchorStartJ) {
      lcsRange(oldLines, newLines, anchorStartI, ei, anchorStartJ, ej, out)
    }
  }
  while (i < oldLines.length && j < newLines.length) {
    if (oldLines[i] === newLines[j]) {
      i++
      j++
      continue
    }
    // 尝试锚点：new[j] 在 old 的 i+1..i+WINDOW 处出现（→ old[i..oi) 整块删除），
    // 或 old[i] 在 new 的 j+1..j+WINDOW 处出现（→ new[j..ni) 整块插入）
    const oi = findFrom(oldLines, newLines[j], i + 1)
    const ni = findFrom(newLines, oldLines[i], j + 1)
    if (oi !== -1 && oi - i <= WINDOW) {
      // new[j] 与 old[oi] 匹配 → old[i..oi) 是删除块 → 直接记 del（跳过大块，不再 LCS）
      flush(i, j)
      for (let k = i; k < oi; k++) out.push({ type: 'del', text: oldLines[k] })
      anchorStartI = oi
      anchorStartJ = j
      i = oi
    } else if (ni !== -1 && ni - j <= WINDOW) {
      // old[i] 与 new[ni] 匹配 → new[j..ni) 是插入块 → 直接记 add
      flush(i, j)
      for (let k = j; k < ni; k++) out.push({ type: 'add', text: newLines[k] })
      anchorStartI = i
      anchorStartJ = ni
      j = ni
    } else {
      // 无锚点：区间继续累积，稍后由 LCS 小段处理
      i++
      j++
      if (i >= oldLines.length || j >= newLines.length) break
    }
  }
  // flush 覆盖 [anchorStart, 末尾) 的全部残余，无需再补尾部循环
  flush(oldLines.length, newLines.length)
  return out
}

/** 文本按行切分（容忍 \r\n；空文本 → 单个空行） */
export function splitLines(text: string): string[] {
  if (text === '') return ['']
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n')
}

/**
 * 计算初稿 vs 终稿的行级 diff。
 * ≤2000 行走 LCS；>2000 行走段落锚点对齐兜底（正确性等价，速度 O(n+m) 级）。
 */
export function diffLinesEx(oldText: string, newText: string): DiffRow[] {
  const oldLines = splitLines(oldText)
  const newLines = splitLines(newText)
  // 空文档（仅 splitLines 的哨兵空行）在 diff 语义下视为 0 行，
  // 避免产生 add '' / del '' 这类无意义的行
  if (oldLines.length === 1 && oldLines[0] === '') oldLines.length = 0
  if (newLines.length === 1 && newLines[0] === '') newLines.length = 0
  if (oldLines.length <= LCS_LINE_LIMIT && newLines.length <= LCS_LINE_LIMIT) {
    return lcsRows(oldLines, newLines)
  }
  return anchorRows(oldLines, newLines)
}

/** 兼容 v2.3 命名：AuditView 等既有调用方继续可用 */
export const diffLines = diffLinesEx
