/**
 * v2.6 共享世界观前端纯函数（与 Rust prompt.rs world_inject_block 同规则）
 * 独立成文件便于 vitest 覆盖；WorldView 与设定库徽标共用
 */
import type { SettingCard, WorldEntry, WorldEntryType, WorldRef } from './types'

/** 共享世界观条目类型枚举（对齐知识库） */
export const WORLD_ENTRY_TYPES: WorldEntryType[] = ['character', 'faction', 'location', 'rule', 'misc']

export function isValidWorldEntryType(t: string): t is WorldEntryType {
  return (WORLD_ENTRY_TYPES as string[]).includes(t)
}

/** 别称输入解析：顿号/逗号/分号/空白分隔 */
export function parseAliases(input: string): string[] {
  return input
    .split(/[、,，;；\s]+/)
    .map((s) => s.trim())
    .filter(Boolean)
}

/** 书设定的名字集合（标题 + 别称），同名共享条目由本书覆盖 */
function ownedNames(cards: SettingCard[]): Set<string> {
  const set = new Set<string>()
  for (const c of cards) {
    if (c.title.trim()) set.add(c.title.trim())
    for (const a of c.aliases) if (a.trim()) set.add(a.trim())
  }
  return set
}

/**
 * 共享条目过滤：剔除书侧排除项、本书同名覆盖项与空标题项。
 * 与 Rust 侧注入逻辑一致：引用只读，本书设定同名优先。
 */
export function filterSharedEntries(
  entries: WorldEntry[],
  ref: WorldRef | undefined,
  bookCards: SettingCard[]
): WorldEntry[] {
  const owned = ownedNames(bookCards)
  const excluded = new Set(ref?.excluded ?? [])
  return entries.filter(
    (e) =>
      e.title.trim().length > 0 &&
      !excluded.has(e.id) &&
      !owned.has(e.title.trim()) &&
      !e.aliases.some((a) => a.trim() && owned.has(a.trim()))
  )
}

/** 条目类型显示名 */
export function entryTypeLabel(t: WorldEntryType): string {
  switch (t) {
    case 'character':
      return '角色'
    case 'faction':
      return '势力'
    case 'location':
      return '地点'
    case 'rule':
      return '规则'
    default:
      return '杂项'
  }
}

/** 世界观库名唯一化：重名时追加「 (n)」 */
export function uniqueWorldName(base: string, existing: string[]): string {
  if (!existing.includes(base)) return base
  let n = 2
  while (existing.includes(`${base} (${n})`)) n++
  return `${base} (${n})`
}
