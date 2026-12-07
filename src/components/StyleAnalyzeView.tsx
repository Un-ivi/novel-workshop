import { useEffect, useMemo, useRef, useState } from 'react'
import { useStore } from '../store'
import { Icon, ViewHeader } from './Common'
import type { StyleCard } from '../shared/types'

/**
 * v2.4 拆书分析（风格卡）：
 * 导入/粘贴参考文本 → Rust 侧按段落边界切 ≤8000 字符批次 map-reduce 分析
 * → 产出风格卡（结构/钩子/人物/文笔/样章）→ 卡片列表（挂载/重命名/删除）。
 * 挂载后写作流水线的 Draft 阶段与钩子阶段自动注入风格要素。
 * 进度走 stylecard://progress，结果走 stylecard://done，支持中止。
 */

/** 拆书输入上限提示：后端会硬截断到 20 万字（第二道保险） */
const MAX_INPUT_CHARS = 200000

/** 拆书文本输入区（导入 TXT 或粘贴） */
export default function StyleAnalyzeView() {
  const story = useStore((s) => s.story)
  const stylecards = useStore((s) => s.stylecards)
  const styleRunning = useStore((s) => s.styleRunning)
  const styleProgress = useStore((s) => s.styleProgress)
  const styleError = useStore((s) => s.styleError)
  const loadStylecards = useStore((s) => s.loadStylecards)
  const runStyleAnalyze = useStore((s) => s.runStyleAnalyze)
  const abortStyleAnalyze = useStore((s) => s.abortStyleAnalyze)
  const mountStylecard = useStore((s) => s.mountStylecard)
  const renameStylecard = useStore((s) => s.renameStylecard)
  const removeStylecard = useStore((s) => s.removeStylecard)

  const [text, setText] = useState('')
  const [fileMsg, setFileMsg] = useState<string | null>(null)
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [renameDraft, setRenameDraft] = useState('')
  const fileRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (story) void loadStylecards()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [story?.id])

  const chars = useMemo(() => text.length, [text])
  const canRun = !!story && text.trim().length > 0 && !styleRunning
  const mountedId = story?.styleCardId ?? null

  /* 从 TXT 文件导入（Tauri dialog 打开 → Rust 读文件，限 2MB） */
  const importFile = async () => {
    setFileMsg(null)
    try {
      const { open } = await import('@tauri-apps/plugin-dialog')
      const path = await open({
        title: '选择要拆解的 TXT 文本',
        multiple: false,
        filters: [{ name: '文本', extensions: ['txt', 'md'] }]
      })
      if (!path || typeof path !== 'string') return
      const content = await window.api.readTextFile(path)
      if (!content.trim()) {
        setFileMsg('文件内容为空')
        return
      }
      setText((prev) => (prev ? `${prev}\n${content}` : content).slice(0, MAX_INPUT_CHARS))
      setFileMsg(`已导入 ${content.length.toLocaleString()} 字：${path.split(/[\\/]/).pop() ?? path}`)
    } catch (e) {
      setFileMsg(`导入失败：${String(e)}`)
    }
  }

  const start = () => {
    if (!runStyleAnalyze(text)) return
    setText('')
    setFileMsg(null)
  }

  const commitRename = async () => {
    if (renamingId && renameDraft.trim()) await renameStylecard(renamingId, renameDraft)
    setRenamingId(null)
    setRenameDraft('')
  }

  if (!story) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-5">
        <div className="float-soft text-6xl">🪄</div>
        <p className="text-sm text-[var(--dim)]">还没有打开的作品——风格卡按书记录，先去书架挑一本吧</p>
      </div>
    )
  }

  return (
    <div className="mx-auto max-w-4xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader
        title="拆书风格卡"
        desc="把喜欢的作品喂给 AI 拆书，提炼情节结构、钩子套路、人物手法与文笔特征，写作时自动注入模仿"
      />

      {/* 输入区 */}
      <section className="animate-rise mb-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-6">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
          <h3 className="flex items-center gap-2 text-sm font-bold">
            <Icon name="stylecard" size={15} className="text-[var(--accent)]" /> 待拆解文本
          </h3>
          <div className="flex items-center gap-2">
            <button
              onClick={() => void importFile()}
              disabled={styleRunning}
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
                disabled={styleRunning}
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
          onChange={(e) => setText(e.target.value.slice(0, MAX_INPUT_CHARS))}
          placeholder="把要拆解的作品正文粘贴到这里，或点「导入 TXT」。AI 按 8000 字一批逐批提取风格要素，最后汇总为一张风格卡……"
          spellCheck={false}
          disabled={styleRunning}
          className="editor-area min-h-[180px] w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition focus:border-[var(--accent)] disabled:opacity-60"
        />
        <p className="mt-1 text-[11px] text-[var(--dim)] opacity-70">单次最多拆解 {MAX_INPUT_CHARS.toLocaleString()} 字（超出部分自动截断）。</p>

        {/* 操作行 */}
        <div className="mt-3 flex flex-wrap items-center gap-3">
          {styleRunning ? (
            <>
              <button disabled className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white opacity-70">
                拆书中…
                {styleProgress
                  ? styleProgress.phase === 'map'
                    ? `（提取 ${styleProgress.current}/${styleProgress.total} 批）`
                    : '（归并风格要素）'
                  : ''}
              </button>
              <button
                onClick={() => abortStyleAnalyze()}
                className="rounded-xl border border-[var(--border)] px-4 py-2 text-sm transition-colors hover:border-red-400 hover:text-red-500"
              >
                ⏹ 中止
              </button>
            </>
          ) : (
            <button
              onClick={start}
              disabled={!canRun}
              title={!canRun ? '需要已打开作品且文本非空' : '逐批调用模型提取风格要素并汇总为风格卡'}
              className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
            >
              🪄 开始拆书
            </button>
          )}
          {styleError && <span className="text-xs text-red-500">{styleError}</span>}
        </div>
      </section>

      {/* 风格卡列表 */}
      <section className="animate-rise mb-16">
        <h3 className="mb-3 flex items-center gap-2 text-sm font-bold">
          🎨 风格卡（{stylecards.length}）
          <span className="text-[11px] font-normal text-[var(--dim)]">同一本书同一时间只挂载一张；挂载后写作与钩子阶段自动注入</span>
        </h3>
        {stylecards.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-10 text-center text-sm text-[var(--dim)]">
            还没有风格卡——先拆一本书试试
          </div>
        ) : (
          <div className="grid gap-4 md:grid-cols-2">
            {stylecards.map((card) => (
              <CardItem
                key={card.id}
                card={card}
                mounted={card.id === mountedId}
                renaming={renamingId === card.id}
                renameDraft={renameDraft}
                setRenameDraft={setRenameDraft}
                onRenameStart={() => {
                  setRenamingId(card.id)
                  setRenameDraft(card.name)
                }}
                onRenameCommit={() => void commitRename()}
                onRenameCancel={() => {
                  setRenamingId(null)
                  setRenameDraft('')
                }}
                onMount={() => void mountStylecard(card.id)}
                onUnmount={() => void mountStylecard(null)}
                onDelete={() => void removeStylecard(card.id)}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  )
}

/* ---------- 单张风格卡 ---------- */

interface CardItemProps {
  card: StyleCard
  mounted: boolean
  renaming: boolean
  renameDraft: string
  setRenameDraft: (v: string) => void
  onRenameStart(): void
  onRenameCommit(): void
  onRenameCancel(): void
  onMount(): void
  onUnmount(): void
  onDelete(): void
}

function CardItem({
  card,
  mounted,
  renaming,
  renameDraft,
  setRenameDraft,
  onRenameStart,
  onRenameCommit,
  onRenameCancel,
  onMount,
  onUnmount,
  onDelete
}: CardItemProps) {
  const [confirming, setConfirming] = useState(false)
  return (
    <article
      className={`rounded-2xl border p-5 transition-colors ${
        mounted ? 'border-[var(--accent)] bg-[var(--panel)]' : 'border-[var(--border)] bg-[var(--panel)]'
      }`}
    >
      {/* 标题行 */}
      <div className="mb-3 flex items-center justify-between gap-2">
        {renaming ? (
          <div className="flex flex-1 items-center gap-2">
            <input
              autoFocus
              value={renameDraft}
              onChange={(e) => setRenameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void onRenameCommit()
                if (e.key === 'Escape') onRenameCancel()
              }}
              className="min-w-0 flex-1 rounded-lg border border-[var(--accent)] bg-[var(--panel2)] px-2 py-1 text-sm outline-none"
            />
            <button onClick={() => void onRenameCommit()} className="text-xs text-[var(--accent)]">
              ✓
            </button>
            <button onClick={onRenameCancel} className="text-xs text-[var(--dim)]">
              ✕
            </button>
          </div>
        ) : (
          <h4 className="flex min-w-0 items-center gap-2 text-sm font-bold">
            <span className="truncate">{card.name}</span>
            {mounted && (
              <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-semibold text-[var(--accent)]">
                已挂载
              </span>
            )}
          </h4>
        )}
        <div className="flex shrink-0 items-center gap-1">
          {!renaming && (
            <button
              onClick={onRenameStart}
              title="重命名"
              className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
            >
              ✏️
            </button>
          )}
          {confirming ? (
            <>
              <button
                onClick={() => {
                  setConfirming(false)
                  onDelete()
                }}
                className="rounded-lg px-1.5 py-1 text-xs text-red-500"
              >
                确认删除
              </button>
              <button onClick={() => setConfirming(false)} className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)]">
                取消
              </button>
            </>
          ) : (
            <button
              onClick={() => setConfirming(true)}
              title="删除"
              className="rounded-lg px-1.5 py-1 text-xs text-[var(--dim)] transition-colors hover:text-red-500"
            >
              🗑
            </button>
          )}
        </div>
      </div>
      <p className="mb-3 text-[10px] text-[var(--dim)]">
        {card.source.chars.toLocaleString()} 字 · {card.source.batches} 批 ·{' '}
        {new Date(card.createdAt).toLocaleString('zh-CN', { hour12: false })}
      </p>

      {/* 风格要素 */}
      <div className="space-y-2 text-xs leading-relaxed">
        <Field label="结构" value={card.structure} />
        <Field label="钩子" value={card.hooks} />
        <Field label="人物" value={card.characters} />
        <Field label="文笔" value={card.prose} />
        {card.samples.length > 0 && (
          <details className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2">
            <summary className="cursor-pointer text-[11px] font-bold text-[var(--accent)]">范文片段（{card.samples.length}）</summary>
            <div className="mt-2 space-y-2">
              {card.samples.map((s, i) => (
                <blockquote key={i} className="whitespace-pre-wrap border-l-2 border-[var(--accent)] pl-2 text-[var(--dim)]">
                  {s}
                </blockquote>
              ))}
            </div>
          </details>
        )}
      </div>

      {/* 挂载按钮 */}
      <button
        onClick={mounted ? onUnmount : onMount}
        className={`mt-3 w-full rounded-xl px-3 py-1.5 text-xs font-semibold transition-opacity ${
          mounted
            ? 'border border-[var(--border)] text-[var(--dim)] hover:opacity-80'
            : 'bg-[var(--accent-soft)] text-[var(--accent)] hover:opacity-80'
        }`}
      >
        {mounted ? '⏏ 卸载（不再注入）' : '📌 挂载到本书'}
      </button>
    </article>
  )
}

/** 空字段显示 — */
function Field({ label, value }: { label: string; value: string }) {
  return (
    <p>
      <span className="font-bold text-[var(--accent)]">【{label}】</span>
      <span className="whitespace-pre-wrap text-[var(--text)]">{value || '—'}</span>
    </p>
  )
}
