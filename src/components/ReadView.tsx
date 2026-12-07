import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import type { ExportOptions, ExportPlatform } from '../shared/types'
import { Icon } from './Common'

/**
 * v4.3：成品阅读页。
 * 面向普通用户的「交稿」界面：左侧目录、右侧只读正文，可一键导出。
 * 与写作页完全隔离——这里不改正文，避免误触。
 */

interface FlatChapter {
  id: string
  title: string
  wordCount: number
  /** 全书序号（从 1 起） */
  order: number
  volumeId: string
  volumeTitle: string
}

const FORMATS: { key: 'txt' | 'md' | 'epub'; label: string }[] = [
  { key: 'txt', label: '纯文本 .txt' },
  { key: 'md', label: 'Markdown .md' },
  { key: 'epub', label: '电子书 .epub' }
]

/** 平台模板（仅 TXT 生效） */
const PLATFORMS: { key: ExportPlatform; label: string; desc: string }[] = [
  { key: 'plain', label: '通用', desc: '保留书名与卷名，原样正文' },
  { key: 'qidian', label: '起点', desc: '章节顶格，段首缩进两格' },
  { key: 'fanqie', label: '番茄', desc: '段落之间空一行，不缩进' },
  { key: 'jj', label: '晋江', desc: '保留书名，段首缩进两格' }
]

export default function ReadView() {
  const story = useStore((s) => s.story)
  const fontSize = useStore((s) => s.fontSize)
  const exportBook = useStore((s) => s.exportBook)
  const setView = useStore((s) => s.setView)

  const [activeId, setActiveId] = useState<string | null>(null)
  const [content, setContent] = useState('')
  const [loading, setLoading] = useState(false)
  /* v4.4.1：手机端目录抽屉（窄屏下侧栏会把正文挤成一列字） */
  const [tocOpen, setTocOpen] = useState(false)
  /* v4.3：范围 / 平台化导出弹窗 */
  const [exportOpen, setExportOpen] = useState(false)
  const [format, setFormat] = useState<'txt' | 'md' | 'epub'>('txt')
  const [platform, setPlatform] = useState<ExportPlatform>('plain')
  const [rangeMode, setRangeMode] = useState<'all' | 'volume' | 'custom'>('all')
  const [from, setFrom] = useState(1)
  const [to, setTo] = useState(1)
  const [exporting, setExporting] = useState(false)

  const flat = useMemo<FlatChapter[]>(() => {
    if (!story) return []
    const out: FlatChapter[] = []
    let order = 0
    for (const v of story.volumes) {
      for (const c of v.chapters) {
        order += 1
        out.push({
          id: c.id,
          title: c.title,
          wordCount: c.wordCount ?? 0,
          order,
          volumeId: v.id,
          volumeTitle: v.title
        })
      }
    }
    return out
  }, [story])

  /** 目录分组（按卷 id 归组，避免同名卷被合并） */
  const groups = useMemo(() => {
    const out: { id: string; title: string; chapters: FlatChapter[] }[] = []
    for (const c of flat) {
      const last = out[out.length - 1]
      if (last && last.id === c.volumeId) last.chapters.push(c)
      else out.push({ id: c.volumeId, title: c.volumeTitle, chapters: [c] })
    }
    return out
  }, [flat])

  // 进入或切书时，默认定位到第一章有正文的章节
  useEffect(() => {
    if (!flat.length) {
      setActiveId(null)
      return
    }
    setActiveId((cur) => (cur && flat.some((c) => c.id === cur) ? cur : (flat.find((c) => c.wordCount > 0) ?? flat[0]).id))
  }, [flat])

  // 载入当前章正文（只读）
  useEffect(() => {
    const bookId = story?.id
    if (!bookId || !activeId) {
      setContent('')
      return
    }
    let alive = true
    setLoading(true)
    window.api
      .loadChapter(bookId, activeId)
      .then((text) => {
        if (alive) setContent(text)
      })
      .catch(() => {
        if (alive) setContent('')
      })
      .finally(() => {
        if (alive) setLoading(false)
      })
    return () => {
      alive = false
    }
  }, [story?.id, activeId])

  if (!story) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-5">
        <Icon name="book" size={40} className="text-[var(--dim)]" />
        <p className="text-sm text-[var(--dim)]">还没有打开的作品，先去书架挑一本吧</p>
        <button onClick={() => setView('shelf')} className="btn-grad rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
          前往书架
        </button>
      </div>
    )
  }

  const active = flat.find((c) => c.id === activeId) ?? null

  /** 选中章节后自动收起手机端目录抽屉 */
  const selectChapter = (id: string) => {
    setActiveId(id)
    setTocOpen(false)
  }

  /** 目录内容：桌面固定在左侧，手机装进抽屉（复用同一份） */
  const tocBody = (
    <>
      <div className="flex shrink-0 items-start justify-between gap-2 border-b border-[var(--border)] px-4 py-3 md:px-5 md:py-4">
        <div className="min-w-0">
          <p className="truncate text-sm font-bold" title={story.title}>
            {story.title}
          </p>
          <p className="mt-1 text-[11px] text-[var(--dim)]">成品阅读 · 只读</p>
        </div>
        <button
          onClick={() => setTocOpen(false)}
          aria-label="关闭目录"
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)] md:hidden"
        >
          ✕
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-3">
        {groups.map((g) => (
          <div key={g.id} className="mb-3">
            <p className="px-2 pb-1 text-[11px] font-semibold text-[var(--dim)]">{g.title}</p>
            {g.chapters.map((c) => {
              const selected = c.id === activeId
              return (
                <button
                  key={c.id}
                  onClick={() => selectChapter(c.id)}
                  className={`mb-0.5 flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
                    selected
                      ? 'bg-[var(--accent-soft)] font-semibold text-[var(--accent)]'
                      : 'text-[var(--text)] hover:bg-[var(--panel2)]'
                  }`}
                >
                  <span className="min-w-0 flex-1 truncate">
                    {c.order}. {c.title}
                  </span>
                  <span className="shrink-0 text-[10px] text-[var(--dim)]">
                    {c.wordCount > 0 ? `${(c.wordCount / 1000).toFixed(1)}k` : '空'}
                  </span>
                </button>
              )
            })}
          </div>
        ))}
        {flat.length === 0 && <p className="px-3 py-6 text-xs text-[var(--dim)]">这本书还没有章节。</p>}
      </div>
    </>
  )

  /** 打开导出弹窗：默认全书范围 */
  const openExport = () => {
    setFrom(1)
    setTo(Math.max(1, flat.length))
    setRangeMode('all')
    setExportOpen(true)
  }

  /** 按当前选择拼装范围参数并交给 store 导出 */
  const runExport = async () => {
    if (exporting) return
    setExporting(true)
    const options: ExportOptions = {}
    if (format === 'txt') options.platform = platform
    if (rangeMode === 'volume' && active) options.volumeId = active.volumeId
    if (rangeMode === 'custom') {
      options.chapterFrom = Math.max(1, Math.min(from, to))
      options.chapterTo = Math.max(1, Math.max(from, to))
    }
    setExportOpen(false)
    try {
      await exportBook(format, options)
    } finally {
      setExporting(false)
    }
  }

  return (
    <div className="flex h-full min-w-0 overflow-hidden">
      {/* 目录（桌面固定；手机改用抽屉，避免挤窄正文） */}
      <aside className="hidden w-64 shrink-0 flex-col border-r border-[var(--border)] bg-[var(--panel)] md:flex">
        {tocBody}
      </aside>

      {tocOpen && (
        <div className="fixed inset-0 z-40 md:hidden">
          <div className="absolute inset-0 bg-black/45" onClick={() => setTocOpen(false)} />
          <aside className="animate-slide-right absolute inset-y-0 left-0 flex w-[84%] max-w-[320px] flex-col bg-[var(--panel)] shadow-2xl">
            {tocBody}
          </aside>
        </div>
      )}

      {/* 正文 */}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border)] px-4 py-3 md:gap-3 md:px-8 md:py-3.5">
          <div className="flex min-w-0 items-center gap-2">
            <button
              onClick={() => setTocOpen(true)}
              aria-label="章节目录"
              className="flex h-8 shrink-0 items-center gap-1 rounded-lg border border-[var(--border)] px-2 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)] md:hidden"
            >
              目录
            </button>
            <div className="min-w-0">
              <h1 className="truncate text-base font-bold md:text-lg">{active ? active.title : story.title}</h1>
              <p className="mt-0.5 truncate text-[10px] text-[var(--dim)] md:text-[11px]">
                {active
                  ? `${active.volumeTitle} · 第 ${active.order} 章 · ${active.wordCount.toLocaleString()} 字`
                  : `共 ${flat.length} 章`}
              </p>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1.5 md:gap-2">
            <button
              onClick={openExport}
              disabled={flat.length === 0}
              className="rounded-lg border border-[var(--border)] px-2.5 py-1.5 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40 md:px-3"
            >
              导出
            </button>
            <button
              onClick={() => setView('write')}
              className="btn-grad rounded-lg px-2.5 py-1.5 text-xs font-semibold text-white md:px-3"
            >
              写作
            </button>
          </div>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto max-w-3xl px-4 py-6 md:px-8 md:py-10">
            {loading ? (
              <p className="text-sm text-[var(--dim)]">载入中…</p>
            ) : content.trim() ? (
              <article
                className="whitespace-pre-wrap leading-loose text-[var(--text)]"
                style={{ fontSize: `${fontSize + 1}px` }}
              >
                {content}
              </article>
            ) : (
              <div className="flex flex-col items-center gap-3 py-24 text-center">
                <Icon name="book" size={28} className="text-[var(--dim)]" />
                <p className="text-sm text-[var(--dim)]">这一章还没有正文。回到写作页生成或手动撰写。</p>
                <button
                  onClick={() => setView('write')}
                  className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white"
                >
                  去写作
                </button>
              </div>
            )}
          </div>
        </div>
      </div>

      {/* v4.3：导出弹窗（格式 / 平台模板 / 范围） */}
      {exportOpen && (
        <div
          className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm"
          onClick={() => setExportOpen(false)}
          role="dialog"
          aria-modal="true"
          aria-label="导出作品"
        >
          <div
            className="animate-scale w-[calc(100vw-2rem)] max-w-[460px] rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6 shadow-[var(--shadow)]"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 className="text-lg font-bold">导出作品</h3>
            <p className="mt-1.5 text-xs text-[var(--dim)]">共 {flat.length} 章，可选择导出范围与平台格式</p>

            <p className="mt-4 text-xs font-medium text-[var(--dim)]">格式</p>
            <div className="mt-1.5 grid grid-cols-3 gap-2">
              {FORMATS.map((f) => (
                <button
                  key={f.key}
                  onClick={() => setFormat(f.key)}
                  className={`rounded-xl border px-2 py-2 text-xs transition-colors ${
                    format === f.key
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-semibold text-[var(--accent)]'
                      : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)]'
                  }`}
                >
                  {f.label}
                </button>
              ))}
            </div>

            {format === 'txt' && (
              <>
                <p className="mt-4 text-xs font-medium text-[var(--dim)]">平台模板</p>
                <div className="mt-1.5 grid grid-cols-2 gap-2">
                  {PLATFORMS.map((p) => (
                    <button
                      key={p.key}
                      onClick={() => setPlatform(p.key)}
                      className={`rounded-xl border px-3 py-2 text-left transition-colors ${
                        platform === p.key
                          ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                          : 'border-[var(--border)] hover:border-[var(--accent)]'
                      }`}
                    >
                      <span className={`block text-xs font-semibold ${platform === p.key ? 'text-[var(--accent)]' : ''}`}>
                        {p.label}
                      </span>
                      <span className="mt-0.5 block text-[10px] text-[var(--dim)]">{p.desc}</span>
                    </button>
                  ))}
                </div>
              </>
            )}

            <p className="mt-4 text-xs font-medium text-[var(--dim)]">范围</p>
            <div className="mt-1.5 flex flex-wrap gap-2">
              {[
                { key: 'all' as const, label: '全书' },
                { key: 'volume' as const, label: active ? `当前卷（${active.volumeTitle}）` : '当前卷' },
                { key: 'custom' as const, label: '自定义章节' }
              ].map((r) => (
                <button
                  key={r.key}
                  onClick={() => setRangeMode(r.key)}
                  disabled={r.key === 'volume' && !active}
                  className={`rounded-lg border px-3 py-1.5 text-xs transition-colors disabled:opacity-40 ${
                    rangeMode === r.key
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-semibold text-[var(--accent)]'
                      : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)]'
                  }`}
                >
                  {r.label}
                </button>
              ))}
            </div>
            {rangeMode === 'custom' && (
              <div className="mt-2.5 flex items-center gap-2 text-xs text-[var(--dim)]">
                <span>第</span>
                <input
                  type="number"
                  min={1}
                  max={flat.length}
                  value={from}
                  onChange={(e) => setFrom(Number(e.target.value) || 1)}
                  className="h-8 w-20 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-center text-xs outline-none focus:border-[var(--accent)]"
                />
                <span>章 到 第</span>
                <input
                  type="number"
                  min={1}
                  max={flat.length}
                  value={to}
                  onChange={(e) => setTo(Number(e.target.value) || 1)}
                  className="h-8 w-20 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-center text-xs outline-none focus:border-[var(--accent)]"
                />
                <span>章</span>
              </div>
            )}

            <div className="mt-5 flex justify-end gap-2.5">
              <button
                onClick={() => setExportOpen(false)}
                className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
              >
                取消
              </button>
              <button
                onClick={() => void runExport()}
                disabled={exporting || flat.length === 0}
                className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
              >
                {exporting ? '导出中…' : '导出'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
