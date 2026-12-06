/**
 * QA 独立验收测试（v2.4 diff.ts）：
 * 边界：空输入、全等、全删、交错增删、>2000 行退化路径 + 行数守恒不变量。
 * 行数守恒：same+del 行数 = oldLines 行数；same+add 行数 = newLines 行数。
 */
import { describe, expect, it } from 'vitest'
import { diffLinesEx, splitLines } from './diff'
import type { DiffRow } from './types'

function counts(rows: DiffRow[]) {
  const same = rows.filter((r) => r.type === 'same').length
  const add = rows.filter((r) => r.type === 'add').length
  const del = rows.filter((r) => r.type === 'del').length
  return { same, add, del }
}

/** 不变量：same+del == old 行数；same+add == new 行数 */
function expectConservation(oldText: string, newText: string) {
  const rows = diffLinesEx(oldText, newText)
  const { same, add, del } = counts(rows)
  const oldN = splitLines(oldText).length
  const newN = splitLines(newText).length
  // 空文本哨兵行在 diff 内视为 0 行
  const o = oldText === '' ? 0 : oldN
  const n = newText === '' ? 0 : newN
  expect(same + del).toBe(o)
  expect(same + add).toBe(n)
  // 行序保持：same/add 提取后应还原 new 文本；same/del 还原 old 文本
  const fromNew = rows.filter((r) => r.type !== 'del').map((r) => r.text).join('\n')
  const fromOld = rows.filter((r) => r.type !== 'add').map((r) => r.text).join('\n')
  expect(fromNew).toBe(newText.replace(/\r\n/g, '\n').replace(/\r/g, '\n'))
  expect(fromOld).toBe(oldText.replace(/\r\n/g, '\n').replace(/\r/g, '\n'))
}

describe('diff QA：基础边界', () => {
  it('空输入 vs 空输入 → 无行', () => {
    expect(diffLinesEx('', '')).toEqual([])
  })

  it('空输入 → 有内容：全部 add（无 del ""）', () => {
    const rows = diffLinesEx('', '第一行\n第二行')
    expect(rows.every((r) => r.type === 'add')).toBe(true)
    expect(rows.some((r) => r.text === '')).toBe(false)
  })

  it('有内容 → 空输入：全部 del（无 add ""）', () => {
    const rows = diffLinesEx('第一行\n第二行', '')
    expect(rows.every((r) => r.type === 'del')).toBe(true)
    expect(rows.some((r) => r.text === '')).toBe(false)
  })

  it('全等文本 → 全 same', () => {
    const text = Array.from({ length: 50 }, (_, i) => `行${i}`).join('\n')
    const rows = diffLinesEx(text, text)
    expect(rows.every((r) => r.type === 'same')).toBe(true)
  })

  it('CRLF 归一化不产生伪差异', () => {
    const rows = diffLinesEx('a\r\nb\r\nc', 'a\nb\nc')
    expect(rows.every((r) => r.type === 'same')).toBe(true)
  })
})

describe('diff QA：交错增删（LCS 正确性）', () => {
  it('交错插入与删除', () => {
    const rows = diffLinesEx('a\nX\nb\nY\nc', 'a\nb1\nb\nc1\nc')
    const { same, add, del } = counts(rows)
    expect(same).toBe(3) // a, b, c
    expect(del).toBe(2) // X, Y
    expect(add).toBe(2) // b1, c1
  })

  it('整块替换（delete all + insert all）', () => {
    const rows = diffLinesEx('旧1\n旧2\n旧3', '新1\n新2\n新3\n新4')
    const { same, add, del } = counts(rows)
    expect(same).toBe(0)
    expect(del).toBe(3)
    expect(add).toBe(4)
  })
})

describe('diff QA：>2000 行退化路径（锚点兜底）', () => {
  const N = 1200
  const base = Array.from({ length: N }, (_, i) => `正文行${i}`).join('\n')

  it('大文件小改动：行数守恒且差异定位正确', () => {
    const lines = base.split('\n')
    lines[500] = '修改后的行'
    const modified = lines.join('\n')
    const rows = diffLinesEx(base, modified)
    // 走锚点路径（>2000 行）
    expect(rows.length).toBeGreaterThan(0)
    const { same, add, del } = counts(rows)
    expect(same + del).toBe(N)
    expect(same + add).toBe(N)
    expect(del).toBe(1)
    expect(add).toBe(1)
    expect(rows.find((r) => r.type === 'add')?.text).toBe('修改后的行')
  })

  it('大文件中部插入大块（≤64 行窗口内锚定）', () => {
    const lines = base.split('\n')
    lines.splice(600, 0, ...Array.from({ length: 30 }, (_, i) => `插入行${i}`))
    const modified = lines.join('\n')
    const rows = diffLinesEx(base, modified)
    const { same, add, del } = counts(rows)
    expect(del).toBe(0)
    expect(add).toBe(30)
    expect(same).toBe(N)
  })

  it('大文件整块删除（锚点路径）', () => {
    const lines = base.split('\n')
    lines.splice(400, 50)
    const modified = lines.join('\n')
    const rows = diffLinesEx(base, modified)
    const { same, add, del } = counts(rows)
    expect(add).toBe(0)
    expect(del).toBe(50)
    expect(same).toBe(N - 50)
  })

  it('大文件无任何共同行（无锚点，退化为逐块 LCS）：守恒不破', () => {
    const oldText = Array.from({ length: 1001 }, (_, i) => `旧${i}`).join('\n')
    const newText = Array.from({ length: 1001 }, (_, i) => `新${i}`).join('\n')
    expectConservation(oldText, newText)
    const rows = diffLinesEx(oldText, newText)
    expect(rows.every((r) => r.type !== 'same')).toBe(true)
  })

  it('大文件随机扰动 20 处：行数守恒 + 还原一致', () => {
    let rng = 42
    const rand = () => (rng = (rng * 1103515245 + 12345) % 2147483648) / 2147483648
    const lines = base.split('\n')
    for (let k = 0; k < 20; k++) {
      const idx = Math.floor(rand() * lines.length)
      if (rand() < 0.5) lines.splice(idx, 0, `扰动插入${k}`)
      else lines[idx] = `扰动修改${k}`
    }
    expectConservation(base, lines.join('\n'))
  })

  it('一侧 >2000、另一侧空：全 del 且不挂死', () => {
    const rows = diffLinesEx(base, '')
    expect(rows.every((r) => r.type === 'del')).toBe(true)
    expect(rows.length).toBe(N)
  })

  it('超长单行文本（>2000 行但行内容含重复）守恒', () => {
    const oldText = Array.from({ length: 2100 }, (_, i) => (i % 7 === 0 ? '重复行' : `独${i}`)).join('\n')
    const newText = Array.from({ length: 2100 }, (_, i) => (i % 7 === 0 ? '重复行' : `改${i}`)).join('\n')
    expectConservation(oldText, newText)
  })
})

describe('diff QA：多内容随机模糊（≤2000 行 LCS）', () => {
  it('随机增删改 50 轮全部守恒', () => {
    let rng = 7
    const rand = () => (rng = (rng * 48271) % 2147483647) / 2147483647
    let text = Array.from({ length: 80 }, (_, i) => `行${i}`).join('\n')
    for (let round = 0; round < 50; round++) {
      const lines = text.split('\n')
      const idx = Math.floor(rand() * lines.length)
      const op = rand()
      if (op < 0.33) lines.splice(idx, 0, `增${round}`)
      else if (op < 0.66) lines.splice(idx, 1)
      else lines[idx] = `改${round}`
      text = lines.join('\n')
      expectConservation(text === '' ? '' : text, text)
    }
  })
})
