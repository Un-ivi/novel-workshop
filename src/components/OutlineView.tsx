import { useEffect, useRef, useState } from 'react'
import { useStore, pendingOutlineItems } from '../store'
import { Icon, ViewHeader } from './Common'
import PipelinePanel from './PipelinePanel'
import { tensionCurve } from '../shared/algorithms'
import type { HookType, OutlineItem, StorySeed } from '../shared/types'

const HOOK_TYPES: HookType[] = ['悬念反转', '危机', '谜团', '情绪爆点']

/* ---------- 工作流步骤条 ---------- */
function StepStrip({ seed, outline }: { seed: StorySeed | null; outline: OutlineItem[] }) {
  const steps = [
    { icon: '💬', label: '灵感对话', done: true, active: !seed && outline.length === 0 },
    { icon: '🌱', label: '故事种子', done: !!seed, active: !seed && outline.length > 0 },
    { icon: '🗂️', label: '大纲工作台', done: outline.length > 0, active: outline.length === 0 && !!seed },
    { icon: '✍️', label: '逐章成书', done: false, active: false }
  ]
  return (
    <div className="animate-rise mb-5 flex flex-wrap items-center gap-1.5 md:mb-7 md:gap-2">
      {steps.map((s, i) => (
        <div key={s.label} className="flex items-center gap-1.5 md:gap-2">
          <div
            className={`flex items-center gap-1.5 whitespace-nowrap rounded-full border px-2.5 py-1 text-xs transition-all duration-300 md:gap-2 md:px-4 md:py-1.5 md:text-sm ${
              s.active
                ? 'btn-grad border-transparent font-semibold text-white'
                : s.done
                  ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                  : 'border-[var(--border)] bg-[var(--panel)] text-[var(--dim)]'
            }`}
          >
            <span>{s.done ? '✓' : s.icon}</span>
            {s.label}
          </div>
          {i < steps.length - 1 && <span className="hidden text-[var(--dim)] opacity-60 sm:inline">›</span>}
        </div>
      ))}
    </div>
  )
}

/* ---------- 灵感对话 + 故事种子 ---------- */
function IdeaSection() {
  const story = useStore((s) => s.story)
  const config = useStore((s) => s.config)
  const genLoading = useStore((s) => s.genLoading)
  const aiDraftQuestions = useStore((s) => s.aiDraftQuestions)
  const aiDraftSeed = useStore((s) => s.aiDraftSeed)
  const setSeed = useStore((s) => s.setSeed)
  const setConstitution = useStore((s) => s.setConstitution)

  const [idea, setIdea] = useState('')
  const [questions, setQuestions] = useState<string[]>([])
  const [answers, setAnswers] = useState<Record<number, string>>({})
  const [error, setError] = useState<string | null>(null)
  const [seedDraft, setSeedDraft] = useState<StorySeed | null>(null)

  const hasKey = !!config?.apiKey
  const seed = story?.seed ?? null

  const ask = async () => {
    setError(null)
    const qs = await aiDraftQuestions(idea)
    if (!qs.length) {
      setError('没能生成追问，请检查设置页的 API Key 与网络')
      return
    }
    setQuestions(qs)
    setAnswers({})
  }

  const makeSeed = async () => {
    setError(null)
    const s = await aiDraftSeed(idea, questions.map((q, i) => ({ question: q, answer: answers[i] ?? '' })))
    if (!s) {
      setError('故事种子生成失败，请重试或换一个更具体的描述')
      return
    }
    setSeedDraft(s)
    await setSeed(s)
  }

  const saveSeed = async () => {
    if (seedDraft) await setSeed(seedDraft)
  }

  const genOutlineDirect = () => {
    // 留给大纲区：直接跳过大纲生成在下方 OutlineSection 处理，此处仅占位
  }
  void genOutlineDirect

  const seedField = (key: keyof StorySeed, label: string, rows = 2) => (
    <div className="flex flex-col gap-1 md:flex-row md:gap-3">
      <label className="shrink-0 text-[11px] font-medium text-[var(--dim)] md:w-16 md:pt-2 md:text-xs">{label}</label>
      <textarea
        value={seedDraft?.[key] ?? seed?.[key] ?? ''}
        onChange={(e) => setSeedDraft({ ...(seedDraft ?? seed!), [key]: e.target.value })}
        rows={Math.max(2, rows)}
        className="editor-area field-sizing-content min-h-[38px] w-full flex-1 resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-[13px] leading-relaxed outline-none transition-colors focus:border-[var(--accent)] md:text-sm"
      />
    </div>
  )

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-lg font-bold">💬 灵感对话</h2>
        {seed && (
          <button
            onClick={() => {
              setSeedDraft(null)
              setQuestions([])
              setIdea('')
            }}
            className="text-xs text-[var(--accent)] transition-opacity hover:opacity-70"
          >
            ↺ 重新整理想法
          </button>
        )}
      </div>

      {/* 想法输入 */}
      <textarea
        value={idea}
        onChange={(e) => setIdea(e.target.value)}
        rows={3}
        placeholder="随口讲讲你的想法，不用完整：「想写一个社恐女孩在深夜便利店打工，某天发现自己能听见商品说话……」"
        className="editor-area w-full resize-y rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)]"
      />

      {!questions.length && !seed && (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <button
            onClick={() => void ask()}
            disabled={!idea.trim() || genLoading || !hasKey}
            title={!hasKey ? '需要先在设置里配置 API Key' : ''}
            className="btn-grad shrink-0 whitespace-nowrap rounded-lg px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            {genLoading ? '思考中…' : '🤔 让 AI 追问几个问题'}
          </button>
          <span className="min-w-0 text-xs text-[var(--dim)]">AI 会问 3-5 个问题帮你想清楚方向（也可跳过）</span>
        </div>
      )}

      {/* 追问与回答 */}
      {questions.length > 0 && !seed && (
        <div className="mt-4 space-y-3">
          {questions.map((q, i) => (
            <div key={i} className="animate-rise flex gap-3" style={{ animationDelay: `${i * 0.08}s` }}>
              <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-3 py-1 text-xs font-medium text-[var(--accent)]">
                问 {i + 1}
              </span>
              <div className="flex-1">
                <p className="mb-1.5 text-sm">{q}</p>
                <input
                  value={answers[i] ?? ''}
                  onChange={(e) => setAnswers((a) => ({ ...a, [i]: e.target.value }))}
                  placeholder="随便答，不答也行——AI 会自己推断"
                  className="w-full rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm outline-none transition-colors focus:border-[var(--accent)]"
                />
              </div>
            </div>
          ))}
          <div className="flex flex-wrap items-center gap-3 pt-1">
            <button
              onClick={() => void makeSeed()}
              disabled={genLoading || !hasKey}
              className="btn-grad shrink-0 whitespace-nowrap rounded-lg px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
            >
              {genLoading ? '整理中…' : '🌱 沉淀为故事种子'}
            </button>
            <button
              onClick={() => {
                setQuestions([])
                void setSeed({
                  title: story!.title,
                  genre: '',
                  premise: idea,
                  protagonist: '',
                  world: '',
                  conflict: '',
                  tone: ''
                })
              }}
              className="text-xs text-[var(--dim)] transition-colors hover:text-[var(--text)]"
            >
              跳过，想法直接作种子
            </button>
          </div>
        </div>
      )}

      {error && <p className="mt-3 text-sm text-red-500">{error}</p>}

      {/* 故事种子卡 */}
      {seed && (
        <div className="animate-scale mt-4 rounded-xl border border-[var(--accent)] bg-[var(--accent-soft)] p-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <span className="flex min-w-0 flex-wrap items-center gap-1.5 text-sm font-bold text-[var(--accent)]">
              🌱 故事种子
              <span className="whitespace-nowrap rounded-full bg-[var(--panel)] px-2 py-0.5 text-[10px] font-normal text-[var(--dim)]">可编辑 · 你说了算</span>
            </span>
            <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
              {seedDraft && (
                <button onClick={() => void saveSeed()} className="font-semibold text-[var(--accent)] hover:underline">
                  保存修改
                </button>
              )}
              <button
                onClick={() => void setConstitution(`题材：${seed.genre}。基调与文风：${seed.tone}。核心设定：${seed.premise}`)}
                className="whitespace-nowrap text-[var(--dim)] hover:text-[var(--accent)]"
                title="把种子要点写入故事宪法，每次续写常驻注入"
              >
                📜 同步为故事宪法
              </button>
            </div>
          </div>
          <div className="space-y-2.5">
            {seedField('title', '书名', 1)}
            {seedField('genre', '题材', 1)}
            {seedField('premise', '核心设定')}
            {seedField('protagonist', '主角', 1)}
            {seedField('world', '世界观')}
            {seedField('conflict', '冲突')}
            {seedField('tone', '基调', 1)}
          </div>
        </div>
      )}
    </div>
  )
}

/* ---------- 大纲工作台 ---------- */
function OutlineSection() {
  const story = useStore((s) => s.story)
  const config = useStore((s) => s.config)
  const genLoading = useStore((s) => s.genLoading)
  const aiDraftOutline = useStore((s) => s.aiDraftOutline)
  const aiRewriteOutlineItem = useStore((s) => s.aiRewriteOutlineItem)
  const setOutline = useStore((s) => s.setOutline)
  const genState = useStore((s) => s.genState)
  const generateOne = useStore((s) => s.generateOne)
  const generateAll = useStore((s) => s.generateAll)
  const stopGenerate = useStore((s) => s.stopGenerate)
  const exportBook = useStore((s) => s.exportBook)
  const exportOutline = useStore((s) => s.exportOutline)
  const selectChapter = useStore((s) => s.selectChapter)
  const setView = useStore((s) => s.setView)
  const setOutlineHookType = useStore((s) => s.setOutlineHookType)

  const [count, setCount] = useState(10)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [instruction, setInstruction] = useState('')
  const [error, setError] = useState<string | null>(null)

  const hasKey = !!config?.apiKey
  const outline = story?.outline ?? []
  const missing = story ? pendingOutlineItems(story).length : 0
  const hasContent = outline.some((o) => o.chapterId)
  // 节拍器：每章期望张力（确定性计算，已有 target 优先）
  const curve = story ? tensionCurve(outline.map((o) => o.tensionTarget), story.tension.beatProfile) : []

  const generate = async () => {
    setError(null)
    const items = await aiDraftOutline(count)
    if (!items.length) {
      setError('大纲生成失败，请检查 API Key 与网络后重试')
      return
    }
    await setOutline(items)
  }

  const patch = async (next: OutlineItem[]) => setOutline(next)

  const rewrite = async (item: OutlineItem) => {
    setError(null)
    const next = await aiRewriteOutlineItem(item, instruction)
    if (!next) {
      setError('重写失败，请重试')
      return
    }
    await patch(outline.map((o) => (o.id === item.id ? next : o)))
    setEditingId(null)
    setInstruction('')
  }

  const move = async (id: string, dir: -1 | 1) => {
    const i = outline.findIndex((o) => o.id === id)
    const j = i + dir
    if (j < 0 || j >= outline.length) return
    const next = [...outline]
    ;[next[i], next[j]] = [next[j], next[i]]
    await patch(next)
  }

  const insertAfter = async (id: string) => {
    const i = outline.findIndex((o) => o.id === id)
    const blank: OutlineItem = { id: crypto.randomUUID(), title: '新章节', summary: '' }
    await patch([...outline.slice(0, i + 1), blank, ...outline.slice(i + 1)])
  }

  if (!story) return null

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-bold">🗂️ 大纲工作台</h2>
        <div className="flex flex-wrap items-center gap-2">
          {/* 逐章生成进度条 */}
          {genState.running ? (
            <div className="animate-fade flex max-w-full flex-wrap items-center gap-2 rounded-xl border border-[var(--accent)] bg-[var(--accent-soft)] px-3 py-1.5">
              <div className="h-1.5 w-28 overflow-hidden rounded-full bg-[var(--panel2)]">
                <div
                  className="btn-grad h-full transition-all duration-500"
                  style={{ width: `${genState.total ? (genState.done / genState.total) * 100 : 5}%` }}
                />
              </div>
              <span className="max-w-[220px] truncate text-xs font-medium text-[var(--accent)]">
                {genState.done}/{genState.total} 正在写《{genState.currentTitle}》…
              </span>
              <button
                onClick={() => stopGenerate()}
                className="rounded-md bg-[var(--panel)] px-2.5 py-1 text-xs font-semibold text-[var(--dim)] transition-colors hover:text-red-500"
              >
                ⏹ 停止
              </button>
            </div>
          ) : (
            missing > 0 && (
              <button
                onClick={() => void generateAll()}
                disabled={!hasKey}
                title={!hasKey ? '需要先配置 API Key' : ''}
                className="btn-grad rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
              >
                🚀 一键成书（缺 {missing} 章）
              </button>
            )
          )}
          {/* 导出 */}
          {hasContent && !genState.running && (
            <>
              {/* v2.5：全书改稿指令快捷入口 */}
              <button
                onClick={() => setView('revision')}
                title="写一句改稿要求，AI 找出受影响章节并逐章改写（你批准才动手）"
                className="rounded-lg border border-[var(--accent)] px-3 py-2 text-xs font-semibold text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)]"
              >
                ✍️ 全书改稿
              </button>
              <button
                onClick={() => void exportBook('txt')}
                className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
              >
                ⬇️ 导出 TXT
              </button>
              <button
                onClick={() => void exportOutline()}
                title="导出故事圣经 + 全书/本卷/章纲为 Markdown（不含正文）"
                className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
              >
                🗺️ 导出创作地图
              </button>
              <button
                onClick={() => void exportBook('md')}
                className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
              >
                ⬇️ 导出 MD
              </button>
              {/* v2.3（N3）：EPUB 电子书导出 */}
              <button
                onClick={() => void exportBook('epub')}
                className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)]"
              >
                ⬇️ 导出 EPUB
              </button>
            </>
          )}
          <select
            value={count}
            onChange={(e) => setCount(Number(e.target.value))}
            className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 py-1.5 text-sm outline-none"
          >
            {[5, 10, 15, 20].map((n) => (
              <option key={n} value={n}>
                {n} 章
              </option>
            ))}
          </select>
          <button
            onClick={() => {
              if (outline.length && !window.confirm(`重新生成将覆盖当前 ${outline.length} 章大纲（可先自行备份），继续？`)) return
              void generate()
            }}
            disabled={genLoading || genState.running || !hasKey}
            title={!hasKey ? '需要先配置 API Key' : ''}
            className="btn-grad rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-40"
          >
            {genLoading ? '生成中…' : outline.length ? '↻ 重新生成' : '✨ 生成大纲'}
          </button>
        </div>
      </div>

      {error && <p className="mb-3 text-sm text-red-500">{error}</p>}
      {genState.lastError && !genState.running && (
        <p className="mb-3 text-sm text-red-500">逐章生成出错：{genState.lastError}（可点单章「生成正文」重试）</p>
      )}

      {outline.length === 0 ? (
        <div className="rounded-xl border border-dashed border-[var(--border)] py-10 text-center text-sm text-[var(--dim)]">
          {story.seed ? '故事种子已就绪 🌱 —— 点上方「生成大纲」' : '先在上面完成灵感对话，或直接点「生成大纲」让 AI 从书名开始构思'}
        </div>
      ) : (
        <div className="space-y-2.5">
          {outline.map((o, i) => {
            const editing = editingId === o.id
            return (
              <div
                key={o.id}
                className="animate-rise group rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3.5 transition-colors hover:border-[var(--accent)]"
                style={{ animationDelay: `${Math.min(i * 0.04, 0.6)}s` }}
              >
                <div className="grid grid-cols-[auto_1fr] items-center gap-2 md:flex md:flex-nowrap md:gap-3">
                  <span className="btn-grad flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-xs font-bold text-white">
                    {i + 1}
                  </span>
                  <input
                    value={o.title}
                    onChange={(e) => void patch(outline.map((x) => (x.id === o.id ? { ...x, title: e.target.value } : x)))}
                    className="min-w-0 w-full rounded-md bg-transparent px-2 py-1 text-sm font-semibold outline-none transition-colors hover:bg-[var(--panel)] focus:bg-[var(--panel)]"
                  />
                  <select
                    value={o.hookType ?? ''}
                    onChange={(e) => void setOutlineHookType(o.id, (e.target.value || undefined) as HookType | undefined)}
                    title="章末钩子类型（留空则用 AI 规划）"
                    className="col-span-2 w-full justify-self-start rounded-md border border-[var(--border)] bg-[var(--panel)] px-1.5 py-1 text-[10px] text-[var(--dim)] outline-none md:col-span-1 md:w-auto md:shrink-0"
                  >
                    <option value="">🪝 默认钩子</option>
                    {HOOK_TYPES.map((h) => (
                      <option key={h} value={h}>🪝 {h}</option>
                    ))}
                  </select>
                  {/* 触屏没有 hover，操作按钮必须常显；桌面仍悬停出现 */}
                  <div className="col-span-2 flex shrink-0 justify-end gap-1 text-xs text-[var(--dim)] opacity-100 transition-opacity md:col-span-1 md:opacity-0 md:group-hover:opacity-100">
                    <button onClick={() => void move(o.id, -1)} disabled={i === 0} title="上移" className="px-1.5 hover:text-[var(--accent)] disabled:opacity-30">↑</button>
                    <button onClick={() => void move(o.id, 1)} disabled={i === outline.length - 1} title="下移" className="px-1.5 hover:text-[var(--accent)] disabled:opacity-30">↓</button>
                    <button onClick={() => void insertAfter(o.id)} title="在后面插入一章" className="px-1.5 hover:text-[var(--accent)]">＋</button>
                    <button
                      onClick={() => {
                        if (window.confirm(`删除《${o.title}》？`)) void patch(outline.filter((x) => x.id !== o.id))
                      }}
                      title="删除" className="px-1.5 hover:text-red-500">✕</button>
                    <button
                      onClick={() => {
                        setEditingId(editing ? null : o.id)
                        setInstruction('')
                      }}
                      className="flex items-center gap-0.5 px-1.5 text-[var(--accent)]"
                    >
                      <Icon name="spark" size={12} /> 重写
                    </button>
                  </div>
                </div>
                <textarea
                  value={o.summary}
                  onChange={(e) => void patch(outline.map((x) => (x.id === o.id ? { ...x, summary: e.target.value } : x)))}
                  rows={Math.max(2, Math.ceil(o.summary.length / 30))}
                  placeholder="本章剧情梗概（含章末钩子）"
                  className="editor-area field-sizing-content mt-2 min-h-[40px] w-full resize-y rounded-md bg-transparent px-2 py-1 text-xs leading-relaxed text-[var(--dim)] outline-none transition-colors hover:bg-[var(--panel)] focus:bg-[var(--panel)] focus:text-[var(--text)]"
                />
                {/* M5：正文状态行 */}
                <div className="mt-1.5 flex flex-wrap items-center gap-x-2.5 gap-y-1.5 px-2">
                  <span
                    className="whitespace-nowrap rounded-full bg-[var(--panel2)] px-2 py-0.5 text-[10px] tabular-nums text-[var(--dim)]"
                    title="节拍器期望强度（0-10，按全书起承转合计算）"
                  >
                    ⚡ 张力 {curve[i]?.expected.toFixed(1)}（{curve[i]?.role}）
                  </span>
                  {o.chapterId ? (
                    <>
                      <span className="whitespace-nowrap rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">
                        ✅ 已成文
                      </span>
                      <button
                        onClick={() => {
                          void selectChapter(o.chapterId!)
                          setView('write')
                        }}
                        className="whitespace-nowrap text-[11px] text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
                      >
                        去编辑 ›
                      </button>
                      <button
                        onClick={() => void generateOne(o.id)}
                        disabled={genState.running || !hasKey}
                        className="whitespace-nowrap text-[11px] text-[var(--dim)] transition-colors hover:text-[var(--accent)] disabled:opacity-40"
                        title="重新生成本章正文（原稿自动备份，前情摘要同步更新）"
                      >
                        ↻ 重写正文
                      </button>
                    </>
                  ) : (
                    <button
                      onClick={() => void generateOne(o.id)}
                      disabled={genState.running || !hasKey}
                      title={!hasKey ? '需要先配置 API Key' : '生成本章正文'}
                      className="flex items-center gap-1 whitespace-nowrap text-[11px] font-medium text-[var(--accent)] transition-opacity hover:opacity-70 disabled:opacity-40"
                    >
                      <Icon name="write" size={11} />
                      {genState.running && genState.currentTitle === o.title ? '生成中…' : '✍️ 生成正文'}
                    </button>
                  )}
                </div>
                {editing && (
                  <div className="animate-fade mt-2 flex gap-2 border-t border-[var(--border)] pt-2.5">
                    <input
                      value={instruction}
                      onChange={(e) => setInstruction(e.target.value)}
                      onKeyDown={(e) => e.key === 'Enter' && void rewrite(o)}
                      placeholder="重写要求（可空），如：节奏放慢，加一场雨夜对手戏"
                      className="flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                    />
                    <button
                      onClick={() => void rewrite(o)}
                      disabled={genLoading}
                      className="btn-grad shrink-0 rounded-lg px-4 py-2 text-xs font-semibold text-white disabled:opacity-40"
                    >
                      {genLoading ? '重写中…' : '✨ AI 重写'}
                    </button>
                  </div>
                )}
              </div>
            )
          })}
          <p className="pt-1 text-center text-[11px] text-[var(--dim)]">
            大纲自动保存 · 「🚀 一键成书」逐章生成正文并自动更新前情摘要 · 完成后可导出 TXT/MD
          </p>
        </div>
      )}
    </div>
  )
}

/* ---------- 三级大纲：全书 / 本卷 ---------- */

/** 防抖自动保存的多行文本域（挂载时取初值；切书/切卷由外部 key 重挂载） */
function AutoTextarea({
  value,
  onSave,
  rows,
  placeholder
}: {
  value: string
  onSave: (text: string) => void | Promise<void>
  rows: number
  placeholder: string
}) {
  const [text, setText] = useState(value)
  const timer = useRef<number | null>(null)

  useEffect(
    () => () => {
      if (timer.current) window.clearTimeout(timer.current)
    },
    []
  )

  const flush = () => {
    if (timer.current) {
      window.clearTimeout(timer.current)
      timer.current = null
    }
    if (text !== value) void onSave(text)
  }

  return (
    <textarea
      value={text}
      onChange={(e) => {
        const v = e.target.value
        setText(v)
        if (timer.current) window.clearTimeout(timer.current)
        timer.current = window.setTimeout(() => {
          timer.current = null
          void onSave(v)
        }, 600)
      }}
      onBlur={flush}
      rows={rows}
      placeholder={placeholder}
      className="editor-area w-full resize-y rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-2 text-sm leading-relaxed outline-none transition-colors focus:border-[var(--accent)]"
    />
  )
}

function OutlineLevelsSection() {
  const story = useStore((s) => s.story)
  const setBookOutline = useStore((s) => s.setBookOutline)
  const setVolumeOutline = useStore((s) => s.setVolumeOutline)
  const [volId, setVolId] = useState('')

  if (!story) return null
  const volumes = story.volumes ?? []
  const vol = volumes.find((v) => v.id === volId) ?? volumes[0]

  const levelTag = (text: string) => (
    <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-bold text-[var(--accent)]">{text}</span>
  )

  return (
    <div className="animate-rise mb-8 rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4 md:p-6">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-lg font-bold">🗺️ 三级大纲</h2>
        <span className="text-xs text-[var(--dim)]">全书 → 本卷 → 章纲，越往下越具体</span>
      </div>

      <div className="space-y-4">
        <div>
          <div className="mb-1.5 flex flex-wrap items-center gap-x-2 gap-y-1">
            {levelTag('L1')}
            <span className="text-sm font-semibold">全书大纲</span>
            <span className="text-[11px] text-[var(--dim)]">主线走向、关键转折与结局</span>
          </div>
          <AutoTextarea
            key={`${story.id}:book`}
            value={story.bookOutline ?? ''}
            onSave={setBookOutline}
            rows={4}
            placeholder="例：第一卷立足 → 第二卷扩张 → 第三卷对抗幕后势力 → 结局守住家园"
          />
        </div>

        <div>
          <div className="mb-1.5 flex flex-wrap items-center gap-2">
            {levelTag('L2')}
            <span className="text-sm font-semibold">本卷大纲</span>
            {volumes.length > 1 ? (
              <select
                value={vol?.id ?? ''}
                onChange={(e) => setVolId(e.target.value)}
                className="rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 py-1 text-xs outline-none focus:border-[var(--accent)]"
              >
                {volumes.map((v, i) => (
                  <option key={v.id} value={v.id}>
                    {i + 1}. {v.title}
                  </option>
                ))}
              </select>
            ) : (
              <span className="text-[11px] text-[var(--dim)]">{vol?.title}</span>
            )}
            <span className="text-[11px] text-[var(--dim)]">本卷目标、主要事件与卷末悬念</span>
          </div>
          <AutoTextarea
            key={`${story.id}:${vol?.id ?? 'none'}`}
            value={vol?.outline ?? ''}
            onSave={(text) => (vol ? setVolumeOutline(vol.id, text) : Promise.resolve())}
            rows={4}
            placeholder="例：落脚聚居地，以厨艺换得立足之地；卷末老对头带着饥民上门"
          />
        </div>
      </div>
    </div>
  )
}

/* ---------- 主视图 ---------- */
export default function OutlineView() {
  const story = useStore((s) => s.story)
  const setView = useStore((s) => s.setView)

  if (!story) {
    return (
      <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
        <ViewHeader title="灵感 · 大纲" desc="从一句话的想法，到一本完整的书" />
        <div className="animate-scale rounded-2xl border border-dashed border-[var(--border)] bg-[var(--panel)] p-12 text-center">
          <p className="text-4xl">🗂️</p>
          <p className="mt-4 font-semibold">先打开一本书</p>
          <p className="mt-1.5 text-sm text-[var(--dim)]">想法按书沉淀——去「书架」打开（或创建）你的作品，把灵感交给 AI</p>
          <button onClick={() => setView('shelf')} className="btn-grad mt-6 rounded-xl px-6 py-2.5 text-sm font-semibold text-white">
            去书架
          </button>
        </div>
      </div>
    )
  }

  return (
    <div className="mx-auto max-w-5xl px-4 py-6 md:px-10 md:py-8">
      <ViewHeader title="灵感 · 大纲" desc={`《${story.title}》· 你是导演，AI 是编剧——每一环都可改可弃`}>
        <span className="rounded-full bg-[var(--accent-soft)] px-3 py-1 text-xs font-medium text-[var(--accent)]">
          {story.outline.length ? `${story.outline.length} 章大纲` : '待构思'}
        </span>
      </ViewHeader>

      <StepStrip seed={story.seed} outline={story.outline} />
      <PipelinePanel />
      <IdeaSection />
      <OutlineLevelsSection />
      <OutlineSection />
    </div>
  )
}
