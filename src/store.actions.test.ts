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
let saveStory: ReturnType<typeof vi.fn>

beforeAll(async () => {
  saveStory = vi.fn().mockResolvedValue(undefined)
  // store 模块加载即读取 localStorage / 运行时调用 window.api，node 环境下先补桩
  ;(globalThis as unknown as { localStorage: unknown }).localStorage = {
    getItem: () => null,
    setItem: () => {},
    removeItem: () => {}
  }
  ;(globalThis as unknown as { window: unknown }).window = {
    api: { saveStory },
    setTimeout: globalThis.setTimeout,
    clearTimeout: globalThis.clearTimeout
  }
  ;({ useStore } = await import('./store'))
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
