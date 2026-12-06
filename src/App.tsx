import { useEffect } from 'react'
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
import RevisionView from './components/RevisionView'
import WorldView from './components/WorldView'
import InspireView from './components/InspireView'

export default function App() {
  const theme = useStore((s) => s.theme)
  const view = useStore((s) => s.view)
  const focusMode = useStore((s) => s.focusMode)
  const story = useStore((s) => s.story)
  const persist = useStore((s) => s.persist)
  const setFocusMode = useStore((s) => s.setFocusMode)

  useEffect(() => {
    document.documentElement.dataset.theme = theme
  }, [theme])

  useEffect(() => {
    void useStore.getState().refreshBooks()
    void useStore.getState().loadConfig()
    // v2.10：预算总览（导航小点/统计页用）；启动 5s 后后端可能 emit 同步盘提示 / 自动归档结果
    void useStore.getState().loadBudget()
    const offSync = window.api.onEvent<string>('app://sync-hint', (dir) => {
      useStore.setState({ syncHint: dir })
    })
    const offArchived = window.api.onEvent<number>('app://auto-archived', (n) => {
      useStore.setState({ autoArchiveMsg: `已自动归档 ${n} 本书到 backups/auto/` })
      window.setTimeout(() => useStore.setState({ autoArchiveMsg: null }), 6000)
    })
    // Ctrl+S 手动保存 / Ctrl+Enter AI 续写 / Esc 退出沉浸模式
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault()
        void persist()
      }
      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
        e.preventDefault()
        const st = useStore.getState()
        if (st.story && !st.aiRunning) void st.runAi('continue')
      }
      if (e.key === 'Escape' && useStore.getState().focusMode) setFocusMode(false)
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
      case 'revision':
        return <RevisionView />
      case 'inspiration':
        return <InspirationBox />
      // v2.8：灵感工作台（想法→访谈→蓝图；与灵感碎片箱零交集；入口仅书架，不入 NavRail）
      case 'inspire':
        return <InspireView />
      case 'stats':
        return <StatsView />
      case 'settings':
        return <SettingsView />
      default:
        return <Home />
    }
  }

  // 沉浸模式：只留编辑区（顶栏由 Workspace 自己渲染退出按钮）
  if (focusMode && view === 'write') return <Workspace />

  // v2.10：同步盘一次性提示 / 自动归档结果（顶部横幅，不参与视图切换）
  const syncHint = useStore((s) => s.syncHint)
  const autoArchiveMsg = useStore((s) => s.autoArchiveMsg)
  const dismissSyncHint = useStore((s) => s.dismissSyncHint)

  return (
    <div className="bg-ambient flex h-screen overflow-hidden bg-[var(--bg)] text-[var(--text)]">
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
        <div key={view} className="animate-fade min-h-0 flex-1 overflow-y-auto">
          {renderView()}
        </div>
      </div>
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
