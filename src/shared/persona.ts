import type { StyleCard } from './types'

/** 单个角色人设（用于把多行人物档案拆成一张张独立人设卡） */
export interface PersonaDraft {
  name: string
  sheet: string
}

/** 去掉行首的列表符号（- / * / 1. / 1、 等） */
const stripListMark = (line: string) => line.replace(/^(?:[-*•]|\d+[.、])\s*/, '').trim()

/** 表头行（姓名｜身份/阵营｜…）不当作角色 */
const isHeaderLine = (line: string) => /^(?:姓名|人物|角色)\s*[｜|]/.test(line)

/**
 * 把人物档案拆成「每个角色一张卡」。
 * 约定每行一个角色：姓名｜身份/阵营｜核心目标｜性格｜人物关系｜成长弧光。
 */
export function splitPersonaSheet(text: string, fallbackName = '未命名人设'): PersonaDraft[] {
  const rows = text
    .split(/\r?\n/)
    .map(stripListMark)
    .filter((line) => line && !isHeaderLine(line))
  return rows.map((line, i) => {
    const sep = line.search(/[｜|:：]/)
    let name = sep > 0 ? line.slice(0, sep).trim() : ''
    name = name.replace(/^[「『\[【]+|[」』\]】]+$/g, '').trim()
    if (!name) {
      name = line.length > 12 ? `${line.slice(0, 12)}…` : line
    }
    return { name: name || `${fallbackName} ${i + 1}`, sheet: line }
  })
}

/** 构造一张独立人设卡（kind = persona） */
export function buildPersonaCard(name: string, sheet: string): StyleCard {
  const now = new Date().toISOString()
  return {
    id: '',
    name,
    createdAt: now,
    updatedAt: now,
    kind: 'persona',
    source: { chars: sheet.length, batches: 0 },
    structure: '',
    hooks: '',
    characters: '',
    prose: '',
    samples: [],
    plot: '',
    characterSheet: sheet,
    worldSetting: '',
    outline: ''
  }
}
