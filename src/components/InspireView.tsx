import { useEffect, useRef, useState } from 'react'
import { useStore } from '../store'
import type {
  Blueprint,
  BlueprintChapter,
  BlueprintRegion,
  BlueprintVolume,
  CostEstimate,
  InspirationDraft,
  InterviewQuestion,
  StyleCardListItem,
  WorldSummary
} from '../shared/types'

/** 新建空白草稿（id/时间戳由后端落盘时补齐） */
const emptyDraft = (): InspirationDraft => ({
  id: '',
  stage: 'thinking',
  idea: '',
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
  createdAt: '',
  updatedAt: ''
})

type Step = 'idea' | 'interview' | 'blueprint'

/** 草稿 stage → 步骤直跳（中断恢复；多卷生成中途被强杀时已有部分卷，也回到蓝图页查看） */
const stageToStep = (d: InspirationDraft): Step => {
  if (d.blueprint && (d.stage === 'blueprinted' || d.volumes.length > 0)) return 'blueprint'
  if (d.stage === 'answered' || d.questions.length > 0) return 'interview'
  return 'idea'
}

const aborted = (e: unknown): boolean => String(e).includes('STOPPED')

/** 钩子类型选项（空 = 不指定） */
const HOOK_OPTIONS = ['悬念反转', '危机', '谜团', '情绪爆点']
const WORLD_KINDS: { value: Blueprint['worldEntries'][number]['kind']; label: string }[] = [
  { value: 'character', label: '人物' },
  { value: 'faction', label: '势力' },
  { value: 'location', label: '地点' },
  { value: 'rule', label: '规则' },
  { value: 'misc', label: '其他' }
]
const CARD_KINDS: { value: Blueprint['cards'][number]['kind']; label: string }[] = [
  { value: 'character', label: '人物卡' },
  { value: 'world', label: '世界观卡' },
  { value: 'plot', label: '情节卡' }
]

const STEP_LABELS: { key: Step; label: string }[] = [
  { key: 'idea', label: '想法' },
  { key: 'interview', label: '访谈' },
  { key: 'blueprint', label: '蓝图' }
]

/** v2.9：分区重生成确认文案（明示覆盖范围；细纲额外明示"恢复预计章数"覆盖手改增删） */
const REGION_LABELS: Record<BlueprintRegion, string> = {
  core: '核心设定',
  world: '世界观',
  volume: '本卷大纲',
  chapters: '章节细纲'
}
const regenConfirmText = (region: BlueprintRegion, chapterCount: number): string => {
  if (region === 'chapters') {
    return `将按预计章数（${chapterCount} 章）重新生成全部章节细纲，覆盖现有内容（含手动增删与修改的章节），其他区保持不变。`
  }
  if (region === 'volume') {
    return `将覆盖当前卷的「本卷大纲」（含手改），其他卷与核心设定保持不变；章节细纲不会自动重跑，重跑可在卷区一键触发。`
  }
  return `将覆盖当前「${REGION_LABELS[region]}」区的内容（含手改），其他区保持不变。`
}

const fieldCls =
  'w-full rounded-xl border border-[var(--border)] bg-[var(--panel2)] px-3.5 py-2 text-sm outline-none transition-all placeholder:text-[var(--dim)] focus:border-[var(--accent)] focus:shadow-[0_0_0_4px_var(--accent-soft)]'

/** 预估 token 展示：≥1 万按「万」压缩 */
const fmtTokens = (n: number) => (n >= 10000 ? `${(n / 10000).toFixed(1)} 万` : String(n))

/** v2.8 灵感工作台：想法 → 访谈 → 蓝图 三阶段向导（草稿全程自动留存，可中断恢复） */
export default function InspireView() {
  const saveInspireDraft = useStore((s) => s.saveInspireDraft)
  const discardInspire = useStore((s) => s.discardInspire)
  const createBookFromBlueprint = useStore((s) => s.createBookFromBlueprint)
  const setView = useStore((s) => s.setView)

  const [draft, setDraft] = useState<InspirationDraft | null>(null)
  const [step, setStep] = useState<Step>('idea')
  const [genQ, setGenQ] = useState(false)
  const [genBp, setGenBp] = useState(false)
  /* v3.2：先生成卷规划，确认后再逐卷生成章纲 */
  const [planFirst, setPlanFirst] = useState(false)
  const [progress, setProgress] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)
  /* v3.0：试写开篇 / 加卷删卷 */
  const [previewRunning, setPreviewRunning] = useState(false)
  const [volumeBusy, setVolumeBusy] = useState(false)
  /* v3.1：蓝图生成成本粗估 */
  const [cost, setCost] = useState<CostEstimate | null>(null)
  const [confirmAction, setConfirmAction] = useState<'discard' | 'regen' | 'renumber' | null>(null)
  /* v2.9：分区重生成（pending=待确认的分区；running=执行中的分区）；v3.0 带目标卷 */
  type RegenTarget = { region: BlueprintRegion; volumeIdx?: number }
  const [confirmRegen, setConfirmRegen] = useState<RegenTarget | null>(null)
  const [regenRegion, setRegenRegion] = useState<BlueprintRegion | null>(null)
  /* v2.9：卷区"细纲基于旧卷梗概"提示条；v3.0 记录具体卷号，避免切卷后误提示 */
  const [staleVolume, setStaleVolume] = useState<number | null>(null)
  /* v2.9：>75 万字一次性提示（可关闭，不阻断） */
  const [bigTargetHint, setBigTargetHint] = useState(true)
  /* v2.9：追问中 */
  const [followupRunning, setFollowupRunning] = useState(false)
  /* v2.9：访谈资产选区（跨书风格卡 + 共享世界观库） */
  const [styleAssets, setStyleAssets] = useState<StyleCardListItem[]>([])
  const [worldAssets, setWorldAssets] = useState<WorldSummary[]>([])
  const [assetsOpen, setAssetsOpen] = useState(false)
  /* v4.7.10：想法页的「文风 / 参考书」「参考人设」独立折叠状态 */
  const [styleOpen, setStyleOpen] = useState(false)
  const [personaOpen, setPersonaOpen] = useState(false)
  const [expandedCh, setExpandedCh] = useState<number | null>(null)
  const [openSections, setOpenSections] = useState<Record<string, boolean>>({ core: true, world: true, volume: true, chapters: true })
  const [chipSel, setChipSel] = useState<Record<number, string[]>>({})
  const [supplements, setSupplements] = useState<Record<number, string>>({})
  const saveTimer = useRef<number | null>(null)

  /** 从恢复的 answers 反推 chips/补充文本（选项可精确匹配的进 chips，其余归入补充框） */
  const restoreChipState = (d: InspirationDraft) => {
    const chips: Record<number, string[]> = {}
    const sups: Record<number, string> = {}
    d.questions.forEach((q, i) => {
      const ans = (d.answers[i] ?? '').trim()
      if (!ans) return
      if (q.kind === 'single' || q.kind === 'multi') {
        const parts = ans.split('；').map((s) => s.trim()).filter(Boolean)
        const sel = parts.filter((p) => q.options.includes(p))
        if (sel.length > 0) {
          chips[i] = sel
          const rest = parts.filter((p) => !q.options.includes(p))
          if (rest.length > 0) sups[i] = rest.join('；')
          return
        }
      }
      sups[i] = ans
    })
    setChipSel(chips)
    setSupplements(sups)
  }

  /* 挂载：以 store 活跃草稿为准恢复（openInspire 已按 id 选定；newInspire → 空白开始） */
  useEffect(() => {
    let cancelled = false
    void (async () => {
      if (!useStore.getState().inspireDraft) {
        // 兜底：直接进入（如刷新）且未指定新建 → 尝试恢复最近草稿
        if (useStore.getState().activeDraftId !== null) {
          await useStore.getState().loadInspireDraft()
        }
      }
      if (cancelled) return
      const d = useStore.getState().inspireDraft
      if (d) {
        setDraft(d)
        setStep(stageToStep(d))
        // BUG-3 配套：恢复草稿时从 answers 反推 chips/补充文本，避免点 chip 丢失原补充
        if (d.questions.length > 0) restoreChipState(d)
      } else {
        setDraft(emptyDraft())
        setStep('idea')
      }
    })()
    return () => {
      cancelled = true
      // v2.9：卸载时清掉挂起的防抖保存——否则卸载后仍会落盘，并把 activeDraftId 改回旧草稿（跨草稿串味）
      if (saveTimer.current) {
        window.clearTimeout(saveTimer.current)
        saveTimer.current = null
      }
    }
  }, [])

  /* 生成进度事件 */
  useEffect(() => {
    return window.api.onInspirationProgress((e) => {
      setProgress(`${e.message}（${e.region}/${e.total}）`)
    })
  }, [])

  /* Esc：先关确认框，再回书架 */
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      if (confirmAction || confirmRegen) {
        setConfirmAction(null)
        setConfirmRegen(null)
        return
      }
      if (!genBp && !genQ && !regenRegion && !followupRunning && !previewRunning && !volumeBusy && !creating) {
        setView('shelf')
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [confirmAction, confirmRegen, genBp, genQ, regenRegion, followupRunning, previewRunning, volumeBusy, creating, setView])

  /* v2.9：进入灵感工作台即加载资产选区（参考书 + 人设 + 共享世界观） */
  useEffect(() => {
    let cancelled = false
    void useStore
      .getState()
      .loadStyleAssets()
      .then(({ styles, worlds }) => {
        if (!cancelled) {
          setStyleAssets(styles)
          setWorldAssets(worlds)
        }
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  /* v3.1：成本预估——步骤切换或字数/卷/章数变化时向后端取一次粗估（纯计算，不触网） */
  const costSig = draft
    ? `${draft.id}|${step}|${draft.volumes.map((v) => v.blueprint.chapterCount).join(',')}|${draft.blueprint?.chapterCount ?? 0}|${draft.answers.join('|')}`
    : ''
  useEffect(() => {
    if (!draft || (step !== 'interview' && step !== 'blueprint')) {
      setCost(null)
      return
    }
    let cancelled = false
    void window.api
      .blueprintCostEstimate(draft)
      .then((r) => {
        if (!cancelled) setCost(r)
      })
      .catch(() => {
        if (!cancelled) setCost(null)
      })
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [costSig])

  /** 保存后把后端补齐的 id/时间戳回填到本地草稿（仅本地 id 为空时回填，防重复建条） */
  const syncSavedId = (saved: InspirationDraft) => {
    setDraft((prev) =>
      prev && !prev.id && saved.id
        ? { ...prev, id: saved.id, createdAt: saved.createdAt, updatedAt: saved.updatedAt }
        : prev
    )
  }

  /** 错误文案归一（Tauri 命令 Err 是字符串；JS 异常取 message） */
  const errText = (e: unknown) => (typeof e === 'string' ? e : ((e as { message?: string } | null)?.message ?? ''))

  /** v2.9：保存失败提示（区分"达上限"与一般写盘失败，不静默吞错） */
  const noticeSaveError = (e: unknown) => {
    const t = errText(e)
    setNotice(t.includes('上限') ? '草稿已达上限 10 个，请先清理不需要的草稿' : '草稿保存失败，请重试')
  }

  /** v2.9：按 id 回读草稿——多草稿下不能用"最近一份"顶替，取错草稿会串味 */
  const readDraftById = async (id: string): Promise<InspirationDraft | null> => {
    const list = await window.api.blueprintDraftList()
    return id ? (list.find((d) => d.id === id) ?? null) : (list[0] ?? null)
  }

  /* 800ms 防抖自动保存；保存后回写后端补齐的 id/时间戳（多草稿 upsert 依赖本地 id）。
     v2.9：生成期间直接短路——否则"整份陈旧草稿"会在 800ms 后覆盖后端刚落盘的分区 */
  const persistDraft = (d: InspirationDraft) => {
    // 生成/分区重生成/试写期间不落盘，避免旧草稿在后台覆盖后端刚写入的结果
    if (genBp || regenRegion !== null || previewRunning) return
    if (saveTimer.current) window.clearTimeout(saveTimer.current)
    saveTimer.current = window.setTimeout(() => {
      saveTimer.current = null
      void saveInspireDraft(d).then(syncSavedId).catch(noticeSaveError)
    }, 800)
  }

  /** 丢弃挂起的防抖保存（生成蓝图/放弃/成书前调用，防止过期草稿覆盖后端状态，BUG-3） */
  const flushSaveTimer = () => {
    if (saveTimer.current) {
      window.clearTimeout(saveTimer.current)
      saveTimer.current = null
    }
  }

  const update = (patch: Partial<InspirationDraft>, immediate = false) => {
    setDraft((prev) => {
      if (!prev) return prev
      const next = { ...prev, ...patch }
      if (immediate) void saveInspireDraft(next).then(syncSavedId).catch(noticeSaveError)
      else persistDraft(next)
      return next
    })
  }

  /* ---- 访谈 ---- */

  const startInterview = async () => {
    if (!draft) return
    flushSaveTimer() // v2.9：先丢弃挂起保存，避免与本次保存并发产生重复/幽灵草稿
    const idea = draft.idea.trim()
    if (!idea) {
      setNotice('请先写下你的想法，一句话就够')
      return
    }
    setGenQ(true)
    setNotice(null)
    try {
      const r = await window.api.interviewGenerate(idea)
      const answers = r.questions.map(() => '')
      const chips: Record<number, string[]> = {}
      r.questions.forEach((q, i) => {
        // 字数题默认推荐 20 万
        if (q.dimension === 'length') {
          chips[i] = ['20 万']
          answers[i] = '20 万'
        }
      })
      const next: InspirationDraft = { ...draft, idea, questions: r.questions, answers, fallbackUsed: r.fallbackUsed, stage: 'thinking' }
      setChipSel(chips)
      setSupplements({})
      setDraft(next)
      setStep('interview')
      void saveInspireDraft(next).then(syncSavedId)
      if (r.fallbackUsed) {
        const why = (r.fallbackReason ?? '模型未返回可用问题').slice(0, 120)
        setNotice(`本次生成遇到点小状况（${why}），已切换为通用问题，直接作答即可`)
      } else if (r.fallbackReason) {
        // 4.7 限流走了备用模型：问题可用，仅提示本次换了模型
        setNotice(r.fallbackReason.slice(0, 120))
      }
    } catch (e) {
      setNotice(aborted(e) ? '已取消，可随时重新开始' : '问题生成失败，请检查设置页的 AI 配置后重试')
    } finally {
      setGenQ(false)
    }
  }

  const composeAnswer = (sel: string[], sup: string): string => [...sel, sup.trim()].filter(Boolean).join('；')

  /** 解析字数题答案为字数（与 Rust parse_word_target 同口径：支持"20 万 / 50万 / 200000 / 30 万字"） */
  const parseWordTarget = (s: string): number => {
    const t = s.replace(/,/g, '').trim()
    const m = t.match(/(\d+(?:\.\d+)?)\s*万/)
    if (m) return Math.round(Number(m[1]) * 10000)
    const n = t.match(/\d+/)
    return n ? Number(n[0]) : 0
  }

  /** 与 Rust words_to_chapters 同口径：ceil(w/2500) clamp(20, 300) */
  const wordsToChapters = (w: number): number => Math.min(300, Math.max(20, Math.ceil(w / 2500)))

  /** 细纲槽位对齐：不足补占位、超出截断（与后端 seed_chapter_slots 同语义；offset 用于全书连续编号） */
  const resizeChapters = (list: BlueprintChapter[], count: number, offset = 0): BlueprintChapter[] =>
    count > list.length
      ? [
          ...list,
          ...Array.from({ length: count - list.length }, (_, k) => ({
            title: `第 ${offset + list.length + k + 1} 章`,
            summary: '（生成失败，点击编辑补充要点）',
            hookType: null,
            placeholder: true
          }))
        ]
      : list.slice(0, count)

  const applyAnswer = (i: number, chips: Record<number, string[]>, sups: Record<number, string>) => {
    const q = draft?.questions[i]
    const bpBefore = draft?.blueprint ?? null
    const prevAnswer = draft?.answers[i] ?? ''
    const nextAnswer = composeAnswer(chips[i] ?? [], sups[i] ?? '')
    // v2.10（P1-1）：蓝图已存在时改字数预期 → 同步 wordTarget 并重算章数。
    // 此前 resolve_word_target 优先取 bp.wordTarget，改答案不生效，与访谈页提示矛盾
    // 注意：副作用（提示条）在 setDraft 之外执行，避免在 state updater 里触发渲染循环
    let recomputed: { w: number; cc: number; changed: boolean } | null = null
    if (q?.dimension === 'length' && bpBefore && nextAnswer !== prevAnswer) {
      const w = parseWordTarget(nextAnswer)
      if (w > 0) {
        const cc = wordsToChapters(w)
        recomputed = { w, cc, changed: cc !== bpBefore.chapterCount }
      }
    }
    setDraft((prev) => {
      if (!prev) return prev
      const answers = [...prev.answers]
      answers[i] = nextAnswer
      let next = { ...prev, answers }
      const bp = prev.blueprint
      if (recomputed && bp && prev.volumes.length > 0) {
        // v3.0 多卷：字数变化需要重新分卷，只更新总字数并提示重新生成，避免单卷章数逻辑污染多卷
        next = { ...next, blueprint: { ...bp, wordTarget: recomputed.w } }
      } else if (recomputed && bp) {
        const { w, cc } = recomputed
        next = {
          ...next,
          blueprint: {
            ...bp,
            wordTarget: w,
            // 章数变化时细纲不再匹配：按新章数补占位/截断（与"重新生成细纲"的槽位语义一致）
            chapters:
              cc > bp.chapters.length
                ? [
                    ...bp.chapters,
                    ...Array.from({ length: cc - bp.chapters.length }, (_, k) => ({
                      title: `第 ${bp.chapters.length + k + 1} 章`,
                      summary: '（生成失败，点击编辑补充要点）',
                      hookType: null,
                      placeholder: true
                    }))
                  ]
                : bp.chapters.slice(0, cc),
            chapterCount: cc
          }
        }
      }
      persistDraft(next)
      return next
    })
    if (recomputed && volumes.length > 0) {
      setNotice(
        `字数预期已更新为 ${recomputed.w >= 10000 ? `${Math.round(recomputed.w / 10000)} 万` : recomputed.w} 字，建议点「全部重新生成」按新字数重新分卷`
      )
    } else if (recomputed?.changed) {
      setStaleVolume(0)
      setNotice(
        `字数预期已更新为 ${recomputed.w >= 10000 ? `${Math.round(recomputed.w / 10000)} 万` : recomputed.w} 字，预计章数调整为 ${recomputed.cc} 章，建议重新生成章节细纲`
      )
    }
  }

  const toggleChip = (i: number, opt: string, multi: boolean) => {
    setChipSel((prev) => {
      const cur = prev[i] ?? []
      const next = multi
        ? cur.includes(opt)
          ? cur.filter((x) => x !== opt)
          : [...cur, opt]
        : cur.includes(opt)
          ? []
          : [opt]
      const merged = { ...prev, [i]: next }
      applyAnswer(i, merged, supplements)
      return merged
    })
  }

  const setSupplement = (i: number, text: string) => {
    setSupplements((prev) => {
      const next = { ...prev, [i]: text }
      applyAnswer(i, chipSel, next)
      return next
    })
  }

  const skipQuestion = (i: number) => {
    // v4.7.6：一次算好跳过后的问题状态，避免用闭包里的旧 chipSel/supplements 覆盖其他题
    const nextChips = { ...chipSel, [i]: [] }
    const nextSups = { ...supplements, [i]: '' }
    setChipSel(nextChips)
    setSupplements(nextSups)
    applyAnswer(i, nextChips, nextSups)
    useStore.getState().showToast('已跳过此题')
  }

  /* ---- 蓝图生成（整体/重新生成共用） ---- */

  const generateBlueprint = async () => {
    if (!draft) return
    flushSaveTimer()
    setGenBp(true)
    setNotice(null)
    setConfirmAction(null)
    setProgress('正在生成蓝图…')
    const staging: InspirationDraft = { ...draft, stage: 'answered' }
    setDraft(staging)
    void saveInspireDraft(staging).then(syncSavedId)
    try {
      const result = await window.api.blueprintGenerate(staging, planFirst)
      setDraft(result)
      setStep('blueprint')
      setExpandedCh(null)
      setStaleVolume(null)
      void saveInspireDraft(result).then(syncSavedId)
      setProgress(null)
      // v3.2：卷规划模式——多卷时停在蓝图页，等用户确认卷名/梗概后再逐卷生成章纲
      if (planFirst && result.volumes.length > 1 && result.stage !== 'blueprinted') {
        setNotice('卷规划已就绪：先确认或修改各卷的卷名与卷梗概，再到「章节细纲」区点「↻ 重新生成」逐卷生成章纲。')
        // 一次性开关：后续「重新生成」应回到完整生成，避免又只停在卷规划
        setPlanFirst(false)
      }
    } catch (e) {
      setProgress(null)
      // 回读后端落盘的部分成果：已有分区则直接回蓝图页查看（按 id 精确回读，避免取到别的草稿）
      const wantId = draft.id || useStore.getState().activeDraftId || ''
      const fresh = await readDraftById(wantId)
      if (fresh && (!draft.id || fresh.id === draft.id)) {
        setDraft(fresh)
        setStep(fresh.blueprint ? 'blueprint' : stageToStep(fresh))
      }
      setNotice(aborted(e) ? '已取消，已完成部分已保留' : '蓝图生成失败，已完成部分已保留，请重试')
    } finally {
      setGenBp(false)
    }
  }

  const abortGenerate = () => {
    window.api.inspirationAbort()
  }

  /* ---- v2.9：分区重生成（仅覆盖目标区，其余区含手改逐字保留） ---- */

  const runRegen = async (target: RegenTarget) => {
    const { region, volumeIdx } = target
    if (!draft?.blueprint) return
    flushSaveTimer()
    setConfirmRegen(null)
    setConfirmAction(null)
    setRegenRegion(region)
    setNotice(null)
    setProgress(`正在重新生成${REGION_LABELS[region]}…`)
    try {
      // core/world 为全书共享，不传卷号；volume/chapters 只作用于当前卷
      const idx = region === 'volume' || region === 'chapters' ? volumeIdx ?? 0 : undefined
      const result = await useStore.getState().regenSection(draft, region, idx)
      setDraft(result)
      // 卷区提示条：重卷完成且细纲未同步重跑 → 显示；细纲重跑完成 → 消除
      if (region === 'volume') setStaleVolume(volumeIdx ?? 0)
      if (region === 'chapters') setStaleVolume((prev) => (prev === (volumeIdx ?? 0) ? null : prev))
      setProgress(null)
    } catch (e) {
      setProgress(null)
      // 回读后端落盘状态：取消/失败时该区已完成部分保留、其余区原样（按 id 精确回读，取错草稿会串味）
      const wantId = draft.id || useStore.getState().activeDraftId || ''
      const fresh = await readDraftById(wantId)
      if (fresh && (!draft.id || fresh.id === draft.id)) setDraft(fresh)
      setNotice(aborted(e) ? '已取消，已完成部分已保留' : '重新生成失败，各区内容已保留，请重试')
    } finally {
      setRegenRegion(null)
    }
  }

  /* ---- v2.9：追问一轮（追加式；降级不中断，既有问题与答案原样保留） ---- */

  const runFollowup = async () => {
    if (!draft) return
    // 前置校验：问题集里有字数预期题但没答 → 先引导补答（没有该题时不拦，避免死路）
    const li = draft.questions.findIndex((q) => q.dimension === 'length')
    if (li >= 0 && !(draft.answers[li] ?? '').trim()) {
      setNotice('请先回答字数预期，再进行追问')
      return
    }
    flushSaveTimer()
    setFollowupRunning(true)
    setNotice(null)
    try {
      const r = await useStore.getState().followUp(draft)
      if (r.degraded) {
        setNotice('追问失败，可直接用当前问题生成蓝图')
      } else {
        const next = useStore.getState().inspireDraft
        if (next) setDraft(next)
      }
    } catch (e) {
      setNotice(aborted(e) ? '已取消，问题原样保留' : '追问失败，可直接用当前问题生成蓝图')
    } finally {
      setFollowupRunning(false)
    }
  }

  /* ---- v2.9：访谈资产选区 ---- */

  const selectStyleCard = (item: StyleCardListItem | null) => {
    update({
      styleCardRef: item ? { bookId: item.bookId, cardId: item.card.id } : null
    })
  }

  const toggleWorldRef = (worldId: string) => {
    if (!draft) return
    const cur = draft.sharedWorldIds
    update({
      sharedWorldIds: cur.includes(worldId) ? cur.filter((x) => x !== worldId) : [...cur, worldId]
    })
  }

  /* v4.7.7：独立人设卡与参考书分开：单选列表排除人设卡，人设卡单独多选 */
  const referenceAssets = styleAssets.filter((s) => s.card.kind !== 'persona')
  const personaAssets = styleAssets.filter((s) => s.card.kind === 'persona')
  const selectedPersonaIds = draft?.referencePersonaIds ?? []

  const togglePersona = (cardId: string) => {
    const cur = draft?.referencePersonaIds ?? []
    update({
      referencePersonaIds: cur.includes(cardId) ? cur.filter((x) => x !== cardId) : [...cur, cardId]
    })
  }

  /** 文风 / 参考书单选（同一时间只挂载一本） */
  const toggleStyleRef = (item: StyleCardListItem) => {
    const active = draft?.styleCardRef?.bookId === item.bookId && draft.styleCardRef?.cardId === item.card.id
    update({ styleCardRef: active ? null : { bookId: item.bookId, cardId: item.card.id } })
  }
  const activeStyleAsset = draft?.styleCardRef
    ? referenceAssets.find(
        (s) => s.bookId === draft.styleCardRef?.bookId && s.card.id === draft.styleCardRef?.cardId
      )
    : null

  /** 所选风格卡已被删除（列表中找不到）→ 预提示"成书时将跳过" */
  const styleCardMissing =
    draft?.styleCardRef != null &&
    !referenceAssets.some((s) => s.bookId === draft.styleCardRef?.bookId && s.card.id === draft.styleCardRef?.cardId)
  /** 所选共享库已被删除 */
  const missingWorldIds = (draft?.sharedWorldIds ?? []).filter((id) => !worldAssets.some((w) => w.meta.id === id))
  /** 所选人设卡已被删除 */
  const missingPersonaIds = selectedPersonaIds.filter((id) => !personaAssets.some((p) => p.card.id === id))

  /** v2.9：分区"重新生成"小按钮（点击弹覆盖确认，再单独重跑该区） */
  const sectionRegenBtn = (region: BlueprintRegion, volumeIdx?: number) => (
    <button
      onClick={() => setConfirmRegen({ region, volumeIdx })}
      disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning || !bp}
      title={`重新生成${REGION_LABELS[region]}（其余内容保持不变）`}
      className="shrink-0 rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40"
    >
      {regenRegion === region ? '生成中…' : '↻ 重新生成'}
    </button>
  )

  /* ---- 蓝图编辑 ---- */

  const bp = draft?.blueprint ?? null
  /* v3.0：volumes 非空 = 多卷模式（与后端契约一致）；核心设定/世界观全书共享，大纲/细纲按卷独立 */
  const volumes = draft?.volumes ?? []
  const multi = volumes.length > 0
  const activeIdx = Math.min(Math.max(draft?.activeVolume ?? 0, 0), Math.max(volumes.length - 1, 0))
  const curVol = multi ? volumes[activeIdx] : null
  const volBp = curVol?.blueprint ?? bp
  // 全书连续编号：当前卷第一章在全书的序号（前面各卷章节数之和）
  const chapterOffset = multi ? volumes.slice(0, activeIdx).reduce((s, v) => s + v.blueprint.chapterCount, 0) : 0
  const totalWords = multi ? volumes.reduce((s, v) => s + v.wordTarget, 0) : (bp?.wordTarget ?? 0)
  const totalChapters = multi ? volumes.reduce((s, v) => s + v.blueprint.chapterCount, 0) : (bp?.chapterCount ?? 0)
  // v4.0.1（R-01）：任一卷存在占位章纲即禁止成书（后端也会拦截）
  const hasPlaceholderChapters = (multi ? volumes.map((v) => v.blueprint.chapters) : [bp?.chapters ?? []]).some((cs) =>
    cs.some((c) => c.placeholder)
  )
  // 重生成确认文案里的章数：细纲区取目标卷章数（多卷时不能拿全书总数）
  const confirmChapterCount =
    confirmRegen?.region === 'chapters'
      ? multi
        ? (volumes[confirmRegen.volumeIdx ?? activeIdx]?.blueprint.chapterCount ?? 0)
        : (bp?.chapterCount ?? 0)
      : (bp?.chapterCount ?? 0)

  const patchBp = (patch: Partial<Blueprint>) => {
    setDraft((prev) => {
      if (!prev?.blueprint) return prev
      const next = {
        ...prev,
        blueprint: {
          ...prev.blueprint,
          ...patch,
          // 手动增删章节时同步章数，避免重生成细纲时被 chapterCount 静默截断；
          // 删空时保留原章数，否则重生成会被后端的 "章数为 0" 防御挡住
          ...(patch.chapters && patch.chapters.length > 0 ? { chapterCount: patch.chapters.length } : {})
        }
      }
      persistDraft(next)
      return next
    })
  }

  /** 当前卷大纲/细纲编辑（单卷模式回落到 core） */
  const patchVolBp = (patch: Partial<Blueprint>) => {
    if (!multi) {
      patchBp(patch)
      return
    }
    setDraft((prev) => {
      if (!prev?.blueprint) return prev
      const idx = Math.min(Math.max(prev.activeVolume ?? 0, 0), prev.volumes.length - 1)
      const nextVols: BlueprintVolume[] = prev.volumes.map((v, i) => {
        if (i !== idx) return v
        // 单卷上限 60 万；0/空值视为未改，避免输入过程中被强制复位
        const wt =
          patch.wordTarget !== undefined && patch.wordTarget > 0
            ? Math.min(600000, patch.wordTarget)
            : undefined
        // 改目标字数 → 重算章数并按新章数补齐/截断细纲；改细纲 → 章数跟随实际条数（删空时保留）
        const chapterCount =
          wt !== undefined
            ? wordsToChapters(wt)
            : patch.chapters && patch.chapters.length > 0
              ? patch.chapters.length
              : v.blueprint.chapterCount
        const volOffset = prev.volumes.slice(0, idx).reduce((s, x) => s + x.blueprint.chapterCount, 0)
        const chapters =
          wt !== undefined
            ? resizeChapters(v.blueprint.chapters, chapterCount, volOffset)
            : patch.chapters ?? v.blueprint.chapters
        return {
          ...v,
          title: patch.volumeTitle ?? v.title,
          summary: patch.volumeSummary ?? v.summary,
          wordTarget: wt ?? v.wordTarget,
          blueprint: {
            ...v.blueprint,
            ...patch,
            chapters,
            chapterCount
          }
        }
      })
      // core 的总字数跟随各卷，保证「全部重新生成」按真实总字数重新分卷
      const total = nextVols.reduce((s, v) => s + v.wordTarget, 0)
      const next = {
        ...prev,
        volumes: nextVols,
        blueprint: { ...prev.blueprint, wordTarget: total }
      }
      persistDraft(next)
      return next
    })
  }

  const patchChapter = (idx: number, patch: Partial<BlueprintChapter>) => {
    const target = volBp
    if (!target) return
    // 用户手写要点后即视为已补充，清除占位标志（仅改标题不代表章纲已完成）
    const cleared = 'summary' in patch ? { placeholder: false } : {}
    patchVolBp({ chapters: target.chapters.map((c, i) => (i === idx ? { ...c, ...patch, ...cleared } : c)) })
  }

  const switchVolume = (idx: number) => {
    if (previewRunning || volumeBusy) return
    setExpandedCh(null)
    setDraft((prev) => {
      if (!prev) return prev
      const next = { ...prev, activeVolume: idx }
      persistDraft(next)
      return next
    })
  }

  const handleAddVolume = async () => {
    if (!draft || previewRunning || genBp || regenRegion !== null || creating) return
    flushSaveTimer()
    setVolumeBusy(true)
    setNotice(null)
    try {
      const result = await useStore.getState().addBlueprintVolume({ ...draft, activeVolume: Math.max(volumes.length, 1) })
      setDraft(result)
      setExpandedCh(null)
    } catch (e) {
      const msg = errText(e)
      setNotice(aborted(e) ? '已取消' : msg || '添加卷失败，请重试')
    } finally {
      setVolumeBusy(false)
    }
  }

  const handleRemoveLastVolume = async () => {
    if (!draft || volumes.length === 0 || previewRunning || genBp || regenRegion !== null || creating) return
    flushSaveTimer()
    setVolumeBusy(true)
    setNotice(null)
    try {
      const result = await useStore.getState().removeLastBlueprintVolume(draft)
      setDraft({ ...result, activeVolume: Math.min(activeIdx, Math.max(result.volumes.length - 1, 0)) })
      setExpandedCh(null)
      setStaleVolume(null)
    } catch (e) {
      const msg = errText(e)
      setNotice(aborted(e) ? '已取消' : msg || '删除卷失败，请重试')
    } finally {
      setVolumeBusy(false)
    }
  }

  /** v3.1：旧草稿章号一键重排（按卷序改为全书连续编号；幂等） */
  const handleMigrateNumbering = async () => {
    if (!draft || genBp || regenRegion !== null || previewRunning || volumeBusy || creating) return
    flushSaveTimer()
    setConfirmAction(null)
    setNotice(null)
    try {
      const result = await useStore.getState().migrateDraftNumbering(draft)
      setDraft(result)
      setNotice('章号已按全书连续编号重排')
    } catch (e) {
      const msg = errText(e)
      setNotice(msg || '章号重排失败，请重试')
    }
  }

  /** v3.1：多卷操作统一入口（插入/排序/合并/跨卷移动），成功后就近选中目标卷 */
  const applyVolumeOp = async (
    fn: (d: InspirationDraft) => Promise<InspirationDraft>,
    nextActive?: (len: number) => number
  ) => {
    if (!draft || previewRunning || genBp || regenRegion !== null || creating || volumeBusy) return
    flushSaveTimer()
    setVolumeBusy(true)
    setNotice(null)
    try {
      const result = await fn(draft)
      const len = result.volumes.length
      const want = nextActive ? nextActive(len) : activeIdx
      setDraft({ ...result, activeVolume: Math.min(Math.max(want, 0), Math.max(len - 1, 0)) })
      setExpandedCh(null)
      setStaleVolume(null)
    } catch (e) {
      const msg = errText(e)
      setNotice(aborted(e) ? '已取消' : msg || '卷操作失败，请重试')
    } finally {
      setVolumeBusy(false)
    }
  }

  const handleInsertVolume = () =>
    applyVolumeOp((d) => useStore.getState().insertBlueprintVolume(d, activeIdx), () => activeIdx + 1)

  const handleMoveVolumeUp = () =>
    applyVolumeOp((d) => useStore.getState().moveBlueprintVolume(d, activeIdx, activeIdx - 1), () => activeIdx - 1)

  const handleMoveVolumeDown = () =>
    applyVolumeOp((d) => useStore.getState().moveBlueprintVolume(d, activeIdx, activeIdx + 1), () => activeIdx + 1)

  const handleMergeVolume = () =>
    applyVolumeOp((d) => useStore.getState().mergeBlueprintVolume(d, activeIdx), (len) => Math.min(activeIdx, len - 1))

  const handleMoveChapter = (chapterIdx: number, direction: number) =>
    applyVolumeOp((d) => useStore.getState().moveBlueprintChapter(d, activeIdx, chapterIdx, direction))

  const handlePreview = async () => {
    if (!draft || genBp || regenRegion !== null || creating || volumeBusy) return
    flushSaveTimer()
    setPreviewRunning(true)
    setNotice(null)
    try {
      const result = await useStore.getState().previewChapter(draft)
      setDraft(result)
    } catch (e) {
      const msg = errText(e)
      setNotice(aborted(e) ? '已取消试写' : msg || '试写失败，可直接创建书籍')
    } finally {
      setPreviewRunning(false)
    }
  }

  /* ---- 成书 ---- */

  const handleCreate = async () => {
    if (!bp || previewRunning || volumeBusy || genBp || regenRegion !== null) return
    flushSaveTimer()
    if (!bp.title.trim()) {
      setNotice('请先填写书名')
      return
    }
    const checkList = multi ? volumes.map((v) => v.blueprint.chapters) : [bp.chapters]
    const emptyVol = checkList.findIndex((cs) => cs.length === 0)
    if (emptyVol >= 0) {
      setNotice(multi ? `第 ${emptyVol + 1} 卷章节细纲不能为空，至少要有一章` : '章节细纲不能为空，至少要有一章')
      return
    }
    // v4.0.1（R-01）：占位章纲必须先补全/生成，避免误创建正式书
    for (let vi = 0; vi < checkList.length; vi++) {
      const ph = checkList[vi].findIndex((c) => c.placeholder)
      if (ph >= 0) {
        if (multi) switchVolume(vi)
        setExpandedCh(ph)
        setNotice(multi ? `第 ${vi + 1} 卷第 ${ph + 1} 章仍是占位章纲，请先生成本卷章纲或手动补充要点` : `第 ${ph + 1} 章仍是占位章纲，请先生成章纲或手动补充要点`)
        return
      }
    }
    for (let vi = 0; vi < checkList.length; vi++) {
      const bad = checkList[vi].findIndex((c) => !c.title.trim() || !c.summary.trim())
      if (bad >= 0) {
        if (multi) switchVolume(vi)
        setExpandedCh(bad)
        setNotice(multi ? `第 ${vi + 1} 卷第 ${bad + 1} 章缺少标题或要点，请补全后再创建` : `第 ${bad + 1} 章缺少标题或要点，请补全后再创建`)
        return
      }
    }
    setCreating(true)
    setNotice(null)
    try {
      await createBookFromBlueprint(bp, draft)
      // 成功后 store 已切到写作视图，本组件随之卸载
    } catch (e) {
      setCreating(false)
      const msg = errText(e)
      setNotice(aborted(e) ? '已取消' : msg || '创建书籍失败，请重试')
    }
  }

  const handleDiscard = async () => {
    setConfirmAction(null)
    flushSaveTimer()
    await discardInspire()
  }

  if (!draft) {
    return (
      <div className="flex h-full items-center justify-center">
        <p className="text-sm text-[var(--dim)]">灵感工作台加载中…</p>
      </div>
    )
  }

  const stepIdx = STEP_LABELS.findIndex((s) => s.key === step)

  return (
    <div className="mx-auto flex h-full max-w-4xl flex-col px-8 py-6">
      {/* 顶栏：返回 + 步骤指示 */}
      <div className="mb-5 flex shrink-0 items-center justify-between">
        <button
          onClick={() => setView('shelf')}
          disabled={genBp || genQ || regenRegion !== null || followupRunning || previewRunning || volumeBusy || creating}
          className="flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)] disabled:opacity-40"
        >
          ← 书架
        </button>
        <div className="flex items-center gap-2">
          {STEP_LABELS.map((s, i) => (
            <div key={s.key} className="flex items-center gap-2">
              <span
                className={`flex h-6 w-6 items-center justify-center rounded-full text-[11px] font-bold transition-colors ${
                  i < stepIdx
                    ? 'bg-[var(--accent)] text-white'
                    : i === stepIdx
                      ? 'bg-[var(--accent-soft)] text-[var(--accent)] ring-1 ring-[var(--accent)]'
                      : 'bg-[var(--panel2)] text-[var(--dim)]'
                }`}
              >
                {i < stepIdx ? '✓' : i + 1}
              </span>
              <span className={`text-xs ${i === stepIdx ? 'font-semibold text-[var(--accent)]' : 'text-[var(--dim)]'}`}>{s.label}</span>
              {i < STEP_LABELS.length - 1 && <span className="mx-1 text-[var(--dim)]">—</span>}
            </div>
          ))}
        </div>
      </div>

      {/* 提示条（降级/取消/校验/错误） */}
      {notice && (
        <div className="animate-fade mb-4 flex shrink-0 items-start justify-between gap-2 rounded-xl border border-amber-400/40 bg-amber-400/10 px-4 py-2.5 text-xs text-amber-500">
          <span>{notice}</span>
          <button onClick={() => setNotice(null)} className="shrink-0 text-[var(--dim)] hover:text-[var(--text)]">
            ✕
          </button>
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto pb-4">
        {/* ================= 阶段一：想法 ================= */}
        {step === 'idea' && (
          <div className="animate-rise">
            <h2 className="text-xl font-bold">你想写一个什么故事？</h2>
            <p className="mt-1.5 text-xs text-[var(--dim)]">一句话就够，比如「末世里我用一家小饭馆温暖所有人」。之后的问题会帮把它细化成完整的开书方案。</p>
            <textarea
              value={draft.idea}
              onChange={(e) => update({ idea: e.target.value })}
              disabled={genQ}
              rows={8}
              autoFocus
              placeholder="用一段话描述你想写的故事…"
              className={`${fieldCls} mt-5 resize-none leading-relaxed`}
            />
            <div className="mt-1.5 text-right text-[11px] tabular-nums text-[var(--dim)]">{draft.idea.trim().length} 字</div>

            {/* v4.7.10：新建书第一步即可选文风 / 参考书 */}
            <section className="mt-5 rounded-2xl border border-[var(--border)] bg-[var(--panel)]">
              <button
                onClick={() => setStyleOpen(!styleOpen)}
                className="flex w-full items-center justify-between px-5 py-3 text-left"
              >
                <span>
                  <span className="text-sm font-bold">✍️ 文风 / 参考书</span>
                  <span className="ml-2 text-[11px] text-[var(--dim)]">
                    {activeStyleAsset ? `已选：${activeStyleAsset.card.name}` : '单选，写作时自动注入文风'}
                  </span>
                </span>
                <span className={`text-xs text-[var(--dim)] transition-transform duration-300 ${styleOpen ? 'rotate-180' : ''}`}>▼</span>
              </button>
              {styleOpen && (
                <div className="border-t border-[var(--border)] px-5 py-4">
                  {referenceAssets.length === 0 ? (
                    <div className="flex items-center justify-between gap-3">
                      <p className="text-[11px] text-[var(--dim)]">还没有文风卡或参考书，可在「参考书」页导入作品拆解</p>
                      <button onClick={() => setView('stylecard')} className="shrink-0 text-[11px] text-[var(--accent)] underline">
                        去参考书页 →
                      </button>
                    </div>
                  ) : (
                    <>
                      <div className="space-y-2">
                        {referenceAssets.map((item) => {
                          const active =
                            activeStyleAsset?.bookId === item.bookId && activeStyleAsset?.card.id === item.card.id
                          const preview = (item.card.prose || item.card.samples?.[0] || item.card.characterSheet || '')
                            .replace(/\s+/g, ' ')
                            .slice(0, 60)
                          return (
                            <button
                              key={`${item.bookId}:${item.card.id}`}
                              onClick={() => toggleStyleRef(item)}
                              className={`flex w-full items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-all ${
                                active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border)] hover:border-[var(--accent)]'
                              }`}
                            >
                              <span
                                className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-full border text-[10px] ${
                                  active ? 'border-[var(--accent)] bg-[var(--accent)] text-white' : 'border-[var(--dim)]'
                                }`}
                              >
                                {active ? '✓' : ''}
                              </span>
                              <span className="min-w-0 flex-1">
                                <span className={`block truncate text-xs font-medium ${active ? 'text-[var(--accent)]' : ''}`}>
                                  {item.card.name}
                                  <span className="ml-1.5 rounded bg-[var(--panel2)] px-1 py-0.5 text-[10px] font-normal text-[var(--dim)]">
                                    {item.card.kind === 'style' ? '文风' : '参考书'}
                                  </span>
                                </span>
                                <span className="mt-0.5 block truncate text-[11px] text-[var(--dim)]">
                                  {preview || '暂无文风样本'}
                                </span>
                              </span>
                            </button>
                          )
                        })}
                      </div>
                      {styleCardMissing && (
                        <p className="mt-2 rounded-lg bg-amber-400/10 px-3 py-2 text-[11px] text-amber-500">
                          已选文风/参考书已被删除，生成时将自动跳过
                        </p>
                      )}
                    </>
                  )}
                </div>
              )}
            </section>

            {/* v4.7.8：新建书第一步即可选用独立人设 */}
            <section className="mt-5 rounded-2xl border border-[var(--border)] bg-[var(--panel)]">
              <button
                onClick={() => setPersonaOpen(!personaOpen)}
                className="flex w-full items-center justify-between px-5 py-3 text-left"
              >
                <span>
                  <span className="text-sm font-bold">🧑 参考人设</span>
                  <span className="ml-2 text-[11px] text-[var(--dim)]">
                    {selectedPersonaIds.length > 0 ? `已选 ${selectedPersonaIds.length} 个` : '可选多个，生成人物卡时参考'}
                  </span>
                </span>
                <span className={`text-xs text-[var(--dim)] transition-transform duration-300 ${personaOpen ? 'rotate-180' : ''}`}>▼</span>
              </button>
              {personaOpen && (
                <div className="border-t border-[var(--border)] px-5 py-4">
                  {personaAssets.length === 0 ? (
                    <div className="flex items-center justify-between gap-3">
                      <p className="text-[11px] text-[var(--dim)]">人设库还是空的，可新建人设卡或从文件导入</p>
                      <button onClick={() => setView('persona')} className="shrink-0 text-[11px] text-[var(--accent)] underline">
                        去人设库 →
                      </button>
                    </div>
                  ) : (
                    <>
                      <div className="space-y-2">
                        {personaAssets.map((item) => {
                          const active = selectedPersonaIds.includes(item.card.id)
                          const preview = (item.card.characterSheet || item.card.characters).replace(/\s+/g, ' ').slice(0, 60)
                          return (
                            <button
                              key={item.card.id}
                              onClick={() => togglePersona(item.card.id)}
                              className={`flex w-full items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-all ${
                                active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border)] hover:border-[var(--accent)]'
                              }`}
                            >
                              <span
                                className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border text-[10px] ${
                                  active ? 'border-[var(--accent)] bg-[var(--accent)] text-white' : 'border-[var(--dim)]'
                                }`}
                              >
                                {active ? '✓' : ''}
                              </span>
                              <span className="min-w-0 flex-1">
                                <span className={`block truncate text-xs font-medium ${active ? 'text-[var(--accent)]' : ''}`}>{item.card.name}</span>
                                <span className="mt-0.5 block truncate text-[11px] text-[var(--dim)]">{preview || '暂无人物档案'}</span>
                              </span>
                            </button>
                          )
                        })}
                      </div>
                      {missingPersonaIds.length > 0 && (
                        <p className="mt-2 rounded-lg bg-amber-400/10 px-3 py-2 text-[11px] text-amber-500">
                          {missingPersonaIds.length} 个已选人设已被删除，生成时将自动跳过
                        </p>
                      )}
                      <button onClick={() => setView('persona')} className="mt-2 text-[11px] text-[var(--accent)] underline">
                        管理人设库 →
                      </button>
                    </>
                  )}
                </div>
              )}
            </section>

            <div className="mt-6 flex items-center justify-between">
              <span className="text-[11px] text-[var(--dim)]">想法会自动留存，随时可以回来改</span>
              <button onClick={() => void startInterview()} disabled={genQ || !draft.idea.trim()} className="btn-grad rounded-xl px-6 py-2.5 text-sm font-semibold text-white disabled:opacity-40">
                {genQ ? '正在生成问题…' : '开始访谈'}
              </button>
            </div>
          </div>
        )}

        {/* ================= 阶段二：访谈 ================= */}
        {step === 'interview' && (
          <div className="animate-rise">
            <div className="flex items-center justify-between">
              <h2 className="text-xl font-bold">回答几个问题，让方案更贴合你的想法</h2>
              <button onClick={() => setStep('idea')} disabled={genBp || followupRunning} className="shrink-0 rounded-xl px-3 py-1.5 text-xs text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)] disabled:cursor-not-allowed disabled:opacity-40">
                ← 改想法
              </button>
            </div>
            <p className="mt-1.5 text-xs text-[var(--dim)]">选择或填写你的偏好；非必答题可以跳过。答案会自动留存。</p>

            <div className="mt-5 space-y-4">
              {draft.questions.map((q, i) => (
                <QuestionCard
                  key={q.id + i}
                  q={q}
                  index={i}
                  chips={chipSel[i] ?? []}
                  supplement={supplements[i] ?? (chipSel[i]?.length ? '' : (draft.answers[i] ?? ''))}
                  disabled={genBp || followupRunning}
                  onToggle={(opt) => toggleChip(i, opt, q.kind === 'multi')}
                  onSupplement={(t) => setSupplement(i, t)}
                  onSkip={() => skipQuestion(i)}
                />
              ))}
            </div>

            {/* v2.9：追问按钮（轮次上限 2，后端双保险强制；降级不中断流程） */}
            {draft.followupRounds < 2 && (
              <div className="mt-5 flex items-center justify-center">
                <button
                  onClick={() => void runFollowup()}
                  disabled={followupRunning || genBp}
                  className="flex items-center gap-2 rounded-xl border border-[var(--border)] px-4 py-2 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40"
                >
                  {followupRunning && <span className="h-3 w-3 animate-spin rounded-full border-2 border-[var(--accent)] border-t-transparent" />}
                  {followupRunning ? '正在生成追问…' : '✦ AI 追问一轮'}
                  {!followupRunning && (
                    <span className="text-[var(--dim)]">（还可追问 {2 - draft.followupRounds} 轮 · 每轮 2~4 题）</span>
                  )}
                </button>
              </div>
            )}

            {/* v2.9：沿用既有文风 / 世界观折叠选区（生成期间冻结，避免选中被后端返回值覆盖） */}
            <section className={`mt-6 rounded-2xl border border-[var(--border)] bg-[var(--panel)] ${genBp ? 'pointer-events-none opacity-60' : ''}`}>
              <button
                onClick={() => setAssetsOpen(!assetsOpen)}
                className="flex w-full items-center justify-between px-5 py-3.5 text-left"
              >
                <span>
                  <span className="text-sm font-bold">沿用参考书 / 世界观</span>
                  <span className="ml-2.5 text-[11px] text-[var(--dim)]">可复用参考书（含文风/结构/剧情/人设）与共享世界观；生成人物卡时会参考所选人设，成书自动挂接</span>
                </span>
                <span className={`text-xs text-[var(--dim)] transition-transform duration-300 ${assetsOpen ? 'rotate-180' : ''}`}>▼</span>
              </button>
              {assetsOpen && (
                <div className="border-t border-[var(--border)] px-5 py-4">
                  {/* 参考书/文风卡单选（含"不使用"） */}
                  <p className="text-xs font-semibold text-[var(--dim)]">参考书 / 文风卡（单选）</p>
                  <div className="mt-2 space-y-2">
                    <button
                      onClick={() => selectStyleCard(null)}
                      className={`flex w-full items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left text-xs transition-all ${
                        draft.styleCardRef == null
                          ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                          : 'border-[var(--border)] text-[var(--dim)] hover:border-[var(--accent)]'
                      }`}
                    >
                      <span className={`h-3.5 w-3.5 rounded-full border ${draft.styleCardRef == null ? 'border-[var(--accent)] bg-[var(--accent)]' : 'border-[var(--dim)]'}`} />
                      不使用
                    </button>
                    {referenceAssets.map((item) => {
                      const active = draft.styleCardRef?.bookId === item.bookId && draft.styleCardRef?.cardId === item.card.id
                      return (
                        <button
                          key={`${item.bookId}-${item.card.id}`}
                          onClick={() => selectStyleCard(item)}
                          className={`flex w-full items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-all ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                              : 'border-[var(--border)] hover:border-[var(--accent)]'
                          }`}
                        >
                          <span className={`h-3.5 w-3.5 shrink-0 rounded-full border ${active ? 'border-[var(--accent)] bg-[var(--accent)]' : 'border-[var(--dim)]'}`} />
                          <span className="min-w-0 flex-1">
                            <span className={`block truncate text-xs font-medium ${active ? 'text-[var(--accent)]' : ''}`}>{item.card.name}</span>
                            <span className="mt-0.5 block truncate text-[11px] text-[var(--dim)]">
                              {item.bookId ? `来自《${item.bookTitle}》` : '来自参考书库'}
                            </span>
                          </span>
                        </button>
                      )
                    })}
                    {styleCardMissing && (
                      <p className="rounded-lg bg-amber-400/10 px-3 py-2 text-[11px] text-amber-500">原资产已删除，成书时将自动跳过</p>
                    )}
                    {referenceAssets.length === 0 && (
                      <p className="text-[11px] text-[var(--dim)]">还没有任何参考书，可在「参考书」页导入作品拆解生成</p>
                    )}
                  </div>

                  {/* v4.7.7：独立参考人设多选（从参考书分离，或人设库直接新建） */}
                  <p className="mt-4 text-xs font-semibold text-[var(--dim)]">参考人设（可多选）</p>
                  <div className="mt-2 space-y-2">
                    {personaAssets.map((item) => {
                      const active = selectedPersonaIds.includes(item.card.id)
                      const preview = (item.card.characterSheet || item.card.characters).replace(/\s+/g, ' ').slice(0, 60)
                      return (
                        <button
                          key={item.card.id}
                          onClick={() => togglePersona(item.card.id)}
                          className={`flex w-full items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-all ${
                            active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border)] hover:border-[var(--accent)]'
                          }`}
                        >
                          <span
                            className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border text-[10px] ${
                              active ? 'border-[var(--accent)] bg-[var(--accent)] text-white' : 'border-[var(--dim)]'
                            }`}
                          >
                            {active ? '✓' : ''}
                          </span>
                          <span className="min-w-0 flex-1">
                            <span className={`block truncate text-xs font-medium ${active ? 'text-[var(--accent)]' : ''}`}>{item.card.name}</span>
                            <span className="mt-0.5 block truncate text-[11px] text-[var(--dim)]">{preview || '暂无人物档案'}</span>
                          </span>
                        </button>
                      )
                    })}
                    {missingPersonaIds.length > 0 && (
                      <p className="rounded-lg bg-amber-400/10 px-3 py-2 text-[11px] text-amber-500">
                        {missingPersonaIds.length} 个已选人设已被删除，生成时将自动跳过
                      </p>
                    )}
                    {personaAssets.length === 0 && (
                      <p className="text-[11px] text-[var(--dim)]">
                        还没有独立人设卡，可在左侧「人设库」页新建、导入，或从参考书提取。
                        <button onClick={() => setView('persona')} className="ml-1 text-[var(--accent)] underline">
                          去人设库 →
                        </button>
                      </p>
                    )}
                  </div>

                  {/* 共享世界观多选 */}
                  <p className="mt-4 text-xs font-semibold text-[var(--dim)]">共享世界观库（可多选）</p>
                  <div className="mt-2 space-y-2">
                    {worldAssets.map((w) => {
                      const active = draft.sharedWorldIds.includes(w.meta.id)
                      return (
                        <button
                          key={w.meta.id}
                          onClick={() => toggleWorldRef(w.meta.id)}
                          className={`flex w-full items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-all ${
                            active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border)] hover:border-[var(--accent)]'
                          }`}
                        >
                          <span
                            className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border text-[10px] ${
                              active ? 'border-[var(--accent)] bg-[var(--accent)] text-white' : 'border-[var(--dim)]'
                            }`}
                          >
                            {active ? '✓' : ''}
                          </span>
                          <span className="min-w-0 flex-1">
                            <span className={`block truncate text-xs font-medium ${active ? 'text-[var(--accent)]' : ''}`}>{w.meta.name}</span>
                            <span className="mt-0.5 block text-[11px] text-[var(--dim)]">{w.entries.length} 条设定</span>
                          </span>
                        </button>
                      )
                    })}
                    {missingWorldIds.length > 0 && (
                      <p className="rounded-lg bg-amber-400/10 px-3 py-2 text-[11px] text-amber-500">
                        {missingWorldIds.length} 个已选共享库已被删除，成书时将自动跳过
                      </p>
                    )}
                    {worldAssets.length === 0 && (
                      <p className="text-[11px] text-[var(--dim)]">还没有共享世界观库，可在左侧「世界观」页创建</p>
                    )}
                  </div>
                </div>
              )}
            </section>

            {/* v2.9：首次生成同样给进度与取消入口（此前只在蓝图页有，首次生成只能干等） */}
            {genBp && (
              <div className="mt-5 flex items-center gap-3 rounded-xl border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-4 py-3">
                <span className="h-3.5 w-3.5 animate-spin rounded-full border-2 border-[var(--accent)] border-t-transparent" />
                <span className="flex-1 text-xs text-[var(--accent)]">{progress ?? '正在生成蓝图…'}</span>
                <button
                  onClick={abortGenerate}
                  className="rounded-lg px-2.5 py-1 text-xs text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]"
                >
                  取消
                </button>
              </div>
            )}

            <div className="mt-6 flex items-center justify-end gap-3">
              <span className="mr-auto flex flex-wrap items-center gap-2 text-[11px] text-[var(--dim)]">
                <span>想调整字数预期？在字数题里直接换选即可</span>
                {cost && (
                  <span className="rounded-full bg-[var(--panel2)] px-2 py-0.5 tabular-nums" title="按卷数/章数粗估，实际以用量统计为准">
                    预估 ~{fmtTokens(cost.promptTokens + cost.completionTokens)} tokens · {cost.calls} 次调用
                  </span>
                )}
              </span>
              <label
                className="flex items-center gap-1.5 text-[11px] text-[var(--dim)]"
                title="多卷长篇建议先确认分卷方向，再逐卷生成章纲，避免一次跑完大量细纲后才发现方向不对"
              >
                <input type="checkbox" checked={planFirst} onChange={(e) => setPlanFirst(e.target.checked)} disabled={genBp} />
                先只生成卷规划
              </label>
              <button
                onClick={() => void generateBlueprint()}
                disabled={genBp || followupRunning || draft.questions.length === 0}
                className="btn-grad rounded-xl px-6 py-2.5 text-sm font-semibold text-white disabled:opacity-40"
              >
                {genBp ? '正在生成蓝图…' : '生成蓝图'}
              </button>
            </div>
          </div>
        )}

        {/* ================= 阶段三：蓝图 ================= */}
        {step === 'blueprint' && bp && (
          <div className={`animate-rise ${genBp || regenRegion !== null || previewRunning || volumeBusy ? 'pointer-events-none select-none' : ''}`}>
            <div className="flex items-center justify-between">
              <h2 className="text-xl font-bold">蓝图已就绪，每一处都可以改</h2>
            </div>
            <p className="mt-1.5 text-xs text-[var(--dim)]">
              预计 {totalChapters} 章 · 约 {totalWords > 0 ? (totalWords / 10000).toFixed(0) : '?'} 万字
              {multi ? ` · 共 ${volumes.length} 卷` : ''} · 每章约 2500 字。改动会自动留存。
              {cost && (
                <span className="ml-2 rounded-full bg-[var(--panel2)] px-2 py-0.5 tabular-nums" title="按卷数/章数粗估，实际以用量统计为准">
                  预估 ~{fmtTokens(cost.promptTokens + cost.completionTokens)} tokens · {cost.calls} 次调用
                </span>
              )}
            </p>
            {multi && bigTargetHint && (
              <div className="mt-2 flex items-center justify-between rounded-xl border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-3.5 py-2 text-xs text-[var(--accent)]">
                <span>本书已分为 {volumes.length} 卷：核心设定与世界观全书共享，卷大纲与细纲按卷独立</span>
                <button onClick={() => setBigTargetHint(false)} className="shrink-0 text-[var(--dim)] hover:text-[var(--text)]">✕</button>
              </div>
            )}
            {!multi && bp.wordTarget > 750000 && bigTargetHint && (
              <div className="mt-2 flex items-center justify-between rounded-xl border border-amber-400/40 bg-amber-400/10 px-3.5 py-2 text-xs text-amber-500">
                <span>预计超过单卷上限，点「全部重新生成」可自动拆分为多卷</span>
                <button onClick={() => setBigTargetHint(false)} className="shrink-0 text-[var(--dim)] hover:text-[var(--text)]">✕</button>
              </div>
            )}

            {/* v3.0：卷 Tab（>1 卷才显示；核心设定/世界观为全书共享） */}
            {multi && (
              <div className="mt-4 flex flex-wrap items-center gap-2 rounded-xl border border-[var(--border)] bg-[var(--panel)] px-3 py-2">
                {volumes.map((v, i) => (
                  <button
                    key={i}
                    onClick={() => switchVolume(i)}
                    className={`rounded-lg px-3 py-1.5 text-xs transition-all ${
                      i === activeIdx
                        ? 'bg-[var(--accent-soft)] font-semibold text-[var(--accent)] ring-1 ring-[var(--accent)]'
                        : 'text-[var(--dim)] hover:bg-[var(--panel2)] hover:text-[var(--text)]'
                    }`}
                  >
                    第 {i + 1} 卷 · {v.title || '未命名'} · {v.blueprint.chapterCount} 章
                  </button>
                ))}
                <span className="ml-auto flex flex-wrap items-center gap-1.5">
                  <button
                    onClick={() => void handleInsertVolume()}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning || volumes.length >= 12}
                    title="在当前卷之后插入一个空卷"
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    ＋ 插入卷
                  </button>
                  <button
                    onClick={() => void handleMoveVolumeUp()}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning || activeIdx === 0}
                    title="本卷上移一位"
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    ↑ 上移
                  </button>
                  <button
                    onClick={() => void handleMoveVolumeDown()}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning || activeIdx >= volumes.length - 1}
                    title="本卷下移一位"
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    ↓ 下移
                  </button>
                  <button
                    onClick={() => void handleMergeVolume()}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning || volumes.length < 2}
                    title="把本卷并入下一卷（末卷则并入上一卷）"
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    ⇢ 合并相邻卷
                  </button>
                  <button
                    onClick={() => void handleAddVolume()}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    ＋ 添加一卷
                  </button>
                  <button
                    onClick={() => void handleRemoveLastVolume()}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-red-400 hover:text-red-400 disabled:opacity-40"
                  >
                    ⋯ 删除末卷
                  </button>
                  <button
                    onClick={() => setConfirmAction('renumber')}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                    title="把各卷「第 N 章」式标题按全书顺序重排为连续编号（内容标题不受影响）"
                    className="rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:opacity-40"
                  >
                    ⇅ 重排章号
                  </button>
                </span>
              </div>
            )}

            {/* 生成中进度条（整体/分区重生成共用；取消已完成部分保留）。pointer-events-auto：父层冻结时仍可点取消 */}
            {(genBp || regenRegion) && (
              <div className="pointer-events-auto mt-4 flex items-center gap-3 rounded-xl border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-4 py-3">
                <span className="h-3.5 w-3.5 animate-spin rounded-full border-2 border-[var(--accent)] border-t-transparent" />
                <span className="flex-1 text-xs text-[var(--accent)]">{progress ?? '正在生成…'}</span>
                <button onClick={abortGenerate} className="rounded-lg px-2.5 py-1 text-xs text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)]">
                  取消
                </button>
              </div>
            )}

            {/* 区一：核心设定 */}
            <Section
              title="核心设定"
              open={openSections.core}
              onToggle={() => setOpenSections((p) => ({ ...p, core: !p.core }))}
              subtitle={multi ? '书名、类型、主角与故事规则 · 全书共享' : '书名、类型、主角与故事规则'}
              action={sectionRegenBtn('core')}
            >
              <div className="grid grid-cols-2 gap-3">
                <Labeled label="书名" required>
                  <input value={bp.title} onChange={(e) => patchBp({ title: e.target.value })} placeholder="书名" className={fieldCls} />
                </Labeled>
                <Labeled label="类型">
                  <input value={bp.genre} onChange={(e) => patchBp({ genre: e.target.value })} placeholder="类型题材" className={fieldCls} />
                </Labeled>
                <Labeled label="一句话梗概">
                  <input value={bp.premise} onChange={(e) => patchBp({ premise: e.target.value })} className={fieldCls} />
                </Labeled>
                <Labeled label="基调文风">
                  <input value={bp.tone} onChange={(e) => patchBp({ tone: e.target.value })} className={fieldCls} />
                </Labeled>
                <Labeled label="主角">
                  <input value={bp.protagonist} onChange={(e) => patchBp({ protagonist: e.target.value })} className={fieldCls} />
                </Labeled>
                <Labeled label="核心冲突">
                  <input value={bp.conflict} onChange={(e) => patchBp({ conflict: e.target.value })} className={fieldCls} />
                </Labeled>
              </div>
              <Labeled label="世界观摘要" className="mt-3">
                <textarea value={bp.worldBrief} onChange={(e) => patchBp({ worldBrief: e.target.value })} rows={2} className={`${fieldCls} resize-none`} />
              </Labeled>
              <Labeled label="故事规则" className="mt-3">
                <textarea value={bp.constitution} onChange={(e) => patchBp({ constitution: e.target.value })} rows={5} className={`${fieldCls} resize-none leading-relaxed`} />
              </Labeled>

              {/* 设定卡 */}
              <div className="mt-4">
                <div className="mb-2 flex items-center justify-between">
                  <span className="text-xs font-semibold text-[var(--dim)]">设定卡（{bp.cards.length} 张）</span>
                  <button
                    onClick={() =>
                      patchBp({
                        cards: [...bp.cards, { kind: 'character', title: '', aliases: [], fields: [{ label: '', value: '' }], notes: null }]
                      })
                    }
                    className="rounded-lg px-2 py-1 text-xs text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)]"
                  >
                    ＋ 加一张卡
                  </button>
                </div>
                <div className="space-y-3">
                  {bp.cards.map((card, ci) => (
                    <div key={ci} className="rounded-xl border border-[var(--border)] p-3">
                      <div className="flex items-center gap-2">
                        <select
                          value={card.kind}
                          onChange={(e) => patchBp({ cards: bp.cards.map((c, i) => (i === ci ? { ...c, kind: e.target.value as typeof c.kind } : c)) })}
                          className="h-8 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-xs outline-none focus:border-[var(--accent)]"
                        >
                          {CARD_KINDS.map((k) => (
                            <option key={k.value} value={k.value}>
                              {k.label}
                            </option>
                          ))}
                        </select>
                        <input
                          value={card.title}
                          onChange={(e) => patchBp({ cards: bp.cards.map((c, i) => (i === ci ? { ...c, title: e.target.value } : c)) })}
                          placeholder="设定名"
                          className="h-8 min-w-0 flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 text-xs outline-none focus:border-[var(--accent)]"
                        />
                        <button
                          onClick={() => patchBp({ cards: bp.cards.filter((_, i) => i !== ci) })}
                          title="删除这张卡"
                          className="h-8 w-8 shrink-0 rounded-lg text-xs text-[var(--dim)] transition-colors hover:bg-red-500/10 hover:text-red-400"
                        >
                          ✕
                        </button>
                      </div>
                      <div className="mt-2 space-y-1.5">
                        {card.fields.map((f, fi) => (
                          <div key={fi} className="flex gap-2">
                            <input
                              value={f.label}
                              onChange={(e) =>
                                patchBp({
                                  cards: bp.cards.map((c, i) =>
                                    i === ci ? { ...c, fields: c.fields.map((x, xi) => (xi === fi ? { ...x, label: e.target.value } : x)) } : c
                                  )
                                })
                              }
                              placeholder="标签"
                              className="h-7 w-24 shrink-0 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-xs outline-none focus:border-[var(--accent)]"
                            />
                            <input
                              value={f.value}
                              onChange={(e) =>
                                patchBp({
                                  cards: bp.cards.map((c, i) =>
                                    i === ci ? { ...c, fields: c.fields.map((x, xi) => (xi === fi ? { ...x, value: e.target.value } : x)) } : c
                                  )
                                })
                              }
                              placeholder="内容"
                              className="h-7 min-w-0 flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-xs outline-none focus:border-[var(--accent)]"
                            />
                            <button
                              onClick={() => patchBp({ cards: bp.cards.map((c, i) => (i === ci ? { ...c, fields: c.fields.filter((_, xi) => xi !== fi) } : c)) })}
                              className="w-6 shrink-0 text-xs text-[var(--dim)] hover:text-red-400"
                            >
                              ✕
                            </button>
                          </div>
                        ))}
                        <button
                          onClick={() => patchBp({ cards: bp.cards.map((c, i) => (i === ci ? { ...c, fields: [...c.fields, { label: '', value: '' }] } : c)) })}
                          className="text-[11px] text-[var(--dim)] transition-colors hover:text-[var(--accent)]"
                        >
                          ＋ 加一行标签
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </Section>

            {/* 区二：世界观 */}
            <Section
              title="世界观"
              open={openSections.world}
              onToggle={() => setOpenSections((p) => ({ ...p, world: !p.world }))}
              subtitle={multi ? '地点、势力、规则等条目 · 全书共享' : '地点、势力、规则等条目'}
              action={sectionRegenBtn('world')}
            >
              {bp.worldEntries.length === 0 ? (
                <p className="rounded-xl border border-dashed border-[var(--border)] px-4 py-5 text-center text-xs text-[var(--dim)]">
                  本区留空，成书不建世界观条目
                </p>
              ) : (
                <div className="space-y-3">
                  {bp.worldEntries.map((entry, ei) => (
                    <div key={ei} className="rounded-xl border border-[var(--border)] p-3">
                      <div className="flex items-center gap-2">
                        <select
                          value={entry.kind}
                          onChange={(e) =>
                            patchBp({ worldEntries: bp.worldEntries.map((x, i) => (i === ei ? { ...x, kind: e.target.value as typeof x.kind } : x)) })
                          }
                          className="h-8 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2 text-xs outline-none focus:border-[var(--accent)]"
                        >
                          {WORLD_KINDS.map((k) => (
                            <option key={k.value} value={k.value}>
                              {k.label}
                            </option>
                          ))}
                        </select>
                        <input
                          value={entry.title}
                          onChange={(e) => patchBp({ worldEntries: bp.worldEntries.map((x, i) => (i === ei ? { ...x, title: e.target.value } : x)) })}
                          placeholder="名称"
                          className="h-8 min-w-0 flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 text-xs outline-none focus:border-[var(--accent)]"
                        />
                        <button
                          onClick={() => patchBp({ worldEntries: bp.worldEntries.filter((_, i) => i !== ei) })}
                          title="删除该条目"
                          className="h-8 w-8 shrink-0 rounded-lg text-xs text-[var(--dim)] transition-colors hover:bg-red-500/10 hover:text-red-400"
                        >
                          ✕
                        </button>
                      </div>
                      <textarea
                        value={entry.content}
                        onChange={(e) => patchBp({ worldEntries: bp.worldEntries.map((x, i) => (i === ei ? { ...x, content: e.target.value } : x)) })}
                        rows={2}
                        placeholder="具体设定"
                        className={`${fieldCls} mt-2 resize-none text-xs`}
                      />
                    </div>
                  ))}
                  <button
                    onClick={() =>
                      patchBp({ worldEntries: [...bp.worldEntries, { kind: 'location', title: '', aliases: [], content: '' }] })
                    }
                    className="rounded-lg px-2 py-1 text-xs text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)]"
                  >
                    ＋ 加一个条目
                  </button>
                </div>
              )}
            </Section>

            {/* 区三：本卷大纲（v2.9：重卷只重出卷名+卷梗概，不动细纲；细纲可一键重跑） */}
            <Section
              title="本卷大纲"
              open={openSections.volume}
              onToggle={() => setOpenSections((p) => ({ ...p, volume: !p.volume }))}
              subtitle={multi ? `第 ${activeIdx + 1} 卷 · 卷名与卷梗概` : '卷名与卷梗概'}
              action={sectionRegenBtn('volume', multi ? activeIdx : undefined)}
            >
              {staleVolume !== null && staleVolume === activeIdx && (
                <div className="mb-3 flex items-center justify-between gap-2 rounded-xl border border-amber-400/40 bg-amber-400/10 px-3.5 py-2 text-xs text-amber-500">
                  <span>细纲基于旧卷梗概，建议重新生成细纲</span>
                  <button
                    onClick={() => setConfirmRegen({ region: 'chapters', volumeIdx: activeIdx })}
                    disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                    className="shrink-0 rounded-lg border border-amber-400/60 px-2.5 py-1 text-[11px] font-medium text-amber-500 transition-colors hover:bg-amber-400/20 disabled:opacity-40"
                  >
                    一键重跑细纲
                  </button>
                </div>
              )}
              <Labeled label="卷名">
                <input
                  value={volBp?.volumeTitle ?? ''}
                  onChange={(e) => patchVolBp({ volumeTitle: e.target.value })}
                  placeholder="第一卷"
                  className={fieldCls}
                />
              </Labeled>
              {multi && (
                <Labeled label="本卷目标字数" className="mt-3">
                  <input
                    type="number"
                    min={50000}
                    max={600000}
                    step={10000}
                    value={curVol?.wordTarget ?? 0}
                    onChange={(e) => patchVolBp({ wordTarget: Number(e.target.value) || 0 })}
                    className={fieldCls}
                  />
                </Labeled>
              )}
              <Labeled label="卷梗概" className="mt-3">
                <textarea
                  value={volBp?.volumeSummary ?? ''}
                  onChange={(e) => patchVolBp({ volumeSummary: e.target.value })}
                  rows={4}
                  className={`${fieldCls} resize-none leading-relaxed`}
                />
              </Labeled>
            </Section>

            {/* 区四：章节细纲 */}
            <Section
              title="章节细纲"
              open={openSections.chapters}
              onToggle={() => setOpenSections((p) => ({ ...p, chapters: !p.chapters }))}
              subtitle={multi ? `第 ${activeIdx + 1} 卷 · ${volBp?.chapters.length ?? 0} 章 · 每条 = 一章` : `${volBp?.chapters.length ?? 0} 章 · 每条 = 一章`}
              action={sectionRegenBtn('chapters', multi ? activeIdx : undefined)}
            >
              {/* v3.2：卷规划确认后生成——章纲仍是占位时给出明确 CTA */}
              {multi &&
                (volBp?.chapters.length ?? 0) > 0 &&
                (volBp?.chapters ?? []).every((c) => c.placeholder) && (
                  <div className="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-3.5 py-2 text-xs text-[var(--accent)]">
                    <span>本卷章纲还是占位：先确认上方卷名/卷梗概，再生成章节细纲</span>
                    <button
                      onClick={() => setConfirmRegen({ region: 'chapters', volumeIdx: activeIdx })}
                      disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                      className="shrink-0 rounded-lg border border-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold transition-colors hover:bg-[var(--accent)] hover:text-white disabled:opacity-40"
                    >
                      ✍️ 生成本卷章纲
                    </button>
                  </div>
                )}
              {(volBp?.chapters.length ?? 0) === 0 ? (
                <p className="rounded-xl border border-dashed border-[var(--border)] px-4 py-5 text-center text-xs text-[var(--dim)]">还没有章节，点下方按钮手动添加</p>
              ) : (
                <div className="space-y-2">
                  {(volBp?.chapters ?? []).map((c, ci) => (
                    <div key={ci} className="rounded-xl border border-[var(--border)] p-2.5">
                      <div className="flex items-center gap-2">
                        <span className="w-16 shrink-0 text-center text-[11px] tabular-nums text-[var(--dim)]">第{chapterOffset + ci + 1}章</span>
                        <input
                          value={c.title}
                          onChange={(e) => patchChapter(ci, { title: e.target.value })}
                          placeholder="章节标题"
                          className="h-8 min-w-0 flex-1 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-2.5 text-xs outline-none focus:border-[var(--accent)]"
                        />
                        <select
                          value={c.hookType ?? ''}
                          onChange={(e) => patchChapter(ci, { hookType: e.target.value === '' ? null : e.target.value })}
                          className="h-8 shrink-0 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-1.5 text-xs outline-none focus:border-[var(--accent)]"
                          title="章末钩子类型"
                        >
                          <option value="">钩子：未指定</option>
                          {HOOK_OPTIONS.map((h) => (
                            <option key={h} value={h}>
                              {h}
                            </option>
                          ))}
                        </select>
                        {multi && (
                          <>
                            <button
                              onClick={() => void handleMoveChapter(ci, -1)}
                              disabled={activeIdx === 0 || genBp || regenRegion !== null || volumeBusy || previewRunning}
                              title="移到上一卷（成为其末章）"
                              className="h-8 w-7 shrink-0 rounded-lg text-[11px] text-[var(--dim)] transition-colors hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-30"
                            >
                              ◀
                            </button>
                            <button
                              onClick={() => void handleMoveChapter(ci, 1)}
                              disabled={activeIdx >= volumes.length - 1 || genBp || regenRegion !== null || volumeBusy || previewRunning}
                              title="移到下一卷（成为其首章）"
                              className="h-8 w-7 shrink-0 rounded-lg text-[11px] text-[var(--dim)] transition-colors hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-30"
                            >
                              ▶
                            </button>
                          </>
                        )}
                        <button
                          onClick={() => setExpandedCh(expandedCh === ci ? null : ci)}
                          title="展开/收起要点"
                          className="h-8 w-8 shrink-0 rounded-lg text-xs text-[var(--dim)] transition-colors hover:bg-[var(--accent-soft)] hover:text-[var(--accent)]"
                        >
                          {expandedCh === ci ? '▲' : '▼'}
                        </button>                        <button
                          onClick={() => patchVolBp({ chapters: (volBp?.chapters ?? []).filter((_, i) => i !== ci) })}
                          title="删除本章"
                          className="h-8 w-8 shrink-0 rounded-lg text-xs text-[var(--dim)] transition-colors hover:bg-red-500/10 hover:text-red-400"
                        >
                          ✕
                        </button>
                      </div>
                      {expandedCh === ci && (
                        <textarea
                          value={c.summary}
                          onChange={(e) => patchChapter(ci, { summary: e.target.value })}
                          rows={3}
                          placeholder="本章剧情要点（事件+推进+小高潮）"
                          className={`${fieldCls} mt-2 resize-none text-xs`}
                        />
                      )}
                    </div>
                  ))}
                </div>
              )}
              <button
                onClick={() => {
                  const list = volBp?.chapters ?? []
                  patchVolBp({ chapters: [...list, { title: '', summary: '', hookType: null, placeholder: false }] })
                  setExpandedCh(list.length)
                }}
                className="mt-3 rounded-lg px-2 py-1 text-xs text-[var(--accent)] transition-colors hover:bg-[var(--accent-soft)]"
              >
                ＋ 加一章
              </button>
            </Section>

            {/* v3.0：试写开篇（不建书，满意后成书自动写入第 1 章） */}
            <Section
              title="试写开篇"
              open={openSections.preview ?? true}
              onToggle={() => setOpenSections((p) => ({ ...p, preview: !(p.preview ?? true) }))}
              subtitle="先看看第 1 章的文风，不建书"
              action={
                <button
                  onClick={() => void handlePreview()}
                  disabled={genBp || regenRegion !== null || creating || previewRunning || volumeBusy}
                  className="shrink-0 rounded-lg border border-[var(--border)] px-2.5 py-1 text-[11px] text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40"
                >
                  {previewRunning ? '试写中…' : draft.previewChapter ? '重新试写' : '试写开篇'}
                </button>
              }
            >
              {draft.previewChapter ? (
                <>
                  <textarea
                    value={draft.previewChapter}
                    onChange={(e) => update({ previewChapter: e.target.value })}
                    rows={12}
                    className={`${fieldCls} resize-none text-xs leading-relaxed`}
                  />
                  <div className="mt-2 flex items-center justify-between text-[11px] text-[var(--dim)]">
                    <span>{draft.previewChapter.trim().length} 字 · 成书时自动写入第 1 章，可继续编辑</span>
                    <button onClick={() => update({ previewChapter: null })} className="text-[var(--dim)] hover:text-red-400">
                      清空
                    </button>
                  </div>
                </>
              ) : (
                <p className="rounded-xl border border-dashed border-[var(--border)] px-4 py-5 text-center text-xs text-[var(--dim)]">
                  点右上「试写开篇」，用第 1 章细纲生成 600~1000 字正文；满意再成书，不满意可以直接创建。
                </p>
              )}
            </Section>

            {/* 底部动作区（v2.9：整体重生成降为次按钮） */}
            <div className="mt-6 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border)] pt-5">
              <button
                onClick={() => setConfirmAction('discard')}
                disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                className="shrink-0 whitespace-nowrap rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)] hover:text-[var(--text)] disabled:opacity-40"
              >
                放弃
              </button>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  onClick={() => setConfirmAction('regen')}
                  disabled={genBp || regenRegion !== null || creating || volumeBusy || previewRunning}
                  className="shrink-0 whitespace-nowrap rounded-xl border border-[var(--border)] px-3 py-2 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40 md:px-4 md:text-sm"
                >
                  ↻ 全部重新生成
                </button>
                <button
                  onClick={() => void handlePreview()}
                  disabled={genBp || regenRegion !== null || creating || previewRunning || volumeBusy}
                  className="shrink-0 whitespace-nowrap rounded-xl border border-[var(--border)] px-3 py-2 text-xs text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] disabled:cursor-not-allowed disabled:opacity-40 md:px-4 md:text-sm"
                >
                  {previewRunning ? '试写中…' : '试写开篇'}
                </button>
                <button onClick={() => void handleCreate()} disabled={genBp || regenRegion !== null || creating || previewRunning || volumeBusy || !bp.title.trim() || hasPlaceholderChapters} title={hasPlaceholderChapters ? '仍有占位章纲，请先生成或补充要点' : undefined} className="btn-grad shrink-0 whitespace-nowrap rounded-xl px-5 py-2.5 text-sm font-semibold text-white disabled:opacity-40 md:px-8">
                  {creating ? '正在创建…' : hasPlaceholderChapters ? '请先补全章纲' : '创建这本书'}
                </button>
              </div>
            </div>
          </div>
        )}
      </div>

      {/* 确认弹窗（放弃 / 全部重新生成 / 分区重新生成） */}
      {(confirmAction || confirmRegen) && (
        <div className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm" onClick={() => { setConfirmAction(null); setConfirmRegen(null) }}>
          <div className="animate-scale w-[calc(100vw-2rem)] max-w-[380px] rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-5 shadow-[var(--shadow)] md:p-6" onClick={(e) => e.stopPropagation()}>
            {confirmAction === 'discard' ? (
              <>
                <h3 className="text-base font-bold">放弃这个灵感？</h3>
                <p className="mt-2 text-xs text-[var(--dim)]">这个草稿会被删除（其他草稿不受影响），此操作无法撤销。</p>
                <div className="mt-5 flex justify-end gap-2.5">
                  <button onClick={() => setConfirmAction(null)} className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)]">
                    再想想
                  </button>
                  <button onClick={() => void handleDiscard()} className="rounded-xl bg-red-500 px-4 py-2 text-sm font-semibold text-white transition-opacity hover:opacity-90">
                    放弃
                  </button>
                </div>
              </>
            ) : confirmAction === 'regen' ? (
              <>
                <h3 className="text-base font-bold">全部重新生成？</h3>
                <p className="mt-2 text-xs text-[var(--dim)]">将覆盖当前蓝图的全部内容（含手改），生成完成后可直接再编辑。</p>
                <div className="mt-5 flex justify-end gap-2.5">
                  <button onClick={() => setConfirmAction(null)} className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)]">
                    取消
                  </button>
                  <button onClick={() => void generateBlueprint()} className="btn-grad rounded-xl px-4 py-2 text-sm font-semibold text-white">
                    全部重新生成
                  </button>
                </div>
              </>
            ) : confirmAction === 'renumber' ? (
              <>
                <h3 className="text-base font-bold">重排章号？</h3>
                <p className="mt-2 text-xs leading-relaxed text-[var(--dim)]">
                  将把各卷中「第 N 章」式标题按全书顺序重排为连续编号；不带编号的内容标题保持不变。可重复执行，已连续时不会改动。
                </p>
                <div className="mt-5 flex justify-end gap-2.5">
                  <button onClick={() => setConfirmAction(null)} className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)]">
                    取消
                  </button>
                  <button onClick={() => void handleMigrateNumbering()} className="btn-grad rounded-xl px-4 py-2 text-sm font-semibold text-white">
                    重排章号
                  </button>
                </div>
              </>
            ) : (
              <>
                <h3 className="text-base font-bold">重新生成「{confirmRegen ? REGION_LABELS[confirmRegen.region] : ''}」？</h3>
                <p className="mt-2 text-xs leading-relaxed text-[var(--dim)]">
                  {confirmRegen ? regenConfirmText(confirmRegen.region, confirmChapterCount) : ''}
                </p>
                <div className="mt-5 flex justify-end gap-2.5">
                  <button onClick={() => setConfirmRegen(null)} className="rounded-xl px-4 py-2 text-sm text-[var(--dim)] transition-colors hover:bg-[var(--panel2)]">
                    取消
                  </button>
                  <button onClick={() => void runRegen(confirmRegen!)} className="btn-grad rounded-xl px-4 py-2 text-sm font-semibold text-white">
                    重新生成
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  )
}

/* ---------- 子组件 ---------- */

/** 访谈问题卡：chips 单/多选 + 文本补充 + 跳过 */
function QuestionCard({
  q,
  index,
  chips,
  supplement,
  disabled,
  onToggle,
  onSupplement,
  onSkip
}: {
  q: InterviewQuestion
  index: number
  chips: string[]
  supplement: string
  /** 蓝图生成期间冻结输入，防止防抖保存覆盖后端已落盘分区（BUG-3） */
  disabled?: boolean
  onToggle: (opt: string) => void
  onSupplement: (text: string) => void
  onSkip: () => void
}) {
  const multi = q.kind === 'multi'
  return (
    <div className="animate-rise rounded-2xl border border-[var(--border)] bg-[var(--panel)] p-4" style={{ animationDelay: `${index * 0.04}s` }}>
      <div className="flex items-start justify-between gap-2">
        <p className="text-sm font-medium">
          <span className="mr-2 text-[var(--accent)]">{index + 1}.</span>
          {q.text}
        </p>
        {q.required ? (
          <span className="shrink-0 rounded-full bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">必答</span>
        ) : (
          <button
            onClick={onSkip}
            disabled={disabled}
            title="跳过此题"
            className="min-h-8 shrink-0 rounded-lg border border-[var(--border)] bg-[var(--panel2)] px-3 py-1.5 text-[11px] font-medium text-[var(--dim)] transition-colors hover:border-[var(--accent)] hover:text-[var(--accent)] active:bg-[var(--accent-soft)] disabled:cursor-not-allowed disabled:opacity-40"
          >
            跳过
          </button>
        )}
      </div>
      {(q.kind === 'single' || q.kind === 'multi') && q.options.length > 0 && (
        <div className="mt-3 flex flex-wrap gap-2">
          {q.options.map((opt) => {
            const active = chips.includes(opt)
            return (
              <button
                key={opt}
                onClick={() => onToggle(opt)}
                disabled={disabled}
                className={`rounded-full px-3 py-1.5 text-xs transition-all duration-200 disabled:cursor-not-allowed disabled:opacity-50 ${
                  active
                    ? 'bg-[var(--accent)] text-white shadow-[0_2px_8px_var(--accent-soft)]'
                    : 'border border-[var(--border)] bg-[var(--panel2)] text-[var(--dim)] hover:border-[var(--accent)] hover:text-[var(--accent)]'
                }`}
              >
                {opt}
              </button>
            )
          })}
        </div>
      )}
      <input
        value={supplement}
        onChange={(e) => onSupplement(e.target.value)}
        disabled={disabled}
        placeholder="补充说明（可留空）"
        className={`${fieldCls} mt-3 h-9 text-xs disabled:opacity-50`}
      />
    </div>
  )
}

/** 蓝图可折叠分区卡（v2.9：action = 区头右侧"重新生成"小按钮） */
function Section({
  title,
  subtitle,
  open,
  onToggle,
  action,
  children
}: {
  title: string
  subtitle?: string
  open: boolean
  onToggle: () => void
  action?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <section className="mt-5 rounded-2xl border border-[var(--border)] bg-[var(--panel)]">
      <div className="flex items-center justify-between px-5 py-3.5">
        <button onClick={onToggle} className="flex min-w-0 flex-1 items-center justify-between text-left">
          <span>
            <span className="text-sm font-bold">{title}</span>
            {subtitle && <span className="ml-2.5 text-[11px] text-[var(--dim)]">{subtitle}</span>}
          </span>
          <span className={`ml-3 shrink-0 text-xs text-[var(--dim)] transition-transform duration-300 ${open ? 'rotate-180' : ''}`}>▼</span>
        </button>
        {action}
      </div>
      {open && <div className="border-t border-[var(--border)] px-5 py-4">{children}</div>}
    </section>
  )
}

/** 带标签的字段容器 */
function Labeled({ label, required, className, children }: { label: string; required?: boolean; className?: string; children: React.ReactNode }) {
  return (
    <label className={`block ${className ?? ''}`}>
      <span className="mb-1.5 block text-[11px] font-medium text-[var(--dim)]">
        {label}
        {required && <span className="ml-1 text-[var(--accent)]">*</span>}
      </span>
      {children}
    </label>
  )
}
