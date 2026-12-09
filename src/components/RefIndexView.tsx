import { useEffect, useMemo, useRef, useState } from 'react'
import { useStore } from '../store'
import { Icon, ViewHeader } from './Common'
import type { RefIndexMeta } from '../shared/types'

/**
 * v4.7 长书拆解：导入百万字级整本网文，逐章建索引（摘要/人物/地点/事件/标签），
 * 不整本读；提问时本地召回最相关章节并回读原文片段，再交给模型回答并给引用。
 */

const STATUS_LABEL: Record<string, string> = {
  ready: '已完成',
  indexing: '建立中',
  stopped: '已中断 · 可续跑'
}

export default function RefIndexView() {
  const refIndexes = useStore((s) => s.refIndexes)
  const refIndexRunning = useStore((s) => s.refIndexRunning)
  const refIndexProgress = useStore((s) => s.refIndexProgress)
  const refIndexError = useStore((s) => s.refIndexError)
  const activeRefIndexId = useStore((s) => s.activeRefIndexId)
  const refAnswer = useStore((s) => s.refAnswer)
  const refAsking = useStore((s) => s.refAsking)
  const loadRefIndexes = useStore((s) => s.loadRefIndexes)
  const selectRefIndex = useStore((s) => s.selectRefIndex)
  const startRefIndex = useStore((s) => s.startRefIndex)
  const resumeRefIndex = useStore((s) => s.resumeRefIndex)
  const abortRefIndex = useStore((s) => s.abortRefIndex)
  const removeRefIndex = useStore((s) => s.removeRefIndex)
  const askRefIndex = useStore((s) => s.askRefIndex)
  const readRefIndexChapter = useStore((s) => s.readRefIndexChapter)

  const [path, setPath] = useState('')
  const [preview, setPreview] = useState<{ title: string; totalChapters: number; totalWords: number } | null>(null)
  const [fileMsg, setFileMsg] = useState<string | null>(null)
  const [question, setQuestion] = useState('')
  const [confirmingId, setConfirmingId] = useState<string | null>(null)
  const [chapterText, setChapterText] = useState<{ idx: number; text: string } | null>(null)
  const [dragActive, setDragActive] = useState(false)
  const dragCount = useRef(0)

  useEffect(() => {
    void loadRefIndexes()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const active = useMemo(
    () => refIndexes.find((m) => m.id === activeRefIndexId) ?? null,
    [refIndexes, activeRefIndexId]
  )
  const progressPct =
    refIndexProgress && refIndexProgress.total > 0
      ? Math.round((refIndexProgress.current / refIndexProgress.total) * 100)
      : 0

  const pickFile = async () => {
    setFileMsg(null)
    try {
      const { open } = await import('@tauri-apps/plugin-dialog')
      const picked = await open({
        title: '选择整本网文（TXT / Markdown）',
        multiple: false,
        filters: [{ name: '文本', extensions: ['txt', 'md'] }]
      })
      if (!picked || typeof picked !== 'string') return
      setPath(picked)
      const p = await window.api.refIndexPreview(picked)
      setPreview(p)
      setFileMsg(`识别到 ${p.totalChapters.toLocaleString()} 章 · 约 ${p.totalWords.toLocaleString()} 字`)
    } catch (e) {
      setPreview(null)
      setFileMsg(`读取失败：${String(e)}`)
    }
  }

  // 拖入文件：识别 TXT/MD → 预览 → 自动开始建索引（拖进去就行，不用再点按钮）
  const handleFiles = (files: FileList | null) => {
    if (!files || files.length === 0) return
    const file = Array.from(files).find((f) => /\.(txt|md|markdown)$/i.test(f.name))
    if (!file) {
      setPreview(null)
      setFileMsg('请拖入 TXT 或 Markdown 文件')
      return
    }
    // Tauri WebView 会在拖入的 File 上注入绝对路径 path
    const filePath = (file as unknown as { path?: string }).path
    if (!filePath) {
      setPreview(null)
      setFileMsg('无法获取文件路径，请改用「选择文件」按钮')
      return
    }
    setPath(filePath)
    setPreview(null)
    setFileMsg(null)
    void (async () => {
      try {
        const p = await window.api.refIndexPreview(filePath)
        setPreview(p)
        setFileMsg(
          `已拖入《${p.title}》：识别到 ${p.totalChapters.toLocaleString()} 章 · 约 ${p.totalWords.toLocaleString()} 字，开始建索引…`
        )
        startRefIndex(filePath, p.title)
      } catch (e) {
        setPreview(null)
        setFileMsg(`读取失败：${String(e)}`)
      }
    })()
  }

  const onDragEnter = (e: React.DragEvent) => {
    e.preventDefault()
    dragCount.current += 1
    setDragActive(true)
  }
  const onDragOver = (e: React.DragEvent) => {
    e.preventDefault() // 必须阻止默认，浏览器才会触发 drop
  }
  const onDragLeave = (e: React.DragEvent) => {
    e.preventDefault()
    dragCount.current -= 1
    if (dragCount.current <= 0) {
      dragCount.current = 0
      setDragActive(false)
    }
  }
  const onDrop = (e: React.DragEvent) => {
    e.preventDefault()
    dragCount.current = 0
    setDragActive(false)
    handleFiles(e.dataTransfer.files)
  }

  const start = () => {
    if (!path) return
    if (!startRefIndex(path, preview?.title)) return
    setFileMsg(null)
  }

  const submit = () => {
    if (!active || !question.trim()) return
    void askRefIndex(active.id, question)
    setQuestion('')
  }

  const showChapter = async (idx: number) => {
    if (!active) return
    try {
      setChapterText({ idx, text: await readRefIndexChapter(active.id, idx) })
    } catch (e) {
      setFileMsg(`读取原文失败：${String(e)}`)
    }
  }

  return (
    <div
      className="relative mx-auto max-w-4xl px-4 py-6 md:px-10 md:py-8"
      onDragEnter={onDragEnter}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
    >
      {/* 拖入遮罩：在本页任意位置拖入文件都会高亮 */}
      {dragActive && (
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-black/40 backdrop-blur-sm">
          <div className="rounded-2xl border-2 border-dashed border-[var(--accent)] bg-[var(--panel)] px-12 py-10 text-center shadow-2xl">
            <div className="mb-2 text-3xl">📥</div>
            <p className="text-sm font-bold text-[var(--accent)]">松开以导入整本网文</p>
            <p className="mt-1 text-[11px] text-[var(--dim)]">支持 TXT / Markdown，会自动识别章节并建索引</p>
          </div>
        </div>
      )}
      <ViewHeader
        title="长书拆解"
        desc="导入整本网文（四五十万字到五百万字），逐章建索引而不整本朗读；之后按需检索、回读原文片段来回答人设 / 剧情 / 结构 / 设定问题"
      />

      {/* 导入与建索引 */}
      <section className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
          <Icon name="search" size={15} className="text-[var(--accent)]" /> 导入整本网文
        </h3>
        <div className="flex flex-wrap items-center gap-3">
          <button
            onClick={() => void pickFile()}
            disabled={refIndexRunning}
            className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
          >
            📂 选择 TXT / MD
          </button>
          {preview && (
            <>
              <span className="text-xs font-semibold">{preview.title}</span>
              <span className="text-[11px] text-[var(--dim)]">
                {preview.totalChapters.toLocaleString()} 章 · 约 {preview.totalWords.toLocaleString()} 字
              </span>
              <button
                onClick={start}
                disabled={refIndexRunning}
                className="btn-grad rounded-xl px-4 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
              >
                🧭 开始建索引
              </button>
            </>
          )}
        </div>
        {fileMsg && <p className="mt-2 text-[11px] text-[var(--accent)]">{fileMsg}</p>}
        <p className="mt-2 text-[11px] leading-relaxed text-[var(--dim)] opacity-80">
          把 TXT / Markdown 文件<span className="text-[var(--accent)]">直接拖到本页任意位置</span>
          ，或点左边按钮选择；会自动识别章节并建索引，支持中断后续跑。百万字大约调用上千次模型，请预留时间与额度。
        </p>

        {refIndexRunning && (
          <div className="mt-4 rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
            <div className="mb-2 flex items-center justify-between text-xs">
              <span className="font-semibold">
                正在建索引
                {refIndexProgress
                  ? `（${refIndexProgress.current.toLocaleString()} / ${refIndexProgress.total.toLocaleString()} 章）`
                  : '…'}
              </span>
              <div className="flex items-center gap-3">
                <span className="tabular-nums text-[var(--dim)]">{progressPct}%</span>
                <button
                  onClick={() => abortRefIndex()}
                  className="rounded-lg border border-[var(--border)] px-3 py-1 text-[var(--dim)] transition-colors hover:border-red-400 hover:text-red-500"
                >
                  ⏹ 中止
                </button>
              </div>
            </div>
            <div className="h-1.5 overflow-hidden rounded-full bg-[var(--border)]">
              <div className="h-full rounded-full bg-[var(--accent)] transition-all" style={{ width: `${progressPct}%` }} />
            </div>
          </div>
        )}
        {refIndexError && <p className="mt-2 text-xs text-red-500">{refIndexError}</p>}
      </section>

      {/* 索引库 */}
      <section className="animate-rise mb-6">
        <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
          🗂 索引库（{refIndexes.length}）
          <span className="text-[11px] font-normal text-[var(--dim)]">选一本即可检索问答</span>
        </h3>
        {refIndexes.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-10 text-center text-sm text-[var(--dim)]">
            还没有长书索引——把整本网文 TXT / MD 拖到本页，或点上方「选择文件」导入
          </div>
        ) : (
          <div className="space-y-3">
            {refIndexes.map((m) => (
              <MetaRow
                key={m.id}
                meta={m}
                active={m.id === activeRefIndexId}
                running={refIndexRunning}
                confirming={confirmingId === m.id}
                onSelect={() => selectRefIndex(m.id)}
                onResume={() => resumeRefIndex(m.id)}
                onAskDelete={() => setConfirmingId(m.id)}
                onCancelDelete={() => setConfirmingId(null)}
                onConfirmDelete={() => {
                  setConfirmingId(null)
                  void removeRefIndex(m.id)
                }}
              />
            ))}
          </div>
        )}
      </section>

      {/* 检索问答 */}
      {active && (
        <section className="animate-rise mb-16">
          <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
            🔎 检索问答 · {active.title}
            <span className="text-[11px] font-normal text-[var(--dim)]">
              已索引 {active.indexedChapters.toLocaleString()} / {active.totalChapters.toLocaleString()} 章
            </span>
          </h3>
          <div className="rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5">
            <div className="flex gap-2">
              <textarea
                value={question}
                onChange={(e) => setQuestion(e.target.value.slice(0, 200))}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault()
                    submit()
                  }
                }}
                placeholder="例如：主角的师父是谁？他第一次出场在第几章？宗门被灭前后发生了什么？"
                className="min-h-[64px] flex-1 resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed outline-none transition focus:border-[var(--accent)]"
              />
              <button
                onClick={submit}
                disabled={!question.trim() || refAsking || active.indexedChapters === 0}
                className="btn-grad h-fit self-stretch rounded-xl px-4 text-sm font-semibold text-white disabled:opacity-40"
              >
                {refAsking ? '检索中…' : '提问'}
              </button>
            </div>
            <p className="mt-1 text-[11px] text-[var(--dim)] opacity-70">
              本地先用字词命中召回最相关章节，再回读原文片段交给模型；上下文只有几千字，不随全书规模增长。
            </p>

            {refAnswer && (
              <div className="mt-4">
                <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4 text-sm leading-relaxed">
                  <p className="mb-2 text-[11px] font-bold text-[var(--accent)]">回答</p>
                  <p className="whitespace-pre-wrap">{refAnswer.answer || '—'}</p>
                </div>
                {refAnswer.hits.length > 0 && (
                  <div className="mt-3 space-y-2">
                    <p className="text-[11px] font-bold text-[var(--dim)]">引用章节（{refAnswer.hits.length}）</p>
                    {refAnswer.hits.map((h) => (
                      <div key={h.idx} className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3">
                        <div className="mb-1 flex items-center justify-between gap-2">
                          <span className="text-xs font-semibold">
                            第 {h.idx + 1} 章 {h.title}
                            <span className="ml-2 font-normal text-[var(--dim)]">{h.volume}</span>
                          </span>
                          <button
                            onClick={() => void showChapter(h.idx)}
                            className="shrink-0 text-[11px] text-[var(--accent)] hover:underline"
                          >
                            查看原文
                          </button>
                        </div>
                        <p className="whitespace-pre-wrap text-[11px] leading-relaxed text-[var(--dim)]">{h.snippet}</p>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            {chapterText && (
              <div className="mt-3 rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
                <div className="mb-2 flex items-center justify-between">
                  <p className="text-[11px] font-bold text-[var(--accent)]">第 {chapterText.idx + 1} 章原文</p>
                  <button onClick={() => setChapterText(null)} className="text-[11px] text-[var(--dim)] hover:text-red-500">
                    收起
                  </button>
                </div>
                <div className="editor-area max-h-80 overflow-y-auto whitespace-pre-wrap text-xs leading-relaxed">
                  {chapterText.text}
                </div>
              </div>
            )}
          </div>
        </section>
      )}
    </div>
  )
}

/* ---------- 索引行 ---------- */

interface MetaRowProps {
  meta: RefIndexMeta
  active: boolean
  running: boolean
  confirming: boolean
  onSelect(): void
  onResume(): void
  onAskDelete(): void
  onCancelDelete(): void
  onConfirmDelete(): void
}

function MetaRow({
  meta,
  active,
  running,
  confirming,
  onSelect,
  onResume,
  onAskDelete,
  onCancelDelete,
  onConfirmDelete
}: MetaRowProps) {
  const pct = meta.totalChapters > 0 ? Math.round((meta.indexedChapters / meta.totalChapters) * 100) : 0
  return (
    <article
      className={`rounded-2xl border p-4 transition-colors ${
        active ? 'border-[var(--accent)] bg-[var(--panel)]' : 'border-[var(--border)] bg-[var(--panel)]'
      }`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <button onClick={onSelect} className="min-w-0 text-left">
          <h4 className="truncate text-sm font-bold">{meta.title}</h4>
          <p className="mt-0.5 text-[11px] text-[var(--dim)]">
            {meta.indexedChapters.toLocaleString()} / {meta.totalChapters.toLocaleString()} 章 · 约{' '}
            {meta.sourceChars.toLocaleString()} 字 · {STATUS_LABEL[meta.status] ?? meta.status}
          </p>
        </button>
        <div className="flex shrink-0 items-center gap-2">
          {(meta.status !== 'ready' || meta.indexedChapters < meta.totalChapters) && (
            <button
              onClick={onResume}
              disabled={running}
              className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--accent)] transition-colors hover:border-[var(--accent)] disabled:opacity-40"
            >
              继续建索引
            </button>
          )}
          {confirming ? (
            <>
              <button onClick={onConfirmDelete} className="rounded-lg px-2 py-1 text-[11px] text-red-500">
                确认删除
              </button>
              <button onClick={onCancelDelete} className="rounded-lg px-2 py-1 text-[11px] text-[var(--dim)]">
                取消
              </button>
            </>
          ) : (
            <button
              onClick={onAskDelete}
              className="rounded-lg px-2 py-1 text-[11px] text-[var(--dim)] transition-colors hover:text-red-500"
            >
              🗑
            </button>
          )}
        </div>
      </div>
      <div className="mt-2 h-1 overflow-hidden rounded-full bg-[var(--border)]">
        <div className="h-full rounded-full bg-[var(--accent)]" style={{ width: `${pct}%` }} />
      </div>
    </article>
  )
}
