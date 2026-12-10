import { useEffect, useMemo, useState } from 'react'
import { useStore } from '../store'
import type { Blueprint, InspirationDraft, InterviewQuestion } from '../shared/types'

/**
 * v4.3：首页「一句话开书」向导。
 * 只做状态编排：想法 → 访谈 → 蓝图 → 创建书籍，复用现有 interview/blueprint 接口与
 * createBookFromBlueprint；完整灵感工作台与专业页面保持原样。
 */

type Step = 'idea' | 'interview' | 'generating' | 'review' | 'creating'

const GENRES = ['玄幻', '都市', '悬疑', '科幻', '言情', '历史', '其他']
const LENGTHS = ['3 万', '20 万', '50 万']
const STYLES = ['爽快', '温情', '黑暗', '轻松', '正剧']

const STEP_LABEL: { key: Step; label: string }[] = [
  { key: 'idea', label: '想法' },
  { key: 'interview', label: '访谈' },
  { key: 'generating', label: '蓝图' },
  { key: 'review', label: '确认' },
  { key: 'creating', label: '开写' }
]

export default function OneSentenceWizard({ onClose }: { onClose: () => void }) {
  const saveInspireDraft = useStore((s) => s.saveInspireDraft)
  const createBookFromBlueprint = useStore((s) => s.createBookFromBlueprint)
  const openInspire = useStore((s) => s.openInspire)
  const setView = useStore((s) => s.setView)
  const hasKey = !!useStore((s) => s.config?.apiKey)
  /** v4.3：执行计划开关（开启后生成完成自动质检并改写） */
  const autoRunPlan = useStore((s) => s.autoRunPlan)
  const setAutoRunPlan = useStore((s) => s.setAutoRunPlan)

  const [step, setStep] = useState<Step>('idea')
  const [idea, setIdea] = useState('')
  const [genre, setGenre] = useState(GENRES[0])
  const [length, setLength] = useState(LENGTHS[1])
  const [style, setStyle] = useState(STYLES[0])
  const [questions, setQuestions] = useState<InterviewQuestion[]>([])
  const [answers, setAnswers] = useState<string[]>([])
  const [draft, setDraft] = useState<InspirationDraft | null>(null)
  const [busy, setBusy] = useState(false)
  const [progress, setProgress] = useState('')
  const [error, setError] = useState<string | null>(null)
  /** v4.3：创建后自动逐章生成全书（生成中心里可暂停/续跑） */
  const [autoGenerate, setAutoGenerate] = useState(true)

  const ideaPrompt = useMemo(
    () => `${idea.trim()}\n\n【创作偏好】类型：${genre}；目标篇幅：约 ${length} 字；风格：${style}`,
    [idea, genre, length, style]
  )

  /* 生成中的后端进度（世界观/人物/分卷/章纲） */
  useEffect(() => {
    if (step !== 'generating') return
    return window.api.onInspirationProgress((e) => setProgress(e.message))
  }, [step])

  const fail = (e: unknown) => setError(e instanceof Error ? e.message : String(e))

  const close = () => {
    if (step === 'generating') window.api.inspirationAbort()
    onClose()
  }

  /* ---- 第一步：生成访谈问题 ---- */
  const startInterview = async () => {
    if (!idea.trim() || busy) return
    setBusy(true)
    setError(null)
    try {
      const r = await window.api.interviewGenerate(ideaPrompt)
      setQuestions(r.questions)
      setAnswers(r.questions.map((q) => (q.dimension === 'length' ? `${length} 字` : '')))
      setStep('interview')
    } catch (e) {
      fail(e)
    } finally {
      setBusy(false)
    }
  }

  const setAnswer = (i: number, value: string) => {
    setAnswers((prev) => prev.map((a, idx) => (idx === i ? value : a)))
  }

  const toggleOption = (i: number, option: string, multi: boolean) => {
    const cur = answers[i] ?? ''
    const parts = cur.split(/[；;]/).map((s) => s.trim()).filter(Boolean)
    if (!multi) {
      setAnswer(i, parts.includes(option) ? '' : option)
      return
    }
    const next = parts.includes(option) ? parts.filter((p) => p !== option) : [...parts, option]
    setAnswer(i, next.join('；'))
  }

  const decideForMe = () => {
    setAnswers((prev) =>
      questions.map((q, i) => {
        const cur = (prev[i] ?? '').trim()
        if (cur) return cur
        if (q.dimension === 'genre') return genre
        if (q.dimension === 'length') return `${length} 字`
        return '由你决定，选择最合适、最吸引读者的方向'
      })
    )
  }

  /* ---- 第二步：生成蓝图 ---- */
  const generateBlueprint = async () => {
    if (busy) return
    setBusy(true)
    setError(null)
    setProgress('正在搭建人物、世界观与分卷章纲…')
    setStep('generating')
    const now = new Date().toISOString()
    const staging: InspirationDraft = {
      id: '',
      stage: 'answered',
      idea: ideaPrompt,
      questions,
      answers,
      fallbackUsed: false,
      blueprint: null,
      volumes: [],
      previewChapter: null,
      activeVolume: 0,
      followupRounds: 0,
      styleCardRef: null,
      sharedWorldIds: [],
      referencePersonaIds: [],
      createdAt: now,
      updatedAt: now
    }
    try {
      // 先落盘草稿：生成中途失败/关闭时可从「继续灵感」找回
      const saved = await saveInspireDraft(staging)
      const result = await window.api.blueprintGenerate(saved, false)
      setDraft(result)
      setStep('review')
    } catch (e) {
      fail(e)
      setStep('interview')
    } finally {
      setBusy(false)
      setProgress('')
    }
  }

  const bp: Blueprint | null = draft?.blueprint ?? draft?.volumes[0]?.blueprint ?? null
  const allChapters = draft?.volumes.length
    ? draft.volumes.flatMap((v) => v.blueprint.chapters)
    : (bp?.chapters ?? [])
  const placeholderCount = allChapters.filter((c) => c.placeholder).length
  const volumeCount = draft?.volumes.length || 1
  const chapterCount = allChapters.length || bp?.chapterCount || 0

  /* ---- 第三步：创建书籍并进入写作页 ---- */
  const createBook = async () => {
    if (!bp || !draft || busy) return
    if (placeholderCount > 0) {
      setError('当前蓝图包含占位章纲，无法直接成书。请改用完整灵感工作台重新生成章节细纲。')
      return
    }
    setBusy(true)
    setError(null)
    setStep('creating')
    try {
      await createBookFromBlueprint(bp, draft)
      onClose()
      // 书籍已创建并打开；后台从第一个空章开始跑现有章级流水线
      if (autoGenerate) {
        const store = useStore.getState()
        // v4.3：向导发起的一键成书，完成后直接打开成品阅读页
        store.setAutoReadOnFinish(true)
        void store.generateAll()
      }
    } catch (e) {
      fail(e)
      setStep('review')
      setBusy(false)
    }
  }

  const toFullWorkshop = async () => {
    // 想法阶段切到完整工作台时，先把当前想法存成草稿，避免输入丢失
    if (!draft && idea.trim()) {
      const now = new Date().toISOString()
      try {
        await saveInspireDraft({
          id: '',
          stage: 'thinking',
          idea: ideaPrompt,
          questions: [],
          answers: [],
          fallbackUsed: false,
          blueprint: null,
          volumes: [],
          previewChapter: null,
          activeVolume: 0,
          followupRounds: 0,
          styleCardRef: null,
          sharedWorldIds: [],
          referencePersonaIds: [],
          createdAt: now,
          updatedAt: now
        })
      } catch {
        /* 草稿上限等失败不阻塞切换 */
      }
    }
    onClose()
    void openInspire().catch(() => {})
  }

  const canCreate = !!bp && placeholderCount === 0 && !busy

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6 backdrop-blur-sm" onClick={close}>
      <div
        onClick={(e) => e.stopPropagation()}
        className="animate-scale flex max-h-[86vh] w-[calc(100vw-2rem)] max-w-[660px] flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--panel)] shadow-[var(--shadow)]"
      >
        {/* 头部 + 状态机 */}
        <div className="shrink-0 border-b border-[var(--border)] px-6 py-4">
          <div className="flex items-start justify-between gap-4">
            <div>
              <h3 className="text-base font-bold">一句话开书</h3>
              <p className="mt-0.5 text-[11px] text-[var(--dim)]">你只提供想法，设定、大纲和写作交给 AI</p>
            </div>
            <button onClick={close} className="rounded px-1 text-sm text-[var(--dim)] hover:text-[var(--text)]" aria-label="关闭">
              ✕
            </button>
          </div>
          <div className="mt-3 flex items-center gap-1.5">
            {STEP_LABEL.map((s, i) => {
              const active = s.key === step
              const done = STEP_LABEL.findIndex((x) => x.key === step) > i
              return (
                <div key={s.key} className="flex flex-1 items-center gap-1.5">
                  <span
                    className={`flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold ${
                      active
                        ? 'bg-[var(--accent)] text-white'
                        : done
                          ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                          : 'bg-[var(--panel2)] text-[var(--dim)]'
                    }`}
                  >
                    {done ? '✓' : i + 1}
                  </span>
                  <span className={`text-[11px] ${active ? 'font-semibold text-[var(--accent)]' : 'text-[var(--dim)]'}`}>
                    {s.label}
                  </span>
                  {i < STEP_LABEL.length - 1 && <span className="h-px flex-1 bg-[var(--border)]" />}
                </div>
              )
            })}
          </div>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
          {error && (
            <div className="mb-4 rounded-xl border border-red-400/40 bg-red-400/10 px-3 py-2 text-xs text-red-400">
              {error}
            </div>
          )}

          {/* 想法 */}
          {step === 'idea' && (
            <div className="space-y-4">
              <div>
                <label className="text-xs font-semibold">用一句话说说你想写的故事</label>
                <textarea
                  autoFocus
                  value={idea}
                  onChange={(e) => setIdea(e.target.value)}
                  rows={4}
                  placeholder="比如：一个能听见旧物记忆的修表匠，被迫卷入一场跨越三十年的灭门真相。"
                  className="mt-2 w-full resize-none rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-4 py-3 text-sm leading-relaxed outline-none transition-all placeholder:text-[var(--dim)] focus:border-[var(--accent)] focus:shadow-[0_0_0_4px_var(--accent-soft)]"
                />
              </div>
              <PresetRow label="类型" options={GENRES} value={genre} onChange={setGenre} />
              <PresetRow label="篇幅" options={LENGTHS} value={length} onChange={setLength} unit="字" />
              <PresetRow label="风格" options={STYLES} value={style} onChange={setStyle} />
              {!hasKey && (
                <p className="text-[11px] text-amber-500">
                  尚未配置 AI，生成会失败。
                  <button
                    onClick={() => {
                      onClose()
                      setView('settings')
                    }}
                    className="ml-1 underline hover:text-amber-400"
                  >
                    去设置
                  </button>
                </p>
              )}
              <div className="flex items-center justify-between pt-1">
                <button onClick={toFullWorkshop} className="text-[11px] text-[var(--dim)] underline hover:text-[var(--accent)]">
                  想自己调整设定？进入完整灵感工作台
                </button>
                <button
                  onClick={() => void startInterview()}
                  disabled={!idea.trim() || busy}
                  className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
                >
                  {busy ? '正在生成问题…' : '下一步：AI 访谈'}
                </button>
              </div>
            </div>
          )}

          {/* 访谈 */}
          {step === 'interview' && (
            <div className="space-y-4">
              <p className="text-xs text-[var(--dim)]">
                AI 根据你的想法准备了 {questions.length} 个问题。可以直接回答，也可以点「帮我决定」交给 AI 定。
              </p>
              {questions.length === 0 && (
                <p className="rounded-xl border border-dashed border-[var(--border)] p-6 text-center text-xs text-[var(--dim)]">
                  本次没有额外问题，可以直接生成故事蓝图。
                </p>
              )}
              {questions.map((q, i) => (
                <div key={q.id || i} className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-3.5">
                  <p className="text-xs font-semibold">
                    {i + 1}. {q.text}
                  </p>
                  {q.options.length > 0 && (
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {q.options.map((opt) => {
                        const picked = (answers[i] ?? '').split(/[；;]/).map((s) => s.trim()).includes(opt)
                        return (
                          <button
                            key={opt}
                            onClick={() => toggleOption(i, opt, q.kind === 'multi')}
                            className={`rounded-lg border px-2.5 py-1 text-[11px] transition-colors ${
                              picked
                                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                                : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
                            }`}
                          >
                            {opt}
                          </button>
                        )
                      })}
                    </div>
                  )}
                  <textarea
                    value={answers[i] ?? ''}
                    onChange={(e) => setAnswer(i, e.target.value)}
                    rows={2}
                    placeholder={q.required ? '建议回答；也可以直接写“由你决定”' : '可跳过'}
                    className="mt-2 w-full resize-none rounded-lg border border-[var(--border)] bg-[var(--panel)] px-3 py-2 text-xs leading-relaxed outline-none focus:border-[var(--accent)]"
                  />
                </div>
              ))}
              <div className="flex items-center justify-between pt-1">
                <button onClick={() => setStep('idea')} className="rounded-lg px-3 py-2 text-xs text-[var(--dim)] hover:bg-[var(--panel2)]">
                  ← 改想法
                </button>
                <div className="flex items-center gap-2">
                  <button
                    onClick={decideForMe}
                    className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]"
                  >
                    帮我决定
                  </button>
                  <button
                    onClick={() => void generateBlueprint()}
                    disabled={busy}
                    className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
                  >
                    生成完整故事
                  </button>
                </div>
              </div>
            </div>
          )}

          {/* 生成中 */}
          {step === 'generating' && (
            <div className="flex flex-col items-center justify-center gap-4 py-16">
              <div className="h-10 w-10 animate-spin rounded-full border-2 border-[var(--accent-soft)] border-t-[var(--accent)]" />
              <p className="text-sm font-semibold">AI 正在搭建你的故事</p>
              <p className="text-xs text-[var(--dim)]">{progress || '正在生成蓝图…'}</p>
              <p className="max-w-sm text-center text-[11px] leading-relaxed text-[var(--dim)]">
                会依次生成核心设定、人物、世界观、分卷与章节细纲；中途失败也会保留已完成部分。
              </p>
              <button
                onClick={() => {
                  window.api.inspirationAbort()
                }}
                className="rounded-lg border border-[var(--border)] px-3 py-1.5 text-xs text-[var(--dim)] hover:text-red-400"
              >
                停止生成
              </button>
            </div>
          )}

          {/* 确认蓝图 */}
          {step === 'review' && bp && (
            <div className="space-y-4">
              <div className="rounded-xl border border-[var(--border)] bg-[var(--panel2)] p-4">
                <h4 className="text-lg font-bold">{bp.title || '未命名故事'}</h4>
                <p className="mt-1 text-xs text-[var(--accent)]">
                  {bp.genre} · {volumeCount} 卷 · {chapterCount} 章 · 约 {formatWords(bp.wordTarget)}
                </p>
                <p className="mt-2 text-xs leading-relaxed text-[var(--dim)]">{bp.premise}</p>
                <div className="mt-3 grid gap-1.5 text-xs">
                  <p>
                    <span className="text-[var(--dim)]">主角：</span>
                    {bp.protagonist}
                  </p>
                  <p>
                    <span className="text-[var(--dim)]">核心冲突：</span>
                    {bp.conflict}
                  </p>
                  <p>
                    <span className="text-[var(--dim)]">基调：</span>
                    {bp.tone}
                  </p>
                </div>
              </div>
              {draft?.volumes.length ? (
                <div className="space-y-1.5">
                  {draft.volumes.map((v, i) => (
                    <div key={v.blueprint.title + i} className="flex items-center justify-between rounded-lg bg-[var(--panel2)] px-3 py-2 text-xs">
                      <span className="truncate">
                        {i + 1}. {v.title}
                      </span>
                      <span className="shrink-0 text-[var(--dim)]">{v.blueprint.chapterCount} 章</span>
                    </div>
                  ))}
                </div>
              ) : null}
              {placeholderCount > 0 && (
                <p className="rounded-xl border border-amber-400/40 bg-amber-400/10 px-3 py-2 text-xs text-amber-500">
                  有 {placeholderCount} 章仍是占位章纲，无法直接开写。请回到完整灵感工作台重新生成章节细纲。
                </p>
              )}
              <div className="flex items-center justify-between pt-1">
                <div className="flex flex-col gap-1.5">
                  <label className="flex cursor-pointer items-center gap-2 text-[11px] text-[var(--dim)]">
                    <input
                      type="checkbox"
                      checked={autoGenerate}
                      onChange={(e) => setAutoGenerate(e.target.checked)}
                      className="h-3.5 w-3.5 accent-[var(--accent)]"
                    />
                    创建后自动生成全书（可随时暂停 / 续跑）
                  </label>
                  <label className="flex cursor-pointer items-center gap-2 text-[11px] text-[var(--dim)]">
                    <input
                      type="checkbox"
                      checked={autoRunPlan}
                      onChange={(e) => setAutoRunPlan(e.target.checked)}
                      className="h-3.5 w-3.5 accent-[var(--accent)]"
                    />
                    生成后自动质检并改写明显矛盾（需已配置 AI）
                  </label>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    onClick={() => setStep('interview')}
                    className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs text-[var(--dim)] hover:text-[var(--accent)]"
                  >
                    ← 返回修改
                  </button>
                  <button
                    onClick={() => void createBook()}
                    disabled={!canCreate}
                    className="btn-grad rounded-xl px-5 py-2 text-sm font-semibold text-white disabled:opacity-40"
                  >
                    {autoGenerate ? '创建并生成全书' : '创建并开始写'}
                  </button>
                </div>
              </div>
            </div>
          )}

          {step === 'review' && !bp && (
            <div className="flex flex-col items-center gap-3 py-10">
              <p className="text-xs text-[var(--dim)]">蓝图为空，请返回重试。</p>
              <button
                onClick={() => setStep('interview')}
                className="rounded-lg border border-[var(--border)] px-3 py-2 text-xs text-[var(--dim)] hover:text-[var(--accent)]"
              >
                ← 返回修改
              </button>
            </div>
          )}

          {step === 'creating' && (
            <div className="flex flex-col items-center justify-center gap-4 py-16">
              <div className="h-10 w-10 animate-spin rounded-full border-2 border-[var(--accent-soft)] border-t-[var(--accent)]" />
              <p className="text-sm font-semibold">正在创建书籍…</p>
              <p className="text-xs text-[var(--dim)]">创建完成后会自动打开写作页</p>
            </div>
          )}
        </div>
      </div>
    </div>
  )
}

function PresetRow({
  label,
  options,
  value,
  onChange,
  unit
}: {
  label: string
  options: string[]
  value: string
  onChange: (v: string) => void
  unit?: string
}) {
  return (
    <div className="flex items-center gap-3">
      <span className="w-8 shrink-0 text-xs text-[var(--dim)]">{label}</span>
      <div className="flex flex-wrap gap-1.5">
        {options.map((opt) => (
          <button
            key={opt}
            onClick={() => onChange(opt)}
            className={`rounded-lg border px-3 py-1.5 text-xs transition-colors ${
              value === opt
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
            }`}
          >
            {opt}
            {unit ?? ''}
          </button>
        ))}
      </div>
    </div>
  )
}

function formatWords(n: number): string {
  if (!n) return '未定'
  return n >= 10000 ? `${Math.round(n / 10000)} 万字` : `${n} 字`
}
