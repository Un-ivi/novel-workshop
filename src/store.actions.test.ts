import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

// store 模块加载会注册 Tauri 事件监听；node 环境无 __TAURI_INTERNALS__，先整体 mock
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => undefined) }))
vi.mock('@tauri-apps/plugin-dialog', () => ({
  save: vi.fn(async () => null),
  open: vi.fn(async () => null)
}))

/**
 * v4.0.1（R-08）：store 关键动作回归——故事圣经 / 全书大纲 / 本卷大纲编辑。
 * 这些动作直接落盘 story.json，此前只有纯函数测试，缺少 store 层覆盖。
 */
let useStore: typeof import('./store')['useStore']
let pendingOutlineItems: typeof import('./store')['pendingOutlineItems']
let saveStory: ReturnType<typeof vi.fn>
let loadChapter: ReturnType<typeof vi.fn>
let saveChapter: ReturnType<typeof vi.fn>
let restoreChapterBackup: ReturnType<typeof vi.fn>
let listCharacterRelations: ReturnType<typeof vi.fn>
let saveCharacterRelation: ReturnType<typeof vi.fn>
let deleteCharacterRelation: ReturnType<typeof vi.fn>
let saveRevision: ReturnType<typeof vi.fn>
let runRevision: ReturnType<typeof vi.fn>

beforeAll(async () => {
  saveStory = vi.fn().mockResolvedValue(undefined)
  loadChapter = vi.fn(async () => '磁盘正文')
  saveChapter = vi.fn(async () => ({ wordCount: 4, savedAt: '2026-12-07T00:00:00.000Z' }))
  restoreChapterBackup = vi.fn(async () => '恢复后的正文')
  listCharacterRelations = vi.fn(async () => [])
  saveCharacterRelation = vi.fn(async () => [])
  deleteCharacterRelation = vi.fn(async () => [])
  saveRevision = vi.fn(async (_bookId: string, plan: { id: string }) => ({ ...plan, id: 'rev_test' }))
  runRevision = vi.fn(async () => undefined)
  // store 模块加载即读取 localStorage / 运行时调用 window.api，node 环境下先补桩
  ;(globalThis as unknown as { localStorage: unknown }).localStorage = {
    getItem: () => null,
    setItem: () => {},
    removeItem: () => {}
  }
  ;(globalThis as unknown as { window: unknown }).window = {
    api: {
      saveStory,
      loadChapter,
      saveChapter,
      restoreChapterBackup,
      listCharacterRelations,
      saveCharacterRelation,
      deleteCharacterRelation,
      saveRevision,
      runRevision,
      revisionAbort: vi.fn(async () => undefined)
    },
    setTimeout: globalThis.setTimeout,
    clearTimeout: globalThis.clearTimeout
  }
  ;({ useStore, pendingOutlineItems } = await import('./store'))
})

const baseStory = () => ({
  id: 'book-1',
  title: '测试书',
  bible: {
    logline: '一句话',
    theme: '',
    tone: '',
    protagonistArc: '',
    worldRules: '',
    mainConflict: '',
    taboo: '',
    notes: ''
  },
  bookOutline: '旧全书大纲',
  volumes: [
    { id: 'v1', title: '第一卷', chapters: [], outline: '旧卷纲一' },
    { id: 'v2', title: '第二卷', chapters: [], outline: '旧卷纲二' }
  ]
})

beforeEach(() => {
  saveStory.mockClear()
  useStore.setState({ story: baseStory() as never })
})

describe('store 故事圣经 / 三级大纲动作', () => {
  it('setBible 合并补丁并落盘', async () => {
    await useStore.getState().setBible({ theme: '成长与守护', tone: '冷峻' })
    expect(saveStory).toHaveBeenCalledTimes(1)
    const saved = saveStory.mock.calls[0][1] as { bible: { theme: string; tone: string; logline: string } }
    expect(saved.bible.theme).toBe('成长与守护')
    expect(saved.bible.tone).toBe('冷峻')
    expect(saved.bible.logline).toBe('一句话')
    expect(useStore.getState().story?.bible?.theme).toBe('成长与守护')
  })

  it('setBookOutline 更新全书大纲并落盘', async () => {
    await useStore.getState().setBookOutline('新的全书大纲')
    expect(saveStory).toHaveBeenCalledTimes(1)
    expect((useStore.getState().story as { bookOutline: string }).bookOutline).toBe('新的全书大纲')
  })

  it('setBookOutline 内容未变时不落盘', async () => {
    await useStore.getState().setBookOutline('旧全书大纲')
    expect(saveStory).not.toHaveBeenCalled()
  })

  it('setVolumeOutline 只更新目标卷并落盘', async () => {
    await useStore.getState().setVolumeOutline('v2', '第二卷新大纲')
    expect(saveStory).toHaveBeenCalledTimes(1)
    const story = useStore.getState().story as { volumes: { id: string; outline: string }[] }
    expect(story.volumes.find((v) => v.id === 'v2')?.outline).toBe('第二卷新大纲')
    expect(story.volumes.find((v) => v.id === 'v1')?.outline).toBe('旧卷纲一')
  })

  it('setVolumeOutline 卷不存在时不落盘', async () => {
    await useStore.getState().setVolumeOutline('missing', '内容')
    expect(saveStory).not.toHaveBeenCalled()
  })
})

/* ---------- v4.2：问题 → 行动 ---------- */

describe('store 问题转改稿', () => {
  it('createRevisionFromChapters 按章节 id 建待确认计划并去重', async () => {
    saveRevision.mockClear()
    useStore.setState({ story: chapterStory() as never, revisionPlans: [], activeRevisionId: null })
    const id = await useStore.getState().createRevisionFromChapters(
      ['c2', 'missing', 'c2'],
      '处理审计问题',
      { c2: '统一设定' }
    )
    expect(id).toBe('rev_test')
    expect(saveRevision).toHaveBeenCalledTimes(1)
    const plan = useStore.getState().revisionPlans[0]
    expect(plan.items).toHaveLength(1)
    expect(plan.items[0]).toMatchObject({
      chapterId: 'c2',
      chapterIdx: 2,
      title: '第二章',
      notes: '统一设定',
      state: 'planned'
    })
  })

  it('无有效章节时不创建计划', async () => {
    saveRevision.mockClear()
    useStore.setState({ story: chapterStory() as never, revisionPlans: [] })
    const id = await useStore.getState().createRevisionFromChapters(['missing'], '指令', {})
    expect(id).toBeNull()
    expect(saveRevision).not.toHaveBeenCalled()
  })

  it('dismissLintFinding 本会话内去重', () => {
    useStore.setState({ dismissedLint: [] })
    useStore.getState().dismissLintFinding('rule#1')
    useStore.getState().dismissLintFinding('rule#1')
    expect(useStore.getState().dismissedLint).toEqual(['rule#1'])
  })
})

/* ---------- v4.1：写作关键链路 + 人物关系 ---------- */

const chapterStory = () => ({
  ...baseStory(),
  volumes: [
    {
      id: 'v1',
      title: '第一卷',
      outline: '',
      chapters: [
        { id: 'c1', title: '第一章', wordCount: 0 },
        { id: 'c2', title: '第二章', wordCount: 0 }
      ]
    }
  ]
})

describe('store 写作关键链路', () => {
  beforeEach(() => {
    saveStory.mockClear()
    loadChapter.mockClear()
    saveChapter.mockClear()
    restoreChapterBackup.mockClear()
    saveChapter.mockResolvedValue({ wordCount: 4, savedAt: '2026-12-07T00:00:00.000Z' })
    useStore.setState({
      story: chapterStory() as never,
      chapterId: 'c1',
      chapterTitle: '第一章',
      titleDraft: '第一章',
      content: '磁盘正文',
      savedContent: '磁盘正文',
      historyChapterId: null
    })
  })

  it('selectChapter 载入目标章正文并同步标题', async () => {
    await useStore.getState().selectChapter('c2')
    expect(loadChapter).toHaveBeenCalledWith('book-1', 'c2')
    const st = useStore.getState()
    expect(st.chapterId).toBe('c2')
    expect(st.chapterTitle).toBe('第二章')
    expect(st.content).toBe('磁盘正文')
    expect(st.savedContent).toBe('磁盘正文')
  })

  it('setContent 后 persist 落盘并回写字数与已保存内容', async () => {
    useStore.getState().setContent('新的正文内容')
    await useStore.getState().persist()
    expect(saveChapter).toHaveBeenCalledWith('book-1', 'c1', '新的正文内容')
    const st = useStore.getState()
    expect(st.savedContent).toBe('新的正文内容')
    const chapter = st.story?.volumes[0].chapters.find((c) => c.id === 'c1')
    expect(chapter?.wordCount).toBe(4)
  })

  it('persist 在内容未变时不调用保存', async () => {
    await useStore.getState().persist()
    expect(saveChapter).not.toHaveBeenCalled()
  })

  it('openHistory / closeHistory 控制历史面板章节', () => {
    useStore.getState().openHistory('c1')
    expect(useStore.getState().historyChapterId).toBe('c1')
    useStore.getState().closeHistory()
    expect(useStore.getState().historyChapterId).toBeNull()
  })

  it('restoreChapterVersion 先落盘脏缓冲再恢复，并同步正文与字数', async () => {
    useStore.getState().setContent('未保存的修改')
    const ok = await useStore.getState().restoreChapterVersion('c1', 'backup-1.md')
    expect(ok).toBe(true)
    // 恢复前把脏缓冲落盘（捕获用户最新内容）
    expect(saveChapter).toHaveBeenCalledWith('book-1', 'c1', '未保存的修改')
    expect(restoreChapterBackup).toHaveBeenCalledWith('book-1', 1, 'backup-1.md')
    const st = useStore.getState()
    expect(st.content).toBe('恢复后的正文')
    expect(st.savedContent).toBe('恢复后的正文')
  })

  it('restoreChapterVersion 章节不存在时直接返回 false', async () => {
    const ok = await useStore.getState().restoreChapterVersion('missing', 'backup-1.md')
    expect(ok).toBe(false)
    expect(restoreChapterBackup).not.toHaveBeenCalled()
  })
})

describe('store 人物关系（v4.1）', () => {
  beforeEach(() => {
    listCharacterRelations.mockReset()
    saveCharacterRelation.mockReset()
    deleteCharacterRelation.mockReset()
    useStore.setState({ story: chapterStory() as never, characterRelations: [] })
  })

  it('loadCharacterRelations 读取当前书关系，失败时置空', async () => {
    const relation = { id: 'r1', from: '甲', to: '乙', kind: '盟友', note: '', createdAt: '' }
    listCharacterRelations.mockResolvedValueOnce([relation])
    await useStore.getState().loadCharacterRelations()
    expect(listCharacterRelations).toHaveBeenCalledWith('book-1')
    expect(useStore.getState().characterRelations).toEqual([relation])

    listCharacterRelations.mockRejectedValueOnce('boom')
    useStore.setState({ characterRelations: [relation] as never })
    await useStore.getState().loadCharacterRelations()
    expect(useStore.getState().characterRelations).toEqual([])
  })

  it('saveCharacterRelation / removeCharacterRelation 用返回值刷新列表', async () => {
    const relation = { id: 'r1', from: '甲', to: '乙', kind: '敌对', note: '宿敌', createdAt: '' }
    saveCharacterRelation.mockResolvedValueOnce([relation])
    await useStore.getState().saveCharacterRelation(relation)
    expect(saveCharacterRelation).toHaveBeenCalledWith('book-1', relation)
    expect(useStore.getState().characterRelations).toEqual([relation])

    deleteCharacterRelation.mockResolvedValueOnce([])
    await useStore.getState().removeCharacterRelation('r1')
    expect(deleteCharacterRelation).toHaveBeenCalledWith('book-1', 'r1')
    expect(useStore.getState().characterRelations).toEqual([])
  })
})

/* ---------- v4.3：生成中心待生成章节口径 ---------- */

describe('pendingOutlineItems（v4.3）', () => {
  it('未建章与已建空章都算待生成，已有正文的章跳过', () => {
    const story = {
      ...chapterStory(),
      outline: [
        { id: 'o1', title: '只有大纲' },
        { id: 'o2', title: '空章', chapterId: 'c1' },
        { id: 'o3', title: '已有正文', chapterId: 'c2' }
      ],
      volumes: [
        {
          id: 'v1',
          title: '第一卷',
          chapters: [
            { id: 'c1', title: '空章', wordCount: 0 },
            { id: 'c2', title: '已有正文', wordCount: 1200 }
          ]
        }
      ]
    }
    expect(pendingOutlineItems(story as never).map((o) => o.id)).toEqual(['o1', 'o2'])
  })
})

/* ---------- v4.3：自动质检结果转改稿 ---------- */

describe('createQualityRevision（v4.3）', () => {
  it('高置信 lint 与待处理审计按章节去重进计划', async () => {
    saveRevision.mockClear()
    useStore.setState({
      story: {
        ...chapterStory(),
        audit: {
          runAt: '',
          scope: 'whole',
          issues: [
            {
              id: 'a1',
              status: 'pending',
              chapterRefs: [2],
              chapterIds: ['c2'],
              type: 'character',
              description: '主角眼睛颜色前后不一致',
              suggestion: '统一为黑色'
            }
          ]
        }
      } as never,
      revisionPlans: [],
      activeRevisionId: null,
      lintFindings: [
        { rule: 'body_state', chapterIdx: 1, evidence: ['证据'], confidence: 90 },
        { rule: 'location_jump', chapterIdx: 2, evidence: ['证据'], confidence: 50 }
      ] as never
    })
    const id = await useStore.getState().createQualityRevision()
    expect(id).toBe('rev_test')
    const plan = useStore.getState().revisionPlans[0]
    expect(plan.items.map((i) => i.chapterId).sort()).toEqual(['c1', 'c2'])
  })

  it('执行计划开启时自动批准并立即执行改稿', async () => {
    saveRevision.mockClear()
    runRevision.mockClear()
    useStore.setState({
      story: chapterStory() as never,
      config: { apiKey: 'test-key' } as never,
      revisionPlans: [],
      activeRevisionId: null,
      revisionRunning: false,
      revisionError: null,
      autoRunPlan: true,
      lintFindings: [
        { rule: 'body_state', chapterIdx: 1, evidence: ['证据'], confidence: 90 }
      ] as never
    })
    const id = await useStore.getState().createQualityRevision()
    expect(id).toBe('rev_test')
    // 自动执行前必须全部批准（runRevision 只执行 approved 条目）
    const calls = saveRevision.mock.calls
    const savedPlan = calls[calls.length - 1]?.[1] as { items: { state: string }[] }
    expect(savedPlan.items.every((i) => i.state === 'approved')).toBe(true)
    expect(runRevision).toHaveBeenCalledWith('book-1', 'rev_test')
    useStore.setState({ revisionRunning: false, autoRunPlan: false, config: null })
  })

  it('执行计划关闭时只生成待确认计划，不执行', async () => {
    saveRevision.mockClear()
    runRevision.mockClear()
    useStore.setState({
      story: chapterStory() as never,
      config: { apiKey: 'test-key' } as never,
      revisionPlans: [],
      activeRevisionId: null,
      revisionRunning: false,
      revisionError: null,
      autoRunPlan: false,
      lintFindings: [
        { rule: 'body_state', chapterIdx: 1, evidence: ['证据'], confidence: 90 }
      ] as never
    })
    const id = await useStore.getState().createQualityRevision()
    expect(id).toBe('rev_test')
    expect(useStore.getState().revisionPlans[0].items[0].state).toBe('planned')
    expect(runRevision).not.toHaveBeenCalled()
    useStore.setState({ config: null })
  })
})
