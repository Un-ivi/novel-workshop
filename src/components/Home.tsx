import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import type { ManuscriptPreview } from '../shared/types'
import { ViewHeader, Icon, useEscape, Portal } from './Common'
import OneSentenceWizard from './OneSentenceWizard'

const fmt = (iso: string): string => {
  const d = new Date(iso)
  return `${d.getMonth() + 1}-${d.getDate()}`
}

/** 按书名哈希取一组渐变色（书封随机但稳定） */
const COVERS = [
  ['#6366f1', '#a855f7'],
  ['#0ea5e9', '#6366f1'],
  ['#f59e0b', '#ef4444'],
  ['#10b981', '#14b8a6'],
  ['#ec4899', '#f43f5e'],
  ['#8b5cf6', '#d946ef']
]
const coverOf = (id: string): string => {
  let h = 0
  for (const ch of id) h = (h * 31 + ch.charCodeAt(0)) >>> 0
  const [a, b] = COVERS[h % COVERS.length]
  return `linear-gradient(135deg, ${a}, ${b})`
}

const fmtWords = (n: number): string =>
  n >= 10000 ? `${(n / 10000).toFixed(1)} 万字` : `${n.toLocaleString()} 字`

/** 书架：概览统计 + 搜索 + 书籍网格 + v2.9 灵感多草稿入口 */
export default function Home() {
  const books = useStore((s) => s.books)
  const openBook = useStore((s) => s.openBook)
  const createBook = useStore((s) => s.createBook)
  const refreshBooks = useStore((s) => s.refreshBooks)
  /* v2.9：灵感多草稿（与灵感碎片箱零交集） */
  const inspireDrafts = useStore((s) => s.inspireDrafts)
  const loadInspireDraft = useStore((s) => s.loadInspireDraft)
  const openInspire = useStore((s) => s.openInspire)
  const newInspire = useStore((s) => s.newInspire)
  const deleteInspireDraft = useStore((s) => s.deleteInspireDraft)
  const [query, setQuery] = useState('')
  const [sortBy, setSortBy] = useState<'updated' | 'words'>('updated')
  const [creating, setCreating] = useState(false)
  /** 新建弹窗模式：pick 双模式卡 → quick 快速新建表单 */
  const [modalMode, setModalMode] = useState<'pick' | 'quick'>('pick')
  /** v2.9：草稿列表弹窗 */
  const [draftsModal, setDraftsModal] = useState(false)
  /** v4.3：一句话开书向导 */
  const [wizardOpen, setWizardOpen] = useState(false)
  /** v4.3：存量书稿导入（预览确认弹窗） */
  const [importPath, setImportPath] = useState<string | null>(null)
  const [importPreview, setImportPreview] = useState<ManuscriptPreview | null>(null)
  const [importTitle, setImportTitle] = useState('')
  const [importBusy, setImportBusy] = useState(false)
  // v2.9.6：草稿弹窗支持 Esc 关闭（v4.3：导入预览弹窗一起关）
  useEscape(() => {
    setDraftsModal(false)
    setImportPreview(null)
  })
  // v4.7.6：Android 返回键先关闭本页弹窗，不要直接退回桌面
  useEffect(() => {
    const onBack = (e: Event) => {
      if (!creating && !importPreview && !draftsModal && !wizardOpen) return
      e.preventDefault()
      setCreating(false)
      setImportPreview(null)
      setDraftsModal(false)
      setWizardOpen(false)
    }
    window.addEventListener('nw:back', onBack)
    return () => window.removeEventListener('nw:back', onBack)
  }, [creating, importPreview, draftsModal, wizardOpen])
  const [deletingDraftId, setDeletingDraftId] = useState<string | null>(null)
  const [newTitle, setNewTitle] = useState('')
  const [exportingId, setExportingId] = useState<string | null>(null)
  const [exportMsg, setExportMsg] = useState<string | null>(null)

  /* v2.9：挂载时拉取灵感草稿列表（决定草稿入口条是否显示）；拉取失败不阻塞书架 */
  useEffect(() => {
    void loadInspireDraft().catch(() => {})
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  /** 导出整书备份（.nwarc，不含历史快照） */
  const handleExportArchive = async (bookId: string) => {
    setExportingId(bookId)
    setExportMsg(null)
    const r = await window.api.exportArchive(bookId, false)
    setExportingId(null)
    setExportMsg(r.ok ? `已导出：${r.path}` : r.error ?? '导出失败')
    setTimeout(() => setExportMsg(null), 6000)
  }

  /** v2.9.4：书架级提示（打开失败等），4s 自动消退 */
  const showHomeMsg = (msg: string) => {
    setExportMsg(msg)
    window.setTimeout(() => setExportMsg((cur) => (cur === msg ? null : cur)), 4000)
  }

  /** v2.9.4：打开书籍（卡片点击 / 继续 / Enter）；失败给出可见提示而非静默 */
  const openBookSafe = (id: string) => {
    void openBook(id).catch(() => showHomeMsg('打开失败：书稿数据可能已损坏，请重启应用或检查数据目录'))
  }

  const shown = useMemo(() => {
    const list = books.filter((b) => b.title.toLowerCase().includes(query.trim().toLowerCase()))
    return [...list].sort((a, b) =>
      sortBy === 'updated' ? b.updatedAt.localeCompare(a.updatedAt) : b.totalWords - a.totalWords
    )
  }, [books, query, sortBy])

  const totalWords = books.reduce((n, b) => n + b.totalWords, 0)
  const totalChapters = books.reduce((n, b) => n + b.totalChapters, 0)

  const handleCreate = async () => {
    const name = newTitle.trim()
    if (!name) return
    setCreating(false)
    await createBook(name)
  }

  /** v4.3：选一份 txt/md 旧稿 → 识别分章 → 弹确认框 */
  const handlePickManuscript = async () => {
    try {
      const path = await window.api.pickManuscriptFile()
      if (!path) return
      setCreating(false)
      const preview = await window.api.manuscriptPreview(path)
      setImportPath(path)
      setImportPreview(preview)
      setImportTitle(preview.title)
    } catch (e) {
      showHomeMsg(`识别失败：${String(e)}`)
    }
  }

  /** v4.3：确认导入 → 建书并直接打开写作视图 */
  const handleImportManuscript = async () => {
    if (!importPath || importBusy) return
    setImportBusy(true)
    try {
      const r = await window.api.importManuscript(importPath, importTitle.trim() || null)
      setImportPreview(null)
      setImportPath(null)
      await refreshBooks()
      if (r.bookId) await openBook(r.bookId)
      showHomeMsg(
        `已导入《${r.title}》：${r.totalChapters} 章 · ${fmtWords(r.totalWords)}。建议到「灵感 · 大纲」点「补全缺失记忆」，AI 续写才不失忆`
      )
    } catch (e) {
      showHomeMsg(`导入失败：${String(e)}`)
    } finally {
      setImportBusy(false)
    }
  }

  const stats = [
    { label: '作品', value: String(books.length), unit: '本', icon: 'shelf' },
    { label: '累计字数', value: fmtWords(totalWords), unit: '', icon: 'write' },
    { label: '章节', value: String(totalChapters), unit: '章', icon: 'outline' }
  ]

  /* v2.9：草稿列表项标题（蓝图书名 > 想法前 20 字） */
  const draftTitle = (idea: string, bpTitle?: string): string => {
    if (bpTitle?.trim()) return bpTitle.trim()
    const t = idea.trim()
    return t.length > 20 ? `${t.slice(0, 20)}…` : t || '未命名灵感'
  }

  const fmtDraftTime = (iso: string): string => {
    const d = new Date(iso)
    if (Number.isNaN(d.getTime())) return ''
    return `${d.getMonth() + 1}-${d.getDate()} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
  }

  const handleDeleteDraft = async (id: string) => {
    // v2.9：草稿不可撤销，删除前二次确认（与工作台"放弃"一致）
    if (!window.confirm('删除这份灵感草稿？删除后无法恢复。')) return
    setDeletingDraftId(id)
    try {
      await deleteInspireDraft(id)
    } finally {
      setDeletingDraftId(null)
    }
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="我的书架" desc="把你的想法，变成一本完整的小说">
        <div className="flex w-full flex-wrap items-center gap-2.5 md:w-auto md:flex-nowrap">
          <div className="relative w-full sm:w-auto">
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索书名…"
              className="h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel)] pl-9 pr-3 text-sm outline-none transition-all duration-300 placeholder:text-[var(--dim)] focus:border-[var(--accent)] focus:shadow-[0_0_0_4px_var(--accent-soft)] sm:w-52 sm:focus:w-64"
            />
            <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-[var(--dim)]">
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                <circle cx="11" cy="11" r="8" />
                <path d="M21 21l-4.35-4.35" />
              </svg>
            </span>
          </div>
          <button
            onClick={() => void handlePickManuscript()}
            title="把已有的 txt / md 书稿导入为新书"
            className="flex h-10 items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-3.5 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
          >
            导入旧稿
          </button>
          <button
            onClick={() => setSortBy(sortBy === 'updated' ? 'words' : 'updated')}
            title="切换排序"
            className="flex h-10 items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-3.5 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
          >
            {sortBy === 'updated' ? '最近更新' : '字数最多'}
            <span className="text-[10px]">⇅</span>
          </button>
        </div>
      </ViewHeader>

      {/* v4.3：一句话开书主入口 */}
      <button
        onClick={() => setWizardOpen(true)}
        className="animate-rise group mb-6 flex w-full items-center gap-4 rounded-2xl border border-[var(--accent)]/40 bg-gradient-to-r from-[var(--accent-soft)] to-transparent px-5 py-4 text-left transition-all duration-300 hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
      >
        <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-[var(--accent)] text-white shadow-md">
          <Icon name="spark" size={20} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-bold text-[var(--accent)]">一句话开书</span>
          <span className="mt-0.5 block text-xs text-[var(--dim)]">
            你只出想法，AI 自动完成访谈、设定、大纲和章节细纲，直接开写
          </span>
        </span>
        <span className="shrink-0 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-white transition-transform duration-300 group-hover:translate-x-0.5">
          开始 →
        </span>
      </button>

      {/* v2.9：继续灵感入口条（存在草稿时显示，点开草稿列表弹窗） */}
      {inspireDrafts.length > 0 && (
        <button
          onClick={() => setDraftsModal(true)}
          className="animate-rise group mb-6 flex w-full items-center gap-4 rounded-2xl border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-5 py-4 text-left transition-all duration-300 hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
        >
          <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[var(--accent)] text-lg text-white">✨</span>
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-bold text-[var(--accent)]">
              继续灵感（{inspireDrafts.length} 个草稿）：{draftTitle(inspireDrafts[0].idea, inspireDrafts[0].blueprint?.title)}
            </span>
            <span className="mt-0.5 block text-xs text-[var(--dim)]">没写完的想法都在，点击挑选要继续的那份</span>
          </span>
          <span className="shrink-0 text-xs font-medium text-[var(--accent)] transition-transform duration-300 group-hover:translate-x-1">→</span>
        </button>
      )}

      {/* 概览统计卡 */}
      <div className="animate-rise mb-8 grid grid-cols-1 gap-3 sm:grid-cols-3 sm:gap-4" style={{ animationDelay: '0.08s' }}>
        {stats.map((s) => (
          <div
            key={s.label}
            className="flex items-center gap-4 rounded-2xl border border-[var(--border)] bg-[var(--panel)] px-5 py-4 transition-all duration-300 hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
          >
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
              <Icon name={s.icon} size={18} />
            </div>
            <div>
              <div className="text-xl font-bold tabular-nums">{s.value}</div>
              <div className="text-xs text-[var(--dim)]">{s.label}{s.unit}</div>
            </div>
          </div>
        ))}
      </div>

      {/* 导出结果提示 */}
      {exportMsg && (
        <div className="animate-fade mb-4 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-4 py-2.5 text-xs text-[var(--dim)]">
          {exportMsg}
        </div>
      )}

      {/* 书籍网格 */}
      <div className="grid grid-cols-1 gap-5 pb-16 sm:grid-cols-2 lg:grid-cols-3">
        {shown.map((b, i) => (
          // 卡片用 div：内部需要嵌套「导出归档」按钮（button 不能嵌套 button）
          <div
            key={b.id}
            role="button"
            tabIndex={0}
            onClick={() => openBookSafe(b.id)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') openBookSafe(b.id)
            }}
            className="book-card animate-rise group cursor-pointer overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] text-left"
            style={{ animationDelay: `${0.15 + i * 0.06}s` }}
          >
            {/* 渐变书封 */}
            <div className="relative flex h-28 items-end p-4" style={{ background: coverOf(b.id) }}>
              <div className="absolute inset-0 bg-[radial-gradient(circle_at_30%_20%,rgba(255,255,255,.25),transparent_55%)]" />
              <span className="relative text-lg font-bold text-white drop-shadow">{b.title}</span>
              {/* v2.6：导出整书备份入口（hover 右上角） */}
              <button
                onClick={(e) => {
                  e.stopPropagation()
                  void handleExportArchive(b.id)
                }}
                title="导出整书备份（.nwarc）"
                className="absolute right-3 top-3 flex items-center gap-1 rounded-lg bg-black/25 px-2 py-1 text-[11px] text-white opacity-0 backdrop-blur transition-all duration-300 hover:bg-black/45 group-hover:opacity-100"
              >
                {exportingId === b.id ? '导出中…' : '备份'}
              </button>
            </div>
            <div className="flex items-center justify-between px-4 py-3.5">
              <div className="text-xs text-[var(--dim)]">
                {b.totalChapters} 章 · {fmtWords(b.totalWords)} · {fmt(b.updatedAt)}
              </div>
              <span className="flex items-center gap-1 text-xs font-medium text-[var(--accent)] opacity-0 transition-all duration-300 group-hover:translate-x-1 group-hover:opacity-100">
                继续 <Icon name="write" size={12} />
              </span>
            </div>
            {/* 目标进度（对标 50 万字长篇） */}
            <div className="mx-4 mb-4 h-1.5 overflow-hidden rounded-full bg-[var(--panel2)]">
              <div
                className="h-full rounded-full transition-all duration-700"
                style={{
                  width: `${Math.min(100, Math.max(2, (b.totalWords / 500000) * 100))}%`,
                  background: coverOf(b.id)
                }}
              />
            </div>
          </div>
        ))}

        {/* 新建作品卡 */}
        <button
          onClick={() => {
            setNewTitle('')
            setModalMode('pick')
            setCreating(true)
          }}
          className="animate-rise group flex min-h-[228px] flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-[var(--border)] transition-all duration-300 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)]"
          style={{ animationDelay: `${0.15 + shown.length * 0.06}s` }}
        >
          <span className="flex h-12 w-12 items-center justify-center rounded-full bg-[var(--accent-soft)] text-2xl text-[var(--accent)] transition-transform duration-300 group-hover:rotate-90 group-hover:scale-110">
            ＋
          </span>
          <span className="text-sm font-medium text-[var(--dim)] group-hover:text-[var(--accent)]">新建作品</span>
        </button>
      </div>

      {books.length > 0 && shown.length === 0 && (
        <p className="text-center text-sm text-[var(--dim)]">没有匹配「{query}」的作品</p>
      )}

      {/* 新建作品弹窗：v2.8 双模式（快速新建 / 从一句话开始） */}
      {creating && (
        <Portal>
        <div
          className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm"
          onClick={() => setCreating(false)}
        >
          <div
            className="animate-scale w-[calc(100vw-2rem)] max-w-[440px] rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5 shadow-[var(--shadow)] md:p-7"
            onClick={(e) => e.stopPropagation()}
          >
            {modalMode === 'pick' ? (
              <>
                <h3 className="text-lg font-bold">开启新的故事</h3>
                <p className="mt-1.5 text-xs text-[var(--dim)]">选一个适合你的开始方式</p>
                <div className="mt-5 grid grid-cols-2 gap-3.5">
                  {/* 从一句话开始：视觉主推（已有草稿 → 先选草稿，避免覆盖） */}
                  <button
                    onClick={() => {
                      setCreating(false)
                      if (inspireDrafts.length > 0) {
                        setDraftsModal(true)
                      } else {
                        void openInspire().catch(() => showHomeMsg('打开灵感工作台失败，请重试'))
                      }
                    }}
                    className="group flex flex-col rounded-2xl border-2 border-[var(--accent)]/50 bg-[var(--accent-soft)] p-4 text-left transition-all duration-300 hover:-translate-y-1 hover:shadow-[var(--shadow)]"
                  >
                    <span className="text-xl">✨</span>
                    <span className="mt-2.5 text-sm font-bold text-[var(--accent)]">从一句话开始</span>
                    <span className="mt-1.5 text-[11px] leading-relaxed text-[var(--dim)]">
                      {inspireDrafts.length > 0 ? '已有灵感草稿，点击挑选继续或新建' : '只有一个模糊点子？AI 会访谈几个问题，帮你搭好设定、大纲和章节细纲'}
                    </span>
                    <span className="mt-3 text-[11px] font-medium text-[var(--accent)] transition-transform duration-300 group-hover:translate-x-1">推荐 →</span>
                  </button>
                  {/* 快速新建：原表单 */}
                  <button
                    onClick={() => setModalMode('quick')}
                    className="group flex flex-col rounded-2xl border border-[var(--border)] p-4 text-left transition-all duration-300 hover:-translate-y-1 hover:border-[var(--accent)] hover:shadow-[var(--shadow)]"
                  >
                    <span className="text-xl">📖</span>
                    <span className="mt-2.5 text-sm font-bold">快速新建</span>
                    <span className="mt-1.5 text-[11px] leading-relaxed text-[var(--dim)]">
                      直接起个书名开写，设定和大纲之后在书里随时完善
                    </span>
                    <span className="mt-3 text-[11px] font-medium text-[var(--dim)] transition-all duration-300 group-hover:translate-x-1 group-hover:text-[var(--accent)]">→</span>
                  </button>
                </div>
                {/* v4.3：已有书稿导入 */}
                <button
                  onClick={() => void handlePickManuscript()}
                  className="group mt-3.5 flex w-full items-center gap-3 rounded-2xl border border-dashed border-[var(--border)] px-4 py-3 text-left transition-all duration-300 hover:border-[var(--accent)] hover:bg-[var(--accent-soft)]"
                >
                  <span className="text-lg">📥</span>
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-bold">导入旧稿</span>
                    <span className="mt-0.5 block text-[11px] text-[var(--dim)]">
                      已有 txt / md 书稿？自动按章节标题分卷分章，直接接着写
                    </span>
                  </span>
                  <span className="text-xs text-[var(--dim)] transition-colors group-hover:text-[var(--accent)]">→</span>
                </button>
                <div className="mt-5 flex justify-end">
                  <button
                    onClick={() => setCreating(false)}
                    className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
                  >
                    取消
                  </button>
                </div>
              </>
            ) : (
              <>
                <h3 className="text-lg font-bold">快速新建</h3>
                <p className="mt-1.5 text-xs text-[var(--dim)]">先给它起个名字，灵感和大纲之后随时完善</p>
                <input
                  autoFocus
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && newTitle.trim()) void handleCreate()
                    if (e.key === 'Escape') setCreating(false)
                  }}
                  placeholder="书名，比如《星海拾荒人》"
                  className="mt-5 h-11 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 text-sm outline-none transition-all focus:border-[var(--accent)] focus:shadow-[0_0_0_4px_var(--accent-soft)]"
                />
                <div className="mt-5 flex justify-end gap-2.5">
                  <button
                    onClick={() => setModalMode('pick')}
                    className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
                  >
                    ← 返回
                  </button>
                  <button
                    onClick={() => void handleCreate()}
                    disabled={!newTitle.trim()}
                    className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
                  >
                    开始创作
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
        </Portal>
      )}

      {/* v4.3：一句话开书向导（增量入口，不影响原有完整功能） */}
      {wizardOpen && (
        <Portal>
          <OneSentenceWizard onClose={() => setWizardOpen(false)} />
        </Portal>
      )}

      {/* v4.3：存量书稿导入预览（确认书名与分章后再建书） */}
      {importPreview && (
        <Portal>
        <div
          className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm"
          onClick={() => setImportPreview(null)}
          role="dialog"
          aria-modal="true"
          aria-label="导入旧稿"
        >
          <div
            className="animate-scale flex max-h-[80vh] w-[calc(100vw-2rem)] max-w-[560px] flex-col rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 shadow-[var(--shadow)] md:p-6"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 className="text-lg font-bold">导入旧稿</h3>
            <p className="mt-1.5 text-xs text-[var(--dim)]">
              识别到 {importPreview.volumes.length} 卷 · {importPreview.totalChapters} 章 ·{' '}
              {fmtWords(importPreview.totalWords)}，确认后创建为新书
            </p>
            <label className="mt-4 block text-xs font-medium text-[var(--dim)]">书名</label>
            <input
              autoFocus
              value={importTitle}
              onChange={(e) => setImportTitle(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && importTitle.trim()) void handleImportManuscript()
              }}
              className="mt-1.5 h-10 w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3.5 text-sm outline-none transition-all focus:border-[var(--accent)] focus:shadow-[0_0_0_4px_var(--accent-soft)]"
            />
            <div className="mt-4 min-h-0 flex-1 overflow-y-auto rounded-xl border border-[var(--border)]">
              {importPreview.volumes.map((v, vi) => (
                <div key={`${v.title}-${vi}`} className="border-b border-[var(--border)] last:border-b-0">
                  <div className="sticky top-0 bg-[var(--panel2)] px-3.5 py-2 text-xs font-semibold">
                    {v.title}
                    <span className="ml-2 font-normal text-[var(--dim)]">{v.chapters.length} 章</span>
                  </div>
                  {v.chapters.map((c, ci) => (
                    <div
                      key={`${c.title}-${ci}`}
                      className="flex items-center justify-between gap-3 px-3.5 py-1.5 text-xs text-[var(--dim)]"
                    >
                      <span className="truncate">{c.title}</span>
                      <span className="shrink-0 tabular-nums">{c.wordCount.toLocaleString()} 字</span>
                    </div>
                  ))}
                </div>
              ))}
            </div>
            <div className="mt-5 flex justify-end gap-2.5">
              <button
                onClick={() => setImportPreview(null)}
                className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
              >
                取消
              </button>
              <button
                onClick={() => void handleImportManuscript()}
                disabled={importBusy || !importTitle.trim()}
                className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
              >
                {importBusy ? '导入中…' : '确认导入'}
              </button>
            </div>
          </div>
        </div>
        </Portal>
      )}

      {/* v2.9：灵感草稿列表弹窗（名称/更新时间/删除/继续；上限 10 提示清理） */}
      {draftsModal && (
        <Portal>
        <div
          className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm"
          onClick={() => setDraftsModal(false)}
          role="dialog"
          aria-modal="true"
          aria-label="灵感草稿"
        >
          <div
            className="animate-scale flex max-h-[70vh] w-[calc(100vw-2rem)] max-w-[480px] flex-col rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 shadow-[var(--shadow)] md:p-6"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 className="text-lg font-bold">灵感草稿</h3>
            <p className="mt-1.5 text-xs text-[var(--dim)]">
              {inspireDrafts.length} / 10 个草稿
              {inspireDrafts.length >= 10 && <span className="ml-2 text-amber-500">已达上限，请先清理不需要的草稿</span>}
            </p>
            <div className="mt-4 min-h-0 flex-1 space-y-2.5 overflow-y-auto pr-1">
              {inspireDrafts.map((d) => (
                <div key={d.id || d.createdAt} className="flex items-center gap-3 rounded-xl border border-[var(--border)] px-4 py-3">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium">{draftTitle(d.idea, d.blueprint?.title)}</p>
                    <p className="mt-0.5 text-[11px] text-[var(--dim)]">
                      更新于 {fmtDraftTime(d.updatedAt)}
                      {d.blueprint ? ' · 已生成蓝图' : d.questions.length > 0 ? ' · 访谈中' : ''}
                    </p>
                  </div>
                  <button
                    onClick={() => void handleDeleteDraft(d.id)}
                    disabled={deletingDraftId === d.id || !d.id}
                    title="删除这份草稿"
                    className="shrink-0 rounded-lg px-2.5 py-1.5 text-xs text-[var(--dim)] transition-colors hover:bg-red-500/10 hover:text-red-400 disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    {deletingDraftId === d.id ? '删除中…' : '删除'}
                  </button>
                  <button
                    onClick={() => {
                      setDraftsModal(false)
                      // v2.9.4：失败给提示，不再静默（草稿可能已被另一端删除）
                      void openInspire(d.id).catch(() => showHomeMsg('打开草稿失败，它可能已被删除，请刷新书架'))
                    }}
                    disabled={!d.id}
                    className="btn-grad shrink-0 rounded-xl px-4 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
                  >
                    继续
                  </button>
                </div>
              ))}
            </div>
            <div className="mt-5 flex items-center justify-between border-t border-[var(--border)] pt-4">
              <button
                onClick={() => {
                  setDraftsModal(false)
                  newInspire()
                }}
                disabled={inspireDrafts.length >= 10}
                className="rounded-xl px-4 py-2 text-sm text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)] disabled:cursor-not-allowed disabled:opacity-40"
              >
                ＋ 新建草稿
              </button>
              <button
                onClick={() => setDraftsModal(false)}
                className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
              >
                关闭
              </button>
            </div>
          </div>
        </div>
        </Portal>
      )}
    </div>
  )
}
