import { describe, expect, it } from 'vitest'
import { buildTimeline, layoutRelationGraph } from './storymap'
import type { CharacterRelation } from './types'

/* ---------- buildTimeline ---------- */

const story = {
  volumes: [
    {
      id: 'v1',
      title: '第一卷',
      outline: '卷一大纲',
      chapters: [
        { id: 'c1', title: '第一章', wordCount: 100, summary: '开篇', hook: '悬念' },
        { id: 'c2', title: '第二章', wordCount: 200 }
      ]
    },
    {
      id: 'v2',
      title: '第二卷',
      chapters: [{ id: 'c3', title: '第三章', wordCount: 300 }]
    }
  ],
  outline: [
    { id: 'o2', title: '第二章', summary: '大纲里的第二章概要', chapterId: 'c2', tensionTarget: 7 }
  ],
  foreshadows: [
    {
      id: 'f1',
      title: '青铜钥匙',
      desc: '',
      keywords: [],
      plantChapter: 1,
      status: 'planted',
      dueChapter: 3,
      auto: false
    },
    {
      id: 'f2',
      title: '旧伤',
      desc: '',
      keywords: [],
      plantChapter: 2,
      status: 'resolved',
      dueChapter: 2,
      resolvedChapter: 2,
      auto: false
    }
  ],
  characterStates: [
    { name: '林惊尘', aliases: [], location: '', condition: '', possessions: [], emotion: '', updatedChapter: 2 },
    { name: '苏晚', aliases: [], location: '', condition: '', possessions: [], emotion: '', updatedChapter: 1 }
  ]
}

describe('buildTimeline：卷章摊平与事件标记', () => {
  it('跨卷章号连续、字数合计正确', () => {
    const t = buildTimeline(story as never)
    expect(t.totalChapters).toBe(3)
    expect(t.totalWords).toBe(600)
    expect(t.volumes.map((v) => v.chapters.map((c) => c.order))).toEqual([[1, 2], [3]])
    expect(t.volumes[0].outline).toBe('卷一大纲')
    expect(t.volumes[1].outline).toBe('')
  })

  it('概要优先取章摘要，缺失时回落同名大纲项', () => {
    const t = buildTimeline(story as never)
    expect(t.volumes[0].chapters[0].summary).toBe('开篇')
    expect(t.volumes[0].chapters[1].summary).toBe('大纲里的第二章概要')
    expect(t.volumes[0].chapters[1].tensionTarget).toBe(7)
  })

  it('伏笔埋设/到期/回收落在正确章节，已回收不再标记到期', () => {
    const t = buildTimeline(story as never)
    const c1 = t.volumes[0].chapters[0]
    const c2 = t.volumes[0].chapters[1]
    const c3 = t.volumes[1].chapters[0]
    expect(c1.marks).toEqual([{ id: 'f1', title: '青铜钥匙', status: 'planted' }])
    expect(c2.marks).toEqual([{ id: 'f2', title: '旧伤', status: 'resolved' }])
    expect(c3.marks).toEqual([{ id: 'f1', title: '青铜钥匙', status: 'due' }])
  })

  it('人物状态按最后更新章挂到对应时间点', () => {
    const t = buildTimeline(story as never)
    expect(t.volumes[0].chapters[0].characters).toEqual(['苏晚'])
    expect(t.volumes[0].chapters[1].characters).toEqual(['林惊尘'])
    expect(t.volumes[1].chapters[0].characters).toEqual([])
  })

  it('空书返回空时间线', () => {
    expect(buildTimeline({ volumes: [] } as never)).toEqual({
      volumes: [],
      totalChapters: 0,
      totalWords: 0
    })
  })
})

/* ---------- layoutRelationGraph ---------- */

const rel = (id: string, from: string, to: string, kind = '盟友'): CharacterRelation => ({
  id,
  from,
  to,
  kind,
  note: '',
  createdAt: ''
})

describe('layoutRelationGraph：环形布局', () => {
  it('节点 = 状态表姓名 + 关系两端，去空白去重保序', () => {
    const g = layoutRelationGraph(['林惊尘', '苏晚', '  '], [rel('r1', '苏晚', '王铁匠')], 600, 400)
    expect(g.nodes.map((n) => n.name)).toEqual(['林惊尘', '苏晚', '王铁匠'])
  })

  it('多节点均匀落在以画布中心为圆心的圆上', () => {
    const g = layoutRelationGraph(['A', 'B', 'C', 'D'], [], 600, 400)
    const radius = Math.min(600, 400) / 2 - 56
    for (const n of g.nodes) {
      const d = Math.hypot(n.x - 300, n.y - 200)
      expect(d).toBeCloseTo(radius, 6)
    }
  })

  it('单节点居中；自环边被丢弃', () => {
    const g = layoutRelationGraph(['A'], [rel('r1', 'A', 'A')], 600, 400)
    expect(g.nodes).toEqual([{ name: 'A', x: 300, y: 200 }])
    expect(g.edges).toEqual([])
  })

  it('边按姓名解析并保留关系类型与备注', () => {
    const g = layoutRelationGraph([], [rel('r1', 'A', 'B', '师徒')], 600, 400)
    expect(g.edges).toEqual([{ id: 'r1', from: 'A', to: 'B', kind: '师徒', note: '' }])
  })

  it('极小画布仍有可读的最小半径', () => {
    const g = layoutRelationGraph(['A', 'B'], [], 60, 60)
    const d = Math.hypot(g.nodes[0].x - 30, g.nodes[0].y - 30)
    expect(d).toBeGreaterThanOrEqual(24)
  })
})
