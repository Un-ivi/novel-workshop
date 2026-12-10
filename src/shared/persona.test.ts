import { describe, expect, it } from 'vitest'
import { splitPersonaSheet } from './persona'

describe('splitPersonaSheet（每个角色一张卡）', () => {
  it('按行拆分并取姓名', () => {
    const text = [
      '孟奇｜主角/正义阵营｜寻找真相｜机智勇敢｜与师兄关系密切｜成为一代宗师',
      '安国邪｜反派/邪恶阵营｜颠覆武林｜狡猾阴险｜与主角对立｜野心膨胀'
    ].join('\n')
    const list = splitPersonaSheet(text)
    expect(list).toHaveLength(2)
    expect(list[0].name).toBe('孟奇')
    expect(list[1].name).toBe('安国邪')
    expect(list[0].sheet).toContain('主角/正义阵营')
  })

  it('跳过表头与空行，兼容列表符号和冒号', () => {
    const text = '姓名｜身份/阵营｜核心目标\n\n- 江芷微：配角，行侠仗义\n2. 齐正言|配角|坚守正义'
    const list = splitPersonaSheet(text)
    expect(list.map((p) => p.name)).toEqual(['江芷微', '齐正言'])
  })

  it('单行也可以拆出一张卡', () => {
    const list = splitPersonaSheet('隐忍复仇的落难贵女｜主角｜重振家族')
    expect(list).toHaveLength(1)
    expect(list[0].name).toBe('隐忍复仇的落难贵女')
  })
})
