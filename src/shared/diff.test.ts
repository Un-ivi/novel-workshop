/**
 * v2.4 diff.ts 单元测试：LCS 主路径 + >2000 行段落锚点兜底。
 */
import { describe, expect, it } from 'vitest'

import { diffLinesEx, splitLines } from './diff'

describe('diffLinesEx（初稿 vs 终稿）', () => {
  it('相同文本只输出 same 行', () => {
    const rows = diffLinesEx('甲\n乙\n丙', '甲\n乙\n丙')
    expect(rows.map((r) => r.type)).toEqual(['same', 'same', 'same'])
  })

  it('新增行标 add、删除行标 del', () => {
    const rows = diffLinesEx('甲\n乙', '甲\n丙\n乙')
    expect(rows).toEqual([
      { type: 'same', text: '甲' },
      { type: 'add', text: '丙' },
      { type: 'same', text: '乙' },
    ])
    const del = diffLinesEx('甲\n乙\n丙', '甲\n丙')
    expect(del).toEqual([
      { type: 'same', text: '甲' },
      { type: 'del', text: '乙' },
      { type: 'same', text: '丙' },
    ])
  })

  it('空输入与空输出（空文档 = 0 行）', () => {
    expect(diffLinesEx('', '')).toEqual([])
    expect(diffLinesEx('甲', '')).toEqual([{ type: 'del', text: '甲' }])
    expect(diffLinesEx('', '乙')).toEqual([{ type: 'add', text: '乙' }])
  })

  it('CRLF 行尾被归一化', () => {
    expect(splitLines('甲\r\n乙')).toEqual(['甲', '乙'])
    expect(splitLines('甲\r乙')).toEqual(['甲', '乙'])
    expect(splitLines('')).toEqual([''])
    const rows = diffLinesEx('甲\r\n乙', '甲\n乙')
    expect(rows.map((r) => r.type)).toEqual(['same', 'same'])
  })

  it('完全改写时保持行内容与顺序', () => {
    const rows = diffLinesEx('旧一\n旧二', '新一\n新二')
    const dels = rows.filter((r) => r.type === 'del').map((r) => r.text)
    const adds = rows.filter((r) => r.type === 'add').map((r) => r.text)
    expect(dels).toEqual(['旧一', '旧二'])
    expect(adds).toEqual(['新一', '新二'])
  })

  it('超过 2000 行走锚点兜底仍产出正确 diff（大插入块）', () => {
    const base = Array.from({ length: 2500 }, (_, i) => `行${i}`)
    const inserted = [...base.slice(0, 1200), '插入一', '插入二', '插入三', ...base.slice(1200)]
    const rows = diffLinesEx(base.join('\n'), inserted.join('\n'))
    const adds = rows.filter((r) => r.type === 'add').map((r) => r.text)
    expect(adds).toEqual(['插入一', '插入二', '插入三'])
    // 行数守恒：same + del = 旧行数；same + add = 新行数
    const same = rows.filter((r) => r.type === 'same').length
    const delCount = rows.filter((r) => r.type === 'del').length
    expect(same + delCount).toBe(2500)
    expect(same + adds.length).toBe(2503)
  })

  it('超过 2000 行的大删除块', () => {
    const base = Array.from({ length: 2500 }, (_, i) => `行${i}`)
    const removed = [...base.slice(0, 100), ...base.slice(1500)]
    const rows = diffLinesEx(base.join('\n'), removed.join('\n'))
    const dels = rows.filter((r) => r.type === 'del').map((r) => r.text)
    expect(dels).toEqual(base.slice(100, 1500))
  })

  it('锚点兜底路径：全部改写也不崩溃且输出守恒', () => {
    const oldT = Array.from({ length: 2200 }, (_, i) => `旧${i}`).join('\n')
    const newT = Array.from({ length: 2100 }, (_, i) => `新${i}`).join('\n')
    const rows = diffLinesEx(oldT, newT)
    const same = rows.filter((r) => r.type === 'same').length
    const delCount = rows.filter((r) => r.type === 'del').length
    const adds = rows.filter((r) => r.type === 'add').length
    expect(same + delCount).toBe(2200)
    expect(same + adds).toBe(2100)
  })
})
