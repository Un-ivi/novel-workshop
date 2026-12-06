/**
 * 本地确定性算法（零 token）：
 * - n-gram 重复词检测：滑窗统计 AI 口头禅与重复用词
 * - 张力曲线/节拍器：按全书进度计算每章期望强度（与 Rust prompt.rs 同公式）
 * - LCS 行级差异：修订稿对比初稿（v2.3，零第三方库）
 */
import type { DiffRow } from './types'

/* ---------- n-gram 重复检测 ---------- */

/** 虚词开头的窗口意义不大，过滤掉 */
const STOP_HEADS = '的了着地得是个在也都被把和对于上中里就有不这那很便以及'

export interface RepeatItem {
  /** 重复片段 */
  text: string
  /** 出现次数 */
  count: number
  /** 各次出现的起始位置 */
  positions: number[]
}

export interface RepeatReport {
  items: RepeatItem[]
  /** 全文长度 */
  totalLength: number
}

/** 找出文本中连续 n 字片段出现 ≥ minCount 次的情况（合并被更长片段覆盖的短片段） */
function scanNgram(text: string, n: number, minCount: number): RepeatItem[] {
  const counts = new Map<string, number[]>()
  for (let i = 0; i + n <= text.length; i++) {
    const win = text.slice(i, i + n)
    // 含过多空白/标点的窗口跳过
    if (/[\n\r\t]/.test(win)) continue
    const arr = counts.get(win)
    if (arr) arr.push(i)
    else counts.set(win, [i])
  }
  const items: RepeatItem[] = []
  for (const [win, positions] of counts) {
    if (positions.length < minCount) continue
    // 虚词开头（或以标点开头）的窗口过滤
    if (STOP_HEADS.includes(win[0]) || /[，。！？；：、"'（）\s]/.test(win[0])) continue
    items.push({ text: win, count: positions.length, positions })
  }
  // 按次数降序、长度降序
  items.sort((a, b) => b.count - a.count || b.text.length - a.text.length)
  return items
}

/**
 * 重复词检测：n=4 与 n=6 两档滑窗（出现≥3次），合并被更长片段完全覆盖的短片段。
 * 输出重复片段 + 位置 + 次数，供 UI 高亮。
 */
export function detectRepeats(text: string, minCount = 3): RepeatReport {
  const long = scanNgram(text, 6, minCount)
  const short = scanNgram(text, 4, minCount)
  // 短片段若被任何长片段包含则丢弃
  const filtered = short.filter((s) => !long.some((l) => l.text.includes(s.text)))
  return { items: [...long, ...filtered].slice(0, 60), totalLength: text.length }
}

/* ---------- 张力曲线 / 节拍器 ---------- */

/** 默认起承转合节拍模板 */
export const DEFAULT_BEAT_PROFILE = [0.3, 0.5, 0.9, 0.6] as const

export interface BeatInfo {
  /** 节拍角色：起 / 承 / 转 / 合 */
  role: '起' | '承' | '转' | '合'
  /** 期望强度 0-10 */
  expected: number
}

/**
 * expected(全书进度, 前章实际强度) → 0~10
 * 进度按起承转合四段取节拍模板值，再向前章实际强度平滑收敛（确定性，无随机）
 */
export function expectedTension(progress: number, prevStrength: number, beatProfile?: number[]): BeatInfo {
  const prof = beatProfile && beatProfile.length === 4 ? beatProfile : DEFAULT_BEAT_PROFILE
  const p = Math.min(1, Math.max(0, progress))
  const section = Math.min(3, Math.floor(p * 4))
  const roles: BeatInfo['role'][] = ['起', '承', '转', '合']
  let expected = prof[section] * 10
  if (prevStrength > 0) {
    expected = expected * 0.7 + Math.min(10, Math.max(0, prevStrength * 0.85)) * 0.3
  }
  return { role: roles[section], expected: Math.min(10, Math.max(1, expected)) }
}

/** 全书每章的张力期望曲线（outline 长度即总章数；已有实际 target 优先） */
export function tensionCurve(
  targets: (number | undefined)[],
  beatProfile?: number[]
): BeatInfo[] {
  const out: BeatInfo[] = []
  let prev = 0
  for (let i = 0; i < targets.length; i++) {
    const progress = targets.length <= 1 ? 0 : i / (targets.length - 1)
    const info = expectedTension(progress, prev, beatProfile)
    const expected = targets[i] ?? info.expected
    out.push({ role: info.role, expected })
    prev = expected
  }
  return out
}

/* ---------- v2.3：LCS 行级差异（对比初稿，零第三方库） ---------- */

/** LCS DP 行数上限（超过则退化为逐行标记，避免 O(n·m) 内存爆炸） */
const DIFF_MAX_LINES = 4000

/**
 * 行级差异：以「旧文本」为基准，标记每行是 same / add（新文本新增）/ del（旧文本被删）。
 * 经典 LCS 动态规划；超大文本（>4000 行）退化为线性标记（旧文本行全 del、新文本行全 add）。
 * 输出顺序：del 与 add 就近配对（先 del 后 add），便于左右对照阅读。
 */
export function diffLines(oldText: string, newText: string): DiffRow[] {
  const a = oldText.length ? oldText.split('\n') : []
  const b = newText.length ? newText.split('\n') : []

  // 超大输入保护：放弃 LCS，线性输出（保证不卡死 UI）
  if (a.length > DIFF_MAX_LINES || b.length > DIFF_MAX_LINES) {
    return [
      ...a.map((text): DiffRow => ({ type: 'del', text })),
      ...b.map((text): DiffRow => ({ type: 'add', text }))
    ]
  }

  // LCS 长度表（滚动行节省内存）
  const n = a.length
  const m = b.length
  // dp[i][j] = a[i..] 与 b[j..] 的 LCS 长度；用 (n+1) 行滚动数组
  let dp: Uint32Array = new Uint32Array(m + 1)
  let dpNext: Uint32Array = new Uint32Array(m + 1)
  // 回溯方向表：0=斜（相同/替换）1=上 2=左
  const dir = new Uint8Array((n + 1) * (m + 1))
  const idx = (i: number, j: number) => i * (m + 1) + j

  for (let i = n - 1; i >= 0; i--) {
    dpNext = dp
    dp = new Uint32Array(m + 1)
    for (let j = m - 1; j >= 0; j--) {
      if (a[i] === b[j]) {
        dp[j] = dpNext[j + 1] + 1
        dir[idx(i, j)] = 0
      } else if (dpNext[j] >= dp[j + 1]) {
        // 走「删除 a[i]」分支（沿 i 前进）不劣于「新增 b[j]」→ 标记删除
        dp[j] = dpNext[j]
        dir[idx(i, j)] = 1
      } else {
        // 走「新增 b[j]」分支（沿 j 前进）更优 → 标记新增
        dp[j] = dp[j + 1]
        dir[idx(i, j)] = 2
      }
    }
  }

  const rows: DiffRow[] = []
  // 待 flush 的连续 del/add 组：del 组先输出再输出 add 组（就近配对）
  let delBuf: DiffRow[] = []
  let addBuf: DiffRow[] = []
  const flush = () => {
    if (delBuf.length || addBuf.length) {
      rows.push(...delBuf, ...addBuf)
      delBuf = []
      addBuf = []
    }
  }
  let i = 0
  let j = 0
  while (i < n && j < m) {
    const d = dir[idx(i, j)]
    if (d === 0) {
      flush()
      rows.push({ type: 'same', text: a[i] })
      i++
      j++
    } else if (d === 1) {
      delBuf.push({ type: 'del', text: a[i] })
      i++
    } else {
      addBuf.push({ type: 'add', text: b[j] })
      j++
    }
  }
  while (i < n) delBuf.push({ type: 'del', text: a[i++] })
  while (j < m) addBuf.push({ type: 'add', text: b[j++] })
  flush()
  return rows
}
