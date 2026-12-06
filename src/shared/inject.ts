import type { InjectCard, KnowledgeItem, SettingCard } from './types'

/**
 * 上下文注入引擎 v2（M3 设定卡 + 知识库）
 * 策略：故事宪法常驻 + 设定卡标题/别称关键词匹配 + alwaysInject 常驻卡
 *      + 知识条目标题/别称匹配拉取 + pinned 常驻知识
 * 预算：注入文本总长度有硬上限，按顺序装填，装不下则截断
 */

/** 从正文片段中挑出命中的设定卡（标题或别称出现即命中） */
export function matchCards(text: string, cards: SettingCard[]): InjectCard[] {
  return cards
    .filter((c) => {
      if (c.alwaysInject) return true
      const keys = [c.title, ...c.aliases].filter((k) => k && k.length >= 2)
      return keys.some((k) => text.includes(k))
    })
    .map(({ kind, title, aliases, fields, notes }) => ({ kind, title, aliases, fields, notes }))
}

/** 从正文片段中挑出要拉取的知识条目（标题/别称命中，或 pinned 常驻） */
export function matchKnowledge(text: string, items: KnowledgeItem[]): { title: string; content: string }[] {
  return items
    .filter((k) => {
      if (k.pinned) return true
      const keys = [k.title, ...k.aliases].filter((x) => x && x.length >= 2)
      return keys.some((x) => text.includes(x))
    })
    .map(({ title, content }) => ({ title, content }))
}

const KIND_LABEL: Record<string, string> = { character: '角色', world: '世界观', plot: '大纲' }

/** 把宪法 + 命中卡 + 知识组装成注入文本（budget 为总字符预算） */
export function buildInjection(
  constitution: string,
  cards: InjectCard[],
  knowledge: { title: string; content: string }[] = [],
  budget = 2000
): string {
  const parts: string[] = []
  if (constitution.trim()) parts.push(`【故事宪法（必须严格遵守）】\n${constitution.trim()}`)
  for (const c of cards) {
    const body = c.fields
      .filter((f) => f.value.trim())
      .map((f) => `${f.label}：${f.value.trim()}`)
      .join('；')
    const alias = c.aliases.length ? `（又称 ${c.aliases.join('、')}）` : ''
    const notes = c.notes?.trim() ? `\n补充：${c.notes.trim()}` : ''
    parts.push(`【${KIND_LABEL[c.kind] ?? '设定'}·${c.title}】${alias}\n${body}${notes}`)
  }
  for (const k of knowledge) {
    parts.push(`【资料·${k.title}】\n${k.content.trim()}`)
  }
  let out = ''
  for (const p of parts) {
    if (out && out.length + p.length > budget) break
    out += (out ? '\n\n' : '') + p
  }
  return out
}
