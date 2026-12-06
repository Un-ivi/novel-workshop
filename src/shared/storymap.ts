/**
 * v4.1 故事地图纯函数：
 * - buildTimeline：把整本书摊平成「卷 → 章」时间线（章概要、伏笔埋设/到期/回收、
 *   人物状态更新点），供时间线视图渲染；数据全部来自 story.json，不读正文。
 * - layoutRelationGraph：人物关系图的环形布局（纯计算，可单测），
 *   节点 = 人物状态表 + 关系边两端去重，边 = 手动维护的人物关系。
 */
import type { CharacterRelation, Story } from './types'

/* ---------- 时间线 ---------- */

export type TimelineMarkStatus = 'planted' | 'due' | 'resolved'

export interface TimelineMark {
  id: string
  title: string
  status: TimelineMarkStatus
}

export interface TimelineChapter {
  /** 全书连续章号（1 起） */
  order: number
  chapterId: string
  title: string
  /** 章概要：优先 ChapterMeta.summary，回落同名大纲项 summary */
  summary: string
  wordCount: number
  hook?: string
  tensionTarget?: number
  /* 本章发生的事件（伏笔/人物状态更新），供时间线标记 */
  marks: TimelineMark[]
  characters: string[]
}

export interface TimelineVolume {
  id: string
  title: string
  outline: string
  chapters: TimelineChapter[]
}

export interface TimelineData {
  volumes: TimelineVolume[]
  totalChapters: number
  totalWords: number
}

type TimelineStory = Pick<Story, 'volumes'> &
  Partial<Pick<Story, 'outline' | 'foreshadows' | 'characterStates'>>

/** 把一本书摊平成时间线（按卷序、章序；全书章号连续） */
export function buildTimeline(story: TimelineStory): TimelineData {
  const outline = story.outline ?? []
  const foreshadows = story.foreshadows ?? []
  const states = story.characterStates ?? []
  let order = 0
  let totalWords = 0

  const volumes: TimelineVolume[] = (story.volumes ?? []).map((volume) => ({
    id: volume.id,
    title: volume.title,
    outline: volume.outline ?? '',
    chapters: (volume.chapters ?? []).map((chapter) => {
      order += 1
      totalWords += chapter.wordCount ?? 0
      const outlineItem = outline.find((o) => o.chapterId === chapter.id)
      const marks: TimelineMark[] = []
      for (const f of foreshadows) {
        const resolvedHere = f.resolvedChapter === order
        // 同章埋设并回收只展示「回收」，否则会同时冒出两个相反标记
        if (f.plantChapter === order && !resolvedHere) {
          marks.push({ id: f.id, title: f.title, status: 'planted' })
        }
        if (f.dueChapter === order && f.status !== 'resolved') {
          marks.push({ id: f.id, title: f.title, status: 'due' })
        }
        if (resolvedHere) marks.push({ id: f.id, title: f.title, status: 'resolved' })
      }
      return {
        order,
        chapterId: chapter.id,
        title: chapter.title,
        summary: (chapter.summary ?? '').trim() || (outlineItem?.summary ?? '').trim(),
        wordCount: chapter.wordCount ?? 0,
        hook: chapter.hook,
        tensionTarget: chapter.tensionTarget ?? outlineItem?.tensionTarget,
        marks,
        characters: states.filter((s) => s.updatedChapter === order).map((s) => s.name)
      }
    })
  }))

  return { volumes, totalChapters: order, totalWords }
}

/* ---------- 人物关系图 ---------- */

export interface GraphNode {
  name: string
  x: number
  y: number
}

export interface GraphEdge {
  id: string
  from: string
  to: string
  kind: string
  note: string
}

export interface RelationGraph {
  nodes: GraphNode[]
  edges: GraphEdge[]
}

/**
 * 环形布局：节点均匀分布在内切圆上（12 点方向起，顺时针）。
 * 节点来源 = 状态表姓名 + 关系边两端，去空白去重（保序）；
 * 端点相同/为空的关系边直接丢弃。
 */
export function layoutRelationGraph(
  names: string[],
  relations: CharacterRelation[],
  width: number,
  height: number
): RelationGraph {
  const ordered: string[] = []
  const seen = new Set<string>()
  const push = (raw: string) => {
    const name = raw.trim()
    if (!name || seen.has(name)) return
    seen.add(name)
    ordered.push(name)
  }
  names.forEach(push)
  relations.forEach((r) => {
    push(r.from)
    push(r.to)
  })

  const cx = width / 2
  const cy = height / 2
  // 圆半径 = 短边的一半去掉标签留白；节点很多时仍保持一个可读的最小半径
  const radius = Math.max(24, Math.min(width, height) / 2 - 56)
  const count = ordered.length
  const nodes: GraphNode[] = ordered.map((name, i) => {
    if (count === 1) return { name, x: cx, y: cy }
    const angle = -Math.PI / 2 + (i * Math.PI * 2) / count
    return { name, x: cx + Math.cos(angle) * radius, y: cy + Math.sin(angle) * radius }
  })

  const edges: GraphEdge[] = relations
    .filter((r) => r.from.trim() !== r.to.trim() && seen.has(r.from.trim()) && seen.has(r.to.trim()))
    .map((r) => ({
      id: r.id,
      from: r.from.trim(),
      to: r.to.trim(),
      kind: r.kind || '其他',
      note: r.note ?? ''
    }))

  return { nodes, edges }
}
