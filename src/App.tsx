import { useEffect, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { onBackButtonPress, exit } from '@tauri-apps/api/app'
import { useStore } from './store'
import NavRail from './components/NavRail'
import Home from './components/Home'
import Workspace from './components/Workspace'
import SettingLibrary from './components/SettingLibrary'
import KnowledgeView from './components/KnowledgeView'
import OutlineView from './components/OutlineView'
import StoryBibleView from './components/StoryBibleView'
import StatsView from './components/StatsView'
import SettingsView from './components/SettingsView'
import ForeshadowView from './components/ForeshadowView'
import InspirationBox from './components/InspirationBox'
import CharacterStateView from './components/CharacterStateView'
import StoryMapView from './components/StoryMapView'
import AuditView from './components/AuditView'
import BookAnalysisView from './components/BookAnalysisView'
import StyleAnalyzeView from './components/StyleAnalyzeView'
import PersonaLibraryView from './components/PersonaLibraryView'
import RefIndexView from './components/RefIndexView'
import RevisionView from './components/RevisionView'
import WorldView from './components/WorldView'
import InspireView from './components/InspireView'
import ReadView from './components/ReadView'
import GenerationCenter from './components/GenerationCenter'
import MobileTabBar from './components/MobileTabBar'
import CommandPalette from './components/CommandPalette'

export default function App() {
  const theme = useStore((s) => s.theme)
  const view = useStore((s) => s.view)
  const focusMode = useStore((s) => s.focusMode)
  const story = useStore((s) => s.story)
  const persist = useStore((s) => s.persist)
  const setFocusMode = useStore((s) => s.setFocusMode)
  /* v4.4：键盘优先——命令面板 */
  const [paletteOpen, setPaletteOpen] = useState(false)
  const paletteOpenRef = useRef(false)

  useEffect(() => {
    document.documentElement.dataset.theme = theme
  }, [theme])

  useEffect(() => {
    paletteOpenRef.current = paletteOpen
  }, [paletteOpen])

  /* v4.7.6：Android 返回键/侧滑返回——先关弹窗，再退回上一页，根页面才退出 */
  const viewHistoryRef = useRef<Array<typeof view>>([])
  const lastViewRef = useRef(view)
  const skipHistoryRef = useRef(false)

  useEffect(() => {
    if (skipHistoryRef.current) {
      // 这一步是返回键触发的回退，不再记录成新的前进历史
      skipHistoryRef.current = false
      lastViewRef.current = view
      return
    }
    if (lastViewRef.current !== view) {
      viewHistoryRef.current.push(lastViewRef.current)
      if (viewHistoryRef.current.length > 40) viewHistoryRef.current.shift()
      lastViewRef.current = view
    }
  }, [view])

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    const setup = async () => {
      try {
        const listener = await onBackButtonPress(({ canGoBack }) => {
          const st = useStore.getState()
          if (st.focusMode) {
            st.setFocusMode(false)
            return
          }
          if (paletteOpenRef.current) {
            setPaletteOpen(false)
            return
          }
          // 先让当前页面关闭自己的弹窗/抽屉，页面调用 preventDefault 即表示已处理
          const ev = new CustomEvent('nw:back', { cancelable: true })
          window.dispatchEvent(ev)
          if (ev.defaultPrevented) return
          const prev = viewHistoryRef.current.pop()
          if (prev) {
            skipHistoryRef.current = true
            st.setView(prev)
            return
          }
          if (canGoBack) {
            window.history.back()
            return
          }
          // 已在书架根页面：落盘后退出
          void (async () => {
            if (st.story) {
              await st.flushOutline().catch(() => undefined)
              await st.persist().catch(() => undefined)
            }
            await exit(0)
          })()
        })
        if (disposed) void listener.unregister()
        else unlisten = () => void listener.unregister()
      } catch {
        /* 非 Android 平台不支持返回键监听 */
      }
    }
    void setup()
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [])

  // 手机端「更多」抽屉通过自定义事件打开命令面板（键盘快捷键在触屏上不可用）
  useEffect(() => {
    const open = () => setPaletteOpen(true)
    window.addEventListener('nw:open-palette', open)
    return () => window.removeEventListener('nw:open-palette', open)
  }, [])

  // v4.4：退出应用时先落盘；开启 WebDAV 自动同步则再同步一次（最多等 15 秒）
  useEffect(() => {
    let unlisten: (() => void) | undefined
    let closing = false
    const setup = async () => {
      const win = getCurrentWindow()
      unlisten = await win.onCloseRequested(async (event) => {
        if (closing) return
        // 必须先同步调用 preventDefault，异步检查完再放行
        event.preventDefault()
        closing = true
        try {
          const st = useStore.getState()
          if (st.story) {
            await st.flushOutline()
            await st.persist()
          }
          const wd = await window.api.webdavConfigGet().catch(() => null)
          const s2 = useStore.getState()
          if (wd?.enabled && wd.url.trim() && !s2.aiRunning && !s2.genState.running) {
            await Promise.race([
              window.api.webdavSync().catch(() => undefined),
              new Promise((resolve) => window.setTimeout(resolve, 15000))
            ])
          }
        } catch {
          // 落盘或同步失败也必须允许退出
        } finally {
          await win.destroy()
        }
      })
    }
    void setup()
    return () => unlisten?.()
  }, [])

  // v4.4：WebDAV 启动自动同步（默认关；只在没有打开书籍时执行，每 6 小时最多一次）
  useEffect(() => {
    let cancelled = false
    const timer = window.setTimeout(async () => {
      try {
        const wd = await window.api.webdavConfigGet()
        if (cancelled || !wd.enabled || !wd.url.trim()) return
        const last = wd.lastSyncAt ? Date.parse(wd.lastSyncAt) : 0
        if (Number.isFinite(last) && Date.now() - last < 6 * 3600 * 1000) return
        // 打开着书时跳过，避免覆盖正在编辑的内容
        if (useStore.getState().story) return
        const r = await window.api.webdavSync()
        if (cancelled) return
        await useStore.getState().refreshBooks()
        if (r.uploaded + r.downloaded + r.conflicts > 0) {
          useStore.getState().showToast(`WebDAV 自动同步：上传 ${r.uploaded}，下载 ${r.downloaded}`)
        }
        if (r.errors.length > 0) {
          useStore.getState().showToast(`WebDAV 自动同步有 ${r.errors.length} 项失败，请到设置页手动重试`)
        }
      } catch {
        // 启动自动同步失败静默，用户可在设置页手动重试
      }
    }, 8000)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [])

  useEffect(() => {
    const boot = async () => {
      try {
        await useStore.getState().refreshBooks()
      } catch {
        /* 书架加载失败时不自动开书 */
      }
      void useStore.getState().loadConfig()
      // v4.4.1：启动时自动恢复上次打开的书与章节；书已被删除或损坏则回书架
      let lastBook: string | null = null
      let lastChapter: string | null = null
      try {
        lastBook = localStorage.getItem('nw-last-book')
        lastChapter = localStorage.getItem('nw-last-chapter')
      } catch {
        /* localStorage 不可用 */
      }
      if (!lastBook) return
      const exists = useStore.getState().books.some((b) => b.id === lastBook)
      if (!exists) {
        try {
          localStorage.removeItem('nw-last-book')
          localStorage.removeItem('nw-last-chapter')
        } catch {
          /* 忽略 */
        }
        return
      }
      try {
        await useStore.getState().openBook(lastBook, lastChapter ?? undefined)
      } catch {
        useStore.getState().showToast('上次的书稿自动打开失败，请从书架重新打开')
      }
    }
    void boot()
    // v2.10：预算总览（导航小点/统计页用）；启动 5s 后后端可能 emit 同步盘提示 / 自动归档结果
    void useStore.getState().loadBudget()
    const offSync = window.api.onEvent<string>('app://sync-hint', (dir) => {
      useStore.setState({ syncHint: dir })
    })
    const offArchived = window.api.onEvent<number>('app://auto-archived', (n) => {
      useStore.setState({ autoArchiveMsg: `已自动归档 ${n} 本书到 backups/auto/` })
      window.setTimeout(() => useStore.setState({ autoArchiveMsg: null }), 6000)
    })
    // v4.4：Ctrl+K 命令面板 / Ctrl+Shift+M 刷新记忆 / Alt+↑↓ 上下章
    // 既有：Ctrl+S 保存 / Ctrl+Enter AI 续写 / Esc 退出沉浸模式
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setPaletteOpen((v) => !v)
        return
      }
      if (mod && e.shiftKey && e.key.toLowerCase() === 'm') {
        e.preventDefault()
        void useStore.getState().refreshCurrentMemory(true)
        return
      }
      if (e.altKey && !mod && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
        const st = useStore.getState()
        if (st.view === 'write' && st.story && st.chapterId) {
          const ids = st.story.volumes.flatMap((v) => v.chapters.map((c) => c.id))
          const i = ids.indexOf(st.chapterId)
          const j = e.key === 'ArrowUp' ? i - 1 : i + 1
          if (i >= 0 && j >= 0 && j < ids.length) {
            e.preventDefault()
            void st.selectChapter(ids[j])
          }
        }
        return
      }
      if (mod && e.key.toLowerCase() === 's') {
        e.preventDefault()
        void persist()
      }
      if (mod && e.key === 'Enter') {
        e.preventDefault()
        const st = useStore.getState()
        if (st.story && !st.aiRunning) void st.runAi('continue')
      }
      if (e.key === 'Escape') {
        // 面板打开时 Esc 只关面板，不退出沉浸模式
        if (paletteOpenRef.current) {
          setPaletteOpen(false)
          return
        }
        if (useStore.getState().focusMode) setFocusMode(false)
      }
    }
    // 关闭握手：主进程在关窗前请求保存，落盘后确认关闭（主进程有 3 秒超时兜底）
    const offRequestSave = window.api.onRequestSave(() => {
      void useStore
        .getState()
        .persist()
        .catch(() => {})
        .then(() => window.api.confirmClose())
    })
    window.addEventListener('keydown', onKey)
    return () => {
      offRequestSave()
      offSync()
      offArchived()
      window.removeEventListener('keydown', onKey)
    }
  }, [])

  const renderView = () => {
    switch (view) {
      case 'shelf':
        return <Home />
      case 'write':
        return story ? <Workspace /> : <EmptyWrite />
      case 'setting':
        return <SettingLibrary />
      case 'world':
        return <WorldView />
      case 'knowledge':
        return <KnowledgeView />
      case 'outline':
        return <OutlineView />
      case 'bible':
        return <StoryBibleView />
      case 'foreshadow':
        return <ForeshadowView />
      case 'characters':
        return <CharacterStateView />
      case 'storymap':
        return <StoryMapView />
      case 'audit':
        return <AuditView />
      case 'analysis':
        return <BookAnalysisView />
      case 'stylecard':
        return <StyleAnalyzeView />
      case 'persona':
        return <PersonaLibraryView />
      case 'refindex':
        return <RefIndexView />
      case 'revision':
        return <RevisionView />
      case 'inspiration':
        return <InspirationBox />
      // v2.8：灵感工作台（想法→访谈→蓝图；与灵感碎片箱零交集；入口仅书架，不入 NavRail）
      case 'inspire':
        return <InspireView />
      case 'read':
        return <ReadView />
      case 'stats':
        return <StatsView />
      case 'settings':
        return <SettingsView />
      default:
        return <Home />
    }
  }

  // 以下订阅放在沉浸模式提前 return 之前，避免 hooks 数量不一致导致白屏
  // 沉浸模式：只留编辑区（顶栏由 Workspace 自己渲染退出按钮）
  const syncHint = useStore((s) => s.syncHint)
  const autoArchiveMsg = useStore((s) => s.autoArchiveMsg)
  const toast = useStore((s) => s.toast)
  const dismissSyncHint = useStore((s) => s.dismissSyncHint)

  if (focusMode && view === 'write')
    return (
      <div className="mobile-safe-top h-screen overflow-hidden">
        <Workspace />
        <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      </div>
    )


  return (
    <div className="mobile-safe-top bg-ambient flex h-screen overflow-hidden bg-[var(--bg)] text-[var(--text)]">
      <NavRail />
      <div className="flex min-w-0 flex-1 flex-col">
        {syncHint && (
          <div className="flex shrink-0 items-center justify-between gap-3 border-b border-amber-400/40 bg-amber-400/10 px-5 py-2 text-xs text-amber-500">
            <span>
              数据目录位于同步盘（{syncHint}）。同步盘可能与原子写入冲突产生副本文件——建议把数据目录放到本地、把自动归档目录放到同步盘。
            </span>
            <button onClick={() => void dismissSyncHint()} className="shrink-0 rounded-lg px-2 py-0.5 hover:bg-amber-400/20">
              知道了
            </button>
          </div>
        )}
        {autoArchiveMsg && (
          <div className="flex shrink-0 items-center justify-between gap-3 border-b border-emerald-400/40 bg-emerald-400/10 px-5 py-2 text-xs text-emerald-500">
            <span>{autoArchiveMsg}</span>
            <button onClick={() => useStore.setState({ autoArchiveMsg: null })} className="shrink-0 rounded-lg px-2 py-0.5 hover:bg-emerald-400/20">
              ✕
            </button>
          </div>
        )}
        <div key={view} className="animate-view min-h-0 flex-1 overflow-x-hidden overflow-y-auto pb-20 md:pb-0">
          {renderView()}
        </div>
      </div>
      {/* v4.3：全局生成中心（任何视图都能看到一键成书进度） */}
      <GenerationCenter />
      {/* v4.3：移动端底部导航（桌面端隐藏） */}
      <MobileTabBar />
      {/* v4.4：命令面板（Ctrl+K） */}
      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      {/* v4.3：全局轻提示（未选中作品等）；移动端避开底部 Tab */}
      {toast && (
        <div className="animate-fade pointer-events-none fixed bottom-20 left-1/2 z-[80] -translate-x-1/2 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-4 py-2.5 text-xs font-medium shadow-[var(--shadow)] md:bottom-6">
          {toast}
        </div>
      )}
    </div>
  )
}

/** 写作视图但没有打开的书 */
function EmptyWrite() {
  const setView = useStore((s) => s.setView)
  return (
    <div className="flex h-full flex-col items-center justify-center gap-5">
      <div className="float-soft text-6xl">📚</div>
      <p className="text-sm text-[var(--dim)]">还没有打开的作品，先去书架挑一本吧</p>
      <button onClick={() => setView('shelf')} className="btn-grad rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
        前往书架
      </button>
    </div>
  )
}
