/**
 * 本地确定性算法单元测试（vitest，零网络依赖）：
 * - detectRepeats：n-gram 重复检测（≥3 次、虚词/标点开头过滤、长短片段去重）
 * - expectedTension / tensionCurve：张力曲线与节拍器（与 Rust prompt.rs 同公式）
 */
import { describe, it, expect } from 'vitest'
import { detectRepeats, expectedTension, tensionCurve, diffLines, DEFAULT_BEAT_PROFILE } from './algorithms'

describe('detectRepeats：n-gram 重复检测', () => {
  it('检测出现 ≥3 次的 6 字片段，返回次数与位置', () => {
    const seg = '天命碑文现身'
    const text = seg.repeat(3)
    const report = detectRepeats(text)
    const item = report.items.find((r) => r.text === seg)
    expect(item).toBeDefined()
    expect(item!.count).toBe(3)
    expect(item!.positions).toEqual([0, 6, 12])
    expect(report.totalLength).toBe(18)
  })

  it('出现次数不足 minCount 的片段不报告', () => {
    const seg = '天命碑文现身'
    const text = seg.repeat(2) // 只有 2 次
    const report = detectRepeats(text)
    expect(report.items.find((r) => r.text === seg)).toBeUndefined()
  })

  it('minCount 参数可调：minCount=2 时两次重复也报告', () => {
    const seg = '天命碑文现身'
    const text = seg.repeat(2)
    const report = detectRepeats(text, 2)
    const item = report.items.find((r) => r.text === seg)
    expect(item).toBeDefined()
    expect(item!.count).toBe(2)
    expect(item!.positions).toEqual([0, 6])
  })

  it('虚词开头的窗口被过滤（不产生口头禅误报）', () => {
    // 窗口 "的了着的了" 连续 3 次出现，但以虚词"的"开头 → 应被过滤
    const seg = '的了着的了'
    const text = seg.repeat(3)
    const report = detectRepeats(text)
    expect(report.items).toEqual([])
  })

  it('被更长片段完全覆盖的短片段被合并（n=6 覆盖 n=4）', () => {
    const long = '斩天剑诀出鞘'
    const short = '斩天剑诀'
    const text = long.repeat(3)
    const report = detectRepeats(text)
    const longItem = report.items.find((r) => r.text === long)
    expect(longItem).toBeDefined()
    const shortItem = report.items.find((r) => r.text === short)
    expect(shortItem).toBeUndefined()
    // 也不应残留任何短于长片段的、被其包含的片段
    expect(report.items.every((r) => !long.includes(r.text) || r.text === long)).toBe(true)
  })

  it('跨段（含换行）的 6 字窗口跳过，不夸大重复', () => {
    const text = '永不屈服\n永不屈服\n永不屈服'
    const report = detectRepeats(text)
    // 6 字窗口必含 \n → 不应报告任何跨段窗口
    expect(report.items.every((r) => !/[\n]/.test(r.text))).toBe(true)
    expect(report.items.find((r) => r.text === '永不屈服永不')).toBeUndefined()
    // 段内 4 字窗口 "永不屈服" 真实重复 3 次，应正常报告
    const item = report.items.find((r) => r.text === '永不屈服')
    expect(item).toBeDefined()
    expect(item!.count).toBe(3)
  })

  it('完全无重复的正常文本返回空列表', () => {
    const text = '少年推开柴门，一阵冷风裹挟着雪粒扑面而来，他缩了缩脖子。'
    const report = detectRepeats(text)
    expect(report.items).toEqual([])
    expect(report.totalLength).toBe(text.length)
  })

  it('空文本返回空列表且 totalLength 为 0', () => {
    const report = detectRepeats('')
    expect(report.items).toEqual([])
    expect(report.totalLength).toBe(0)
  })

  it('确定性：同一输入两次结果完全一致', () => {
    const text = '山那边的灯火山那边的灯火山那边的灯火'
    const a = detectRepeats(text)
    const b = detectRepeats(text)
    expect(a).toEqual(b)
  })
})

describe('expectedTension：节拍器（与 Rust prompt.rs 同公式）', () => {
  it('前章强度为 0 时按起承转合四段取节拍模板值', () => {
    expect(expectedTension(0.0, 0).expected).toBeCloseTo(3.0, 9) // 起 0.3×10
    expect(expectedTension(0.3, 0).expected).toBeCloseTo(5.0, 9) // 承 0.5×10
    expect(expectedTension(0.5, 0).expected).toBeCloseTo(9.0, 9) // 转 0.9×10
    expect(expectedTension(0.8, 0).expected).toBeCloseTo(6.0, 9) // 合 0.6×10
    // 段界 floor(p*4)：p=0.25 → 承，p=1.0 → 合
    expect(expectedTension(0.25, 0).expected).toBeCloseTo(5.0, 9)
    expect(expectedTension(1.0, 0).expected).toBeCloseTo(6.0, 9)
  })

  it('返回对应段落角色 起/承/转/合', () => {
    expect(expectedTension(0.0, 0).role).toBe('起')
    expect(expectedTension(0.3, 0).role).toBe('承')
    expect(expectedTension(0.5, 0).role).toBe('转')
    expect(expectedTension(0.8, 0).role).toBe('合')
  })

  it('前章强度 >0 时按 0.7/0.3 平滑收敛', () => {
    // p=0（3.0），prev=10 → 3*0.7 + (10*0.85)*0.3 = 2.1 + 2.55 = 4.65
    expect(expectedTension(0.0, 10).expected).toBeCloseTo(4.65, 9)
    // p=0.5（9.0），prev=5 → 6.3 + 4.25*0.3 = 7.575
    expect(expectedTension(0.5, 5).expected).toBeCloseTo(7.575, 9)
  })

  it('prevStrength 超界被 clamp 在 prev*0.85 ≤ 10', () => {
    // prev=99 → 99*0.85=84.15 → clamp 10 → 2.1 + 3.0 = 5.1（Rust/TS 同公式）
    expect(expectedTension(0.0, 99).expected).toBeCloseTo(5.1, 9)
  })

  it('progress 超界 clamp 到 [0,1]', () => {
    expect(expectedTension(-0.5, 0).expected).toBeCloseTo(3.0, 9)
    expect(expectedTension(2.0, 0).expected).toBeCloseTo(6.0, 9)
  })

  it('非 4 长度 beatProfile 回落默认模板；4 长度自定义生效', () => {
    expect(expectedTension(0.5, 0, [1.0, 2.0]).expected).toBeCloseTo(9.0, 9)
    expect(expectedTension(0.5, 0, [0.1, 0.2, 0.8, 0.4]).expected).toBeCloseTo(8.0, 9)
    expect(DEFAULT_BEAT_PROFILE).toEqual([0.3, 0.5, 0.9, 0.6])
  })

  it('结果下限 clamp 到 1', () => {
    expect(expectedTension(0.0, 0, [0.01, 0.1, 0.1, 0.1]).expected).toBeCloseTo(1.0, 9)
  })

  it('确定性：同一输入两次输出完全相同', () => {
    const a = expectedTension(0.37, 6.2)
    const b = expectedTension(0.37, 6.2)
    expect(a).toEqual(b)
  })
})

describe('tensionCurve：全书张力期望曲线', () => {
  it('按章数生成曲线并推进 prev（确定性，可手算验证）', () => {
    const curve = tensionCurve([undefined, undefined, undefined, undefined])
    expect(curve).toHaveLength(4)
    expect(curve.map((c) => c.role)).toEqual(['起', '承', '转', '合'])
    // 手算：
    // i0: p=0, prev=0 → 3.0
    // i1: p=1/3 承5.0，prev=3 → 3.5 + 2.55*0.3 = 4.265
    // i2: p=2/3 转9.0，prev=4.265 → 6.3 + 3.62525*0.3 ≈ 7.387575
    // i3: p=1 合6.0，prev=7.387575 → 4.2 + 6.27943875*0.3 ≈ 6.083831625
    expect(curve[0].expected).toBeCloseTo(3.0, 9)
    expect(curve[1].expected).toBeCloseTo(4.265, 9)
    expect(curve[2].expected).toBeCloseTo(7.387575, 9)
    expect(curve[3].expected).toBeCloseTo(6.083831625, 9)
  })

  it('已有实际 target 的章节优先使用，且影响后续 prev', () => {
    const curve = tensionCurve([5, undefined, undefined])
    expect(curve[0].expected).toBe(5)
    // i1: p=0.5 转9.0，prev=5 → 6.3 + 4.25*0.3 = 7.575
    expect(curve[1].expected).toBeCloseTo(7.575, 9)
    // i2: p=1 合6.0，prev=7.575 → 4.2 + 6.43875*0.3 = 6.131625
    expect(curve[2].expected).toBeCloseTo(6.131625, 9)
  })

  it('单章曲线：progress=0，角色为起', () => {
    const curve = tensionCurve([undefined])
    expect(curve).toHaveLength(1)
    expect(curve[0].role).toBe('起')
    expect(curve[0].expected).toBeCloseTo(3.0, 9)
  })

  it('空大纲返回空数组', () => {
    expect(tensionCurve([])).toEqual([])
  })

  it('自定义 beatProfile 透传生效', () => {
    const curve = tensionCurve([undefined, undefined], [0.1, 0.2, 0.8, 0.4])
    expect(curve[0].expected).toBeCloseTo(1.0, 9) // 起 0.1×10，下限 clamp
    expect(curve[0].role).toBe('起')
    // i1: p=1（2 章曲线上末章）→ 合段 4.0，prev=1 → 2.8 + 0.85*0.3 = 3.055
    expect(curve[1].role).toBe('合')
    expect(curve[1].expected).toBeCloseTo(3.055, 9)
  })
})

describe('diffLines：LCS 行级差异（v2.3 对比初稿）', () => {
  it('完全相同的文本全部为 same', () => {
    const t = '第一行\n第二行\n第三行'
    const rows = diffLines(t, t)
    expect(rows.every((r) => r.type === 'same')).toBe(true)
    expect(rows.map((r) => r.text)).toEqual(['第一行', '第二行', '第三行'])
  })

  it('新增行标记为 add，保留行标记为 same', () => {
    const rows = diffLines('第一行\n第三行', '第一行\n新增第二行\n第三行')
    expect(rows).toEqual([
      { type: 'same', text: '第一行' },
      { type: 'add', text: '新增第二行' },
      { type: 'same', text: '第三行' }
    ])
  })

  it('删除行标记为 del，del 就近排在同位置 add 之前', () => {
    const rows = diffLines('开头\n旧结尾', '开头\n新结尾')
    expect(rows).toEqual([
      { type: 'same', text: '开头' },
      { type: 'del', text: '旧结尾' },
      { type: 'add', text: '新结尾' }
    ])
  })

  it('纯新增与纯删除', () => {
    expect(diffLines('', '全新内容')).toEqual([{ type: 'add', text: '全新内容' }])
    expect(diffLines('旧内容', '')).toEqual([{ type: 'del', text: '旧内容' }])
    expect(diffLines('', '')).toEqual([])
  })

  it('空行参与差异且不丢失', () => {
    const rows = diffLines('段一\n\n段二', '段一\n\n\n段二')
    expect(rows.filter((r) => r.type === 'add' && r.text === '')).toHaveLength(1)
    expect(rows.filter((r) => r.type === 'same')).toHaveLength(3)
  })

  it('中间插入多行：same 行保持顺序，被替换行标记 del', () => {
    const rows = diffLines('A\nB\nC', 'A\nX\nY\nC')
    // LCS = A,C（长度 2）；B 在新文本中不存在 → del，X/Y 为 add
    expect(rows.map((r) => `${r.type}:${r.text}`)).toEqual([
      'same:A',
      'del:B',
      'add:X',
      'add:Y',
      'same:C'
    ])
    expect(rows.filter((r) => r.type === 'del')).toHaveLength(1)
    expect(rows.filter((r) => r.type === 'add')).toHaveLength(2)
    expect(rows.filter((r) => r.type === 'same')).toHaveLength(2)
  })

  it('超大文本（>4000 行）退化为线性标记，不抛错不卡死', () => {
    const old = Array.from({ length: 4001 }, (_, i) => `旧${i}`).join('\n')
    const rows = diffLines(old, '新的一行')
    expect(rows.filter((r) => r.type === 'del')).toHaveLength(4001)
    expect(rows.filter((r) => r.type === 'add')).toHaveLength(1)
  })
})
