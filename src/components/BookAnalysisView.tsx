import { useEffect, useMemo, useRef, useState } from 'react'
import { useStore } from '../store'
import { ViewHeader, Icon } from './Common'

/**
 * v2.3（N4）书籍分析：
 * TXT 对话框导入或粘贴文本 → 前端/Rust 侧按 ≤6000 字符分块 → 逐块调 LLM 分析
 * → 汇总结构化报告（文风/结构/对话占比/优缺点/技巧）→ 展示 + 「保存为知识条目」。
 * 进度走 analysis://progress，支持中止。
 */

/** 分析用文本量上限（约 2MB 由 Rust 侧 read 命令兜底；粘贴框再限 6 万字防误操作） */
const PASTE_MAX_CHARS = 60000

export default function BookAnalysisView() {
  const story = useStore((s) => s.story)
  const analysisRunning = useStore((s) => s.analysisRunning)
  const analysisProgress = useStore((s) => s.analysisProgress)
  const analysisError = useStore((s) => s.analysisError)
  const analysisReport = useStore((s) => s.analysisReport)
  const runBookAnalysis = useStore((s) => s.runBookAnalysis)
  const abortBookAnalysis = useStore((s) => s.abortBookAnalysis)
  const loadAnalysisReport = useStore((s) => s.loadAnalysisReport)
  const upsertKnowledge = useStore((s) => s.upsertKnowledge)

  const [text, setText] = useState('')
  const [fileMsg, setFileMsg] = useState<string | null>(null)
  const [savedMsg, setSavedMsg] = useState<string | null>(null)
  const fileRef = useRef<HTMLInputElement>(null)

  // 打开视图时加载历史报告（analysis.json）
  useEffect(() => {
    void loadAnalysisReport()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [story?.id])

  const chars = useMemo(() => text.length, [text])
  const canRun = !!story && text.trim().length > 0 && !analysisRunning

  /* 从 TXT 文件导入（Tauri dialog 打开 → Rust 读文件，限 2MB） */
  const importFile = async () => {
    setFileMsg(null)
    try {
      const { open } = await import('@tauri-apps/plugin-dialog')
      const path = await open({
        title: '选择要分析的 TXT 文本',
        multiple: false,
        filters: [{ name: '文本', extensions: ['txt', 'md'] }]
      })
      if (!path || typeof path !== 'string') return
      const content = await window.api.readTextFile(path)
      if (!content.trim()) {
        setFileMsg('文件内容为空')
        return
      }
      setText((prev) => (prev ? `${prev}\n${content}` : content).slice(0, PASTE_MAX_CHARS))
      setFileMsg(`已导入 ${content.length.toLocaleString()} 字：${path.split(/[\\/]/).pop() ?? path}`)
    } catch (e) {
      setFileMsg(`导入失败：${String(e)}`)
    }
  }

  const start = async () => {
    setSavedMsg(null)
    await runBookAnalysis(text)
  }

  /* 「保存为知识条目」：把报告正文写入 Story.knowledge（写作时按需/常驻注入） */
  const saveAsKnowledge = async () => {
    if (!story || !analysisReport) return
    const r = analysisReport
    const content = [
      `【文风】${r.style}`,
      `【结构】${r.structure}`,
      `【对话占比】${r.dialogueRatio}`,
      r.pros.length ? `【优点】\n${r.pros.map((p) => `- ${p}`).join('\n')}` : '',
      r.cons.length ? `【不足】\n${r.cons.map((c) => `- ${c}`).join('\n')}` : '',
      r.techniques.length ? `【可借鉴技巧】\n${r.techniques.map((t) => `- ${t}`).join('\n')}` : ''
    ]
      .filter(Boolean)
      .join('\n\n')
    await upsertKnowledge({
      id: crypto.randomUUID(),
      title: `《${story.title}》写作分析`,
      aliases: [],
      content,
      updatedAt: new Date().toISOString()
    })
    setSavedMsg('✅ 已保存为知识条目（可在知识库查看）')
    setTimeout(() => setSavedMsg(null), 4000)
  }

  if (!story) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-5">
        <div className="float-soft text-6xl">📖</div>
        <p className="text-sm text-[var(--dim)]">还没有打开的作品——书籍分析报告按书记录，先去书架挑一本吧</p>
      </div>
    )
  }

  return (
    <div className="mx-auto max-w-4xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="书籍分析" desc="把整章/整卷喂给 AI 编辑，得到文风、结构、对话占比与可借鉴技巧的体检报告" />

      {/* 输入区 */}
      <section className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="book" size={15} className="text-[var(--accent)]" /> 待分析文本
          </h3>
          <div className="flex items-center gap-2">
            <button
              onClick={() => void importFile()}
              disabled={analysisRunning}
              className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
            >
              📂 导入 TXT
            </button>
            {text && (
              <button
                onClick={() => {
                  setText('')
                  setFileMsg(null)
                }}
                disabled={analysisRunning}
                className="rounded-lg px-2 py-1.5 text-xs text-[var(--dim)] transition-colors hover:text-red-500 disabled:opacity-40"
              >
                清空
              </button>
            )}
            <span className="text-[11px] tabular-nums text-[var(--dim)]">{chars.toLocaleString()} 字</span>
          </div>
        </div>
        {fileMsg && <p className="mb-2 text-[11px] text-[var(--accent)]">{fileMsg}</p>}
        <textarea
          value={text}
          onChange={(e) => setText(e.target.value.slice(0, PASTE_MAX_CHARS))}
          placeholder="把要分析的正文粘贴到这里，或点「导入 TXT」。AI 会按每 6000 字一块逐块分析后汇总（全程走你配置的 API Key）……"
          spellCheck={false}
          disabled={analysisRunning}
          className="editor-area min-h-[180px] w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition focus:border-[var(--accent)] disabled:opacity-60"
        />
        {chars > PASTE_MAX_CHARS - 1000 && (
          <p className="mt-1 text-[11px] text-amber-500">接近单次上限 {PASTE_MAX_CHARS} 字，更长文本请分多次分析。</p>
        )}

        {/* 操作行 */}
        <div className="mt-3 flex flex-wrap items-center gap-3">
          {analysisRunning ? (
            <>
              <button disabled className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white opacity-70">
                分析中…{analysisProgress ? `（第 ${analysisProgress.chunk}/${analysisProgress.totalChunks} 块）` : ''}
              </button>
              <button
                onClick={() => abortBookAnalysis()}
                className="rounded-xl border border-[var(--border)] px-4 py-2 text-sm transition-colors hover:border-red-400 hover:text-red-500"
              >
                ⏹ 中止
              </button>
            </>
          ) : (
            <button
              onClick={() => void start()}
              disabled={!canRun}
              title={!canRun ? '需要已打开作品且文本非空' : '逐块调用模型分析并汇总'}
              className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
            >
              🧪 开始分析
            </button>
          )}
          {analysisError && <span className="text-xs text-red-500">{analysisError}</span>}
        </div>
      </section>

      {/* 报告区 */}
      {analysisReport && (
        <section className="animate-rise mb-16 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
          <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
            <h3 className="flex items-center gap-2 text-sm font-bold">
              📋 《{story.title}》分析报告
              <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">
                {analysisReport.chunkCount} 块 · {new Date(analysisReport.runAt).toLocaleString('zh-CN', { hour12: false })}
              </span>
            </h3>
            <button
              onClick={() => void saveAsKnowledge()}
              className="rounded-lg bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-semibold text-[var(--accent)] transition-opacity hover:opacity-80"
            >
              💾 保存为知识条目
            </button>
          </div>
          {savedMsg && <p className="mb-3 text-xs text-[var(--accent)]">{savedMsg}</p>}

          <div className="grid gap-4 md:grid-cols-2">
            <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
              <h4 className="mb-2 text-xs font-bold text-[var(--accent)]">✒️ 文风</h4>
              <p className="whitespace-pre-wrap text-xs leading-relaxed text-[var(--text)]">{analysisReport.style || '—'}</p>
            </div>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
              <h4 className="mb-2 text-xs font-bold text-[var(--accent)]">🏗️ 结构</h4>
              <p className="whitespace-pre-wrap text-xs leading-relaxed text-[var(--text)]">{analysisReport.structure || '—'}</p>
            </div>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
              <h4 className="mb-2 text-xs font-bold text-[var(--accent)]">💬 对话占比</h4>
              <p className="text-xs text-[var(--text)]">{analysisReport.dialogueRatio || '—'}</p>
            </div>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
              <h4 className="mb-2 text-xs font-bold text-emerald-500">👍 优点</h4>
              <ul className="list-inside list-disc space-y-1 text-xs leading-relaxed text-[var(--text)]">
                {analysisReport.pros.length ? analysisReport.pros.map((p, i) => <li key={i}>{p}</li>) : <li className="list-none text-[var(--dim)]">—</li>}
              </ul>
            </div>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
              <h4 className="mb-2 text-xs font-bold text-red-400">👎 不足</h4>
              <ul className="list-inside list-disc space-y-1 text-xs leading-relaxed text-[var(--text)]">
                {analysisReport.cons.length ? analysisReport.cons.map((c, i) => <li key={i}>{c}</li>) : <li className="list-none text-[var(--dim)]">—</li>}
              </ul>
            </div>
            <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
              <h4 className="mb-2 text-xs font-bold text-[var(--accent)]">💡 可借鉴技巧</h4>
              <ul className="list-inside list-disc space-y-1 text-xs leading-relaxed text-[var(--text)]">
                {analysisReport.techniques.length ? analysisReport.techniques.map((t, i) => <li key={i}>{t}</li>) : <li className="list-none text-[var(--dim)]">—</li>}
              </ul>
            </div>
          </div>
          <p className="mt-3 text-[11px] text-[var(--dim)] opacity-70">
            报告已保存到 novels/{story.id}/analysis.json，重新打开本书可随时查看。
          </p>
        </section>
      )}
    </div>
  )
}
