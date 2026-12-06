import { describe, expect, it } from 'vitest'
import {
  entryTypeLabel,
  filterSharedEntries,
  isValidWorldEntryType,
  parseAliases,
  uniqueWorldName
} from './worldUtils'
import type { SettingCard, WorldEntry, WorldRef } from './types'

const entry = (id: string, title: string, aliases: string[] = []): WorldEntry => ({
  id,
  type: 'location',
  title,
  aliases,
  fields: [],
  notes: '',
  updatedAt: '2026-01-01T00:00:00Z'
})

describe('isValidWorldEntryType', () => {
  it('接受五个枚举值', () => {
    expect(isValidWorldEntryType('character')).toBe(true)
    expect(isValidWorldEntryType('faction')).toBe(true)
    expect(isValidWorldEntryType('location')).toBe(true)
    expect(isValidWorldEntryType('rule')).toBe(true)
    expect(isValidWorldEntryType('misc')).toBe(true)
  })
  it('拒绝非法类型', () => {
    expect(isValidWorldEntryType('monster')).toBe(false)
    expect(isValidWorldEntryType('')).toBe(false)
  })
})

describe('parseAliases', () => {
  it('支持顿号/逗号/分号/空白混合分隔', () => {
    expect(parseAliases('安城、临安, 西城;东山\n古称')).toEqual(['安城', '临安', '西城', '东山', '古称'])
  })
  it('去重空项', () => {
    expect(parseAliases('  、，a  ')).toEqual(['a'])
    expect(parseAliases('')).toEqual([])
  })
})

describe('filterSharedEntries', () => {
  const cards: SettingCard[] = [
    {
      id: 'c1',
      kind: 'world',
      title: '临安城',
      aliases: ['安城'],
      fields: [],
      updatedAt: ''
    }
  ]
  const ref: WorldRef = { worldId: 'w_1', excluded: ['we_2'] }

  it('剔除书侧排除项', () => {
    const out = filterSharedEntries([entry('we_1', '青州'), entry('we_2', '幽州')], ref, [])
    expect(out.map((e) => e.title)).toEqual(['青州'])
  })
  it('本书同名（标题或别称）覆盖共享条目', () => {
    const out = filterSharedEntries(
      [entry('we_1', '临安城'), entry('we_3', '别处', ['安城']), entry('we_4', '青州')],
      undefined,
      cards
    )
    expect(out.map((e) => e.title)).toEqual(['青州'])
  })
  it('剔除空标题', () => {
    expect(filterSharedEntries([entry('we_5', '  ')], undefined, [])).toEqual([])
  })
  it('ref 缺省时全部保留（除同名覆盖）', () => {
    expect(filterSharedEntries([entry('we_1', '青州')], undefined, []).length).toBe(1)
  })
})

describe('entryTypeLabel', () => {
  it('类型显示名映射', () => {
    expect(entryTypeLabel('character')).toBe('角色')
    expect(entryTypeLabel('rule')).toBe('规则')
    expect(entryTypeLabel('misc')).toBe('杂项')
  })
})

describe('uniqueWorldName', () => {
  it('不重名保持原名', () => {
    expect(uniqueWorldName('东陆', ['西海'])).toBe('东陆')
  })
  it('重名追加序号', () => {
    expect(uniqueWorldName('东陆', ['东陆'])).toBe('东陆 (2)')
    expect(uniqueWorldName('东陆', ['东陆', '东陆 (2)'])).toBe('东陆 (3)')
  })
})

/* ---------- QA 补充边界 ---------- */
describe('QA: filterSharedEntries 边界', () => {
  it('共享条目带首尾空白的标题/别称也参与同名覆盖比对（与 Rust 侧 trim 一致）', () => {
    const cards: SettingCard[] = [
      { id: 'c1', kind: 'world', title: '临安城', aliases: [], fields: [], updatedAt: '' }
    ]
    const out = filterSharedEntries(
      [entry('we_1', '  临安城  '), entry('we_2', '别处', [' 临安城 '])],
      undefined,
      cards
    )
    expect(out).toEqual([])
  })
  it('excluded 列表含不存在/重复 id 时不影响其余条目', () => {
    const ref: WorldRef = { worldId: 'w_1', excluded: ['we_ghost', 'we_1', 'we_1'] }
    const out = filterSharedEntries([entry('we_1', '甲'), entry('we_2', '乙')], ref, [])
    expect(out.map((e) => e.title)).toEqual(['乙'])
  })
})

describe('QA: parseAliases 边界', () => {
  it('全角空格与 tab 分隔', () => {
    expect(parseAliases('甲\u3000乙\t丙')).toEqual(['甲', '乙', '丙'])
  })
  it('仅分隔符返回空数组', () => {
    expect(parseAliases('、、，; ')).toEqual([])
  })
})
