import { create } from 'zustand'
import tauriApi from './api/tauri'
import type {
  AiMode,
  BackupSettings,
  Blueprint,
  BlueprintRegion,
  BookAnalysis,
  BookMeta,
  BudgetOverview,
  CardKind,
  CharacterRelation,
  CharacterState,
  ExportOptions,
  ForeshadowItem,
  FollowupResult,
  HooksConfig,
  InspirationDraft,
  KnowledgeItem,
  LintFinding,
  LlmConfig,
  OutlineItem,
  PipelineConfig,
  PipelineStageEvent,
  RefAskResult,
  RefIndexMeta,
  RevisionItemState,
  RevisionPlan,
  RevisionProgressEvent,
  SettingCard,
  Story,
  StoryBible,
  StorySeed,
  StyleCard,
  StyleCardListItem,
  StyleCardRef,
  StyleAnalyzeMode,
  Theme,
  TrashChapter,
  WorldSummary
} from './shared/types'
import { matchCards, matchKnowledge } from './shared/inject'

/** 编辑器防抖保存间隔（ms） */
const AUTOSAVE_DELAY = 800

/** v4.3：章节字数兜底线（低于此值视为偏短；流水线会尝试自动补写） */
const MIN_CHAPTER_WORDS = 1200

/** v3.2：故事圣经空壳（旧书缺省字段时兜底） */
export const EMPTY_BIBLE: StoryBible = {
  logline: '',
  theme: '',
  tone: '',
  protagonistArc: '',
  worldRules: '',
  mainConflict: '',
  taboo: '',
  notes: ''
}

/** 性能实测书 id（仅设置页「性能实测」使用，书架列表不展示） */
const PERF_BOOK_ID = 'perf-test-book'

export type View =
  | 'shelf'
  | 'write'
  | 'setting'
  | 'knowledge'
  | 'outline'
  | 'bible'
  | 'stats'
  | 'settings'
  | 'foreshadow'
  | 'inspiration'
  | 'characters'
  | 'storymap'
  | 'audit'
  | 'analysis'
  | 'stylecard'
  | 'persona'
  | 'refindex'
  | 'revision'
  | 'world'
  | 'inspire'
  | 'read'

/** 流水线日志条目 */
export interface PipelineLogEntry {
  stage: string
  message: string
  at: string
}

/** v4.3：选区改写（润色/扩写）的待确认结果 */
export interface AiPreview {
  mode: AiMode
  text: string
  /** 生成前的正文快照（采用时按此重算替换，避免生成期间编辑导致偏移） */
  base: string
  selStart: number
  selEnd: number
}

interface State {
  theme: Theme
  books: BookMeta[]
  story: Story | null
  chapterId: string | null
  chapterTitle: string
  content: string
  savedContent: string
  saving: boolean
  /** v4.4：记忆维护进行中（单章/全书补全/自动维护共用） */
  memoryBusy: boolean
  lastSavedAt: string | null
  /** 编辑器标题输入的本地草稿（回车/失焦时落盘） */
  titleDraft: string
  /** 当前导航视图 */
  view: View
  /** 沉浸写作模式：隐藏导航栏/侧栏/AI 面板 */
  focusMode: boolean
  /** 正文字号（px） */
  fontSize: number
  /** v4.3：导航模式——simple 只留核心入口（面向普通用户），pro 展示全部功能 */
  uiMode: 'simple' | 'pro'
  /** LLM 本地配置 */
  config: LlmConfig | null
  /** AI 流式状态 */
  aiMode: AiMode | null
  aiRunning: boolean
  aiBuffer: string
  aiError: string | null
  /** v3.0：上次流式输出被截断（UI 提示"可再点一次"） */
  aiTruncated: boolean
  /** v4.3：润色/扩写候选结果——生成完不直接写入正文，先 diff 预览再采用 */
  aiPreview: AiPreview | null
  /** 编辑器光标与选区（AI 插入定位用） */
  cursorPos: number
  selStart: number | null
  selEnd: number | null
  /** 一次性生成进行中（设定卡/故事宪法的 AI 草稿） */
  genLoading: boolean
  /** 上一次续写实际注入的设定卡标题（UI 展示用） */
  lastInjected: string[]
  /** 上一次续写实际拉取的知识条目标题（UI 展示用） */
  lastInjectedKb: string[]
  /* ----- v2：流水线 ----- */
  /** 最近一条 pipeline://stage 事件 */
  pipelineStage: PipelineStageEvent | null
  /** 流水线阶段日志（倒序） */
  pipelineLog: PipelineLogEntry[]
  /** 伏笔扫描中 */
  fsScanning: boolean
  /* ----- v2.1：人物状态机 ----- */
  /** 当前书的人物状态表 */
  characterStates: CharacterState[]
  /** v4.1：当前书的人物关系（故事地图用） */
  characterRelations: CharacterRelation[]
  /* ----- v2.1：钩子挑选卡 ----- */
  /** 挑选卡对应的章节（流水线完成时自动设置；也可从章详情指定） */
  hookPickerChapterId: string | null
  /** 挑选卡是否展开（"稍后再挑"收起，可随时重新打开） */
  hookPickerVisible: boolean
  /* ----- v2.2：全书一致性审计 ----- */
  auditRunning: boolean
  /** 审计批次进度（audit://progress） */
  auditProgress: { batch: number; totalBatches: number } | null
  /** 审计错误（STOPPED 中断不算错误） */
  auditError: string | null
  /* ----- v2.2：章节历史版本面板 ----- */
  /** 面板对应的章节 id（null = 关闭） */
  historyChapterId: string | null
  /* ----- v2.3：书籍分析 ----- */
  analysisRunning: boolean
  /** 分析块进度（analysis://progress） */
  analysisProgress: { chunk: number; totalChunks: number } | null
  /** 分析错误（STOPPED 中断不算错误） */
  analysisError: string | null
  /** 最近一次分析报告 */
  analysisReport: BookAnalysis | null
  /* ----- v2.4：拆书风格卡 / 每日写作目标 ----- */
  /** 书籍的全部风格卡（打开书时加载） */
  stylecards: StyleCard[]
  /** 拆书任务运行中 */
  styleRunning: boolean
  /** 拆书进度（stylecard://progress） */
  styleProgress: { current: number; total: number; phase: 'map' | 'reduce' } | null
  /** 拆书错误（STOPPED 中断不算错误） */
  styleError: string | null
  /* ----- v4.7：长书拆解 ----- */
  /** 已建立的长书索引（按更新时间倒序） */
  refIndexes: RefIndexMeta[]
  /** 索引任务运行中 */
  refIndexRunning: boolean
  /** 索引进度（refindex://progress） */
  refIndexProgress: { current: number; total: number } | null
  /** 索引错误 */
  refIndexError: string | null
  /** 当前选中的索引 id（问答面板） */
  activeRefIndexId: string | null
  /** 问答结果 */
  refAnswer: RefAskResult | null
  /** 问答请求中 */
  refAsking: boolean
  /** 全局每日写作目标字数（0 = 未设置；来自 config.json dailyGoal） */
  dailyGoal: number
  /** v2.10：预算总览（启动/设置变更/任务结束后刷新；null = 未加载） */
  budget: BudgetOverview | null
  /** v2.10：同步盘提示（一次性横幅；null = 不显示） */
  syncHint: string | null
  /** v2.10：自动归档结果提示（一次性；null = 不显示） */
  autoArchiveMsg: string | null
  /** v4.3：全局轻提示（如「未选中任何作品」），2.6s 自动消失 */
  toast: string | null
  /* ----- v2.7：备份管理/提醒 ----- */
  /** 备份设置（config.json；启动时加载） */
  backupSettings: BackupSettings | null
  /** 备份提醒条「本会话隐藏」（× 关闭后置 true，不持久化） */
  backupReminderHidden: boolean
  /* ----- v2.5：全书改稿指令 ----- */
  /** 书籍的全部改稿计划（打开书时加载，按 createdAt 倒序） */
  revisionPlans: RevisionPlan[]
  /** 当前正在查看/执行的计划 id */
  activeRevisionId: string | null
  /** 改稿分析中（analyze_revision 单次 LLM 调用） */
  revisionAnalyzing: boolean
  /** 改稿执行中（run_revision 后台任务） */
  revisionRunning: boolean
  /** 执行进度（revision://progress） */
  revisionProgress: RevisionProgressEvent | null
  /** 改稿错误（STOPPED 中断不算错误） */
  revisionError: string | null
  /* ----- v2.5：一致性 lint 本地筛查 ----- */
  /** 本地筛查产物（零 LLM，规则扫描） */
  lintFindings: LintFinding[]
  /** 本地筛查运行中 */
  lintRunning: boolean
  /** 本地筛查错误 */
  lintError: string | null
  /** 正在做 AI 复核的项（key = `${rule}#${chapterIdx}#${character}`） */
  lintReviewing: string | null
  /** AI 复核结论（key 同上 → { verdict, reason, suggestion }） */
  lintReviews: Record<string, { verdict: string; reason: string; suggestion: string }>
  /* ----- v4.3：生成完成后的自动质检 ----- */
  autoQuality: AutoQualityState | null
  /** v4.3：执行计划开关——开启后质检问题自动批准并立即改写（本地偏好，跨书保留） */
  autoRunPlan: boolean
  /** v4.3：自动质检触发的改稿计划 id（生成中心据此展示改写进度；null = 无） */
  autoRevisionPlanId: string | null
  /* ----- v2.8：灵感模式（v2.9 多草稿） ----- */
  /** 当前灵感草稿（blueprints.json 多草稿中的活跃一份；null = 无进行中草稿） */
  inspireDraft: InspirationDraft | null
  /** v2.9：草稿列表（按更新时间降序；书架弹窗用） */
  inspireDrafts: InspirationDraft[]
  /** v2.9：当前活跃草稿 id（null = 新建未落盘） */
  activeDraftId: string | null
  /** 拉取灵感草稿列表（书架挂载时调用，决定草稿入口是否显示） */
  loadInspireDraft(): Promise<void>
  /** 打开灵感工作台（传 id 恢复指定草稿；不传恢复最近一份，无草稿空白开始） */
  openInspire(id?: string): Promise<void>
  /** v2.9：新建空白草稿（已有草稿不覆盖，保存时由后端补 id 并 upsert） */
  newInspire(): void
  /** 更新并落盘灵感草稿（组件侧自行 800ms 防抖）；返回后端补齐 id/时间戳的规范草稿 */
  saveInspireDraft(draft: InspirationDraft): Promise<InspirationDraft>
  /** v2.9.6：删除指定草稿（书架弹窗用；删除活跃草稿时同步清空工作台状态） */
  deleteInspireDraft(id: string): Promise<void>
  /** v2.9.6：立即落盘挂起的大纲改动（切书/生成/关闭前调用） */
  flushOutline(): Promise<void>
  /** 放弃当前灵感（只删活跃草稿 + 回书架，其余草稿保留） */
  discardInspire(): Promise<void>
  /** 蓝图确认成书 → 自动打开新书进入写作视图（v2.9 透传资产参数，成书后只删对应草稿） */
  createBookFromBlueprint(blueprint: Blueprint, draft?: InspirationDraft | null): Promise<void>
  /** v2.9：蓝图分区单独重新生成（其余区含手改逐字保留）；v3.0 多卷传 volumeIdx */
  regenSection(draft: InspirationDraft, region: BlueprintRegion, volumeIdx?: number): Promise<InspirationDraft>
  /** v3.0：试写开篇（不建书） */
  previewChapter(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.0：追加一卷 / 删除末卷（灵感蓝图多卷） */
  addBlueprintVolume(draft: InspirationDraft): Promise<InspirationDraft>
  removeLastBlueprintVolume(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.1：旧草稿章号一键重排（按卷序改为全书连续编号） */
  migrateDraftNumbering(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.1：多卷生产力（插入/排序/合并/跨卷移动） */
  insertBlueprintVolume(draft: InspirationDraft, afterIdx: number): Promise<InspirationDraft>
  moveBlueprintVolume(draft: InspirationDraft, from: number, to: number): Promise<InspirationDraft>
  mergeBlueprintVolume(draft: InspirationDraft, idx: number): Promise<InspirationDraft>
  moveBlueprintChapter(draft: InspirationDraft, fromVol: number, chapterIdx: number, direction: number): Promise<InspirationDraft>
  /** v2.9：追问一轮（degraded=true 表示降级，既有问题不变） */
  followUp(draft: InspirationDraft): Promise<FollowupResult>
  /** v2.9：加载访谈页资产选区（跨书风格卡 + 共享世界观库） */
  loadStyleAssets(): Promise<{ styles: StyleCardListItem[]; worlds: WorldSummary[] }>

  setTheme(theme: Theme): void
  setView(view: View): void
  /** v4.3：弹一条全局轻提示（自动消失） */
  showToast(msg: string): void
  /** v4.3：切换导航模式（普通/专业） */
  setUiMode(mode: 'simple' | 'pro'): void
  setFocusMode(on: boolean): void
  setFontSize(px: number): void
  loadConfig(): Promise<void>
  saveConfig(config: LlmConfig): Promise<void>
  setCursor(pos: number): void
  setSelection(start: number | null, end: number | null): void
  runAi(mode: AiMode, instruction?: string): Promise<void>
  stopAi(): void
  /** v4.3：采用选区改写候选（按生成前快照替换回正文） */
  applyAiPreview(): void
  /** v4.3：放弃选区改写候选 */
  discardAiPreview(): void
  /* ----- 设定库 ----- */
  aiDraftCard(kind: CardKind, prompt: string): Promise<Omit<SettingCard, 'id' | 'updatedAt'> | null>
  aiDraftConstitution(prompt: string): Promise<string | null>
  upsertCard(card: SettingCard): Promise<void>
  deleteCard(id: string): Promise<void>
  setConstitution(text: string): Promise<void>
  /* ----- 知识库 ----- */
  aiDraftKnowledge(prompt: string): Promise<Pick<KnowledgeItem, 'title' | 'aliases' | 'content'> | null>
  upsertKnowledge(item: KnowledgeItem): Promise<void>
  deleteKnowledge(id: string): Promise<void>
  /* ----- 灵感 → 大纲 ----- */
  aiDraftQuestions(idea: string): Promise<string[]>
  aiDraftSeed(idea: string, answers: { question: string; answer: string }[]): Promise<StorySeed | null>
  aiDraftOutline(count: number): Promise<OutlineItem[]>
  aiRewriteOutlineItem(item: OutlineItem, instruction: string): Promise<OutlineItem | null>
  setSeed(seed: StorySeed | null): Promise<void>
  setOutline(items: OutlineItem[]): Promise<void>
  /* ----- v3.2：故事圣经 + 全书/本卷大纲 ----- */
  setBible(patch: Partial<StoryBible>): Promise<void>
  setBookOutline(text: string): Promise<void>
  setVolumeOutline(volumeId: string, text: string): Promise<void>
  /* ----- v2：大纲项钩子类型 ----- */
  setOutlineHookType(itemId: string, hookType: OutlineItem['hookType']): Promise<void>
  /* ----- v2：流水线配置（书级） ----- */
  updatePipeline(patch: Partial<PipelineConfig>): Promise<void>
  /* ----- v4.4：记忆自动维护 ----- */
  /** 刷新当前章记忆（默认连同人物状态一起更新） */
  refreshCurrentMemory(updateCharacters?: boolean): Promise<void>
  /** v4.4：更新全书各卷卷摘要（远层记忆） */
  refreshVolumeMemory(): Promise<void>
  /** 把后端返回的最新记忆合并进当前 story（只覆盖记忆/摘要/人物状态，避免冲掉其他未保存编辑） */
  applyMemoryRefresh(fresh: Story): void
  updateHooksConfig(patch: Partial<HooksConfig>): Promise<void>
  /* ----- v2：章末钩子挑选 ----- */
  applyHook(chapterId: string, index: number): Promise<boolean>
  openHookPicker(chapterId?: string): void
  closeHookPicker(): void
  /* ----- v2.1：人物状态机 ----- */
  loadCharacterStates(): Promise<void>
  saveCharacterState(state: CharacterState): Promise<void>
  removeCharacterState(name: string): Promise<void>
  /* ----- v4.1：人物关系（故事地图） ----- */
  loadCharacterRelations(): Promise<void>
  saveCharacterRelation(relation: CharacterRelation): Promise<void>
  removeCharacterRelation(id: string): Promise<void>
  /* ----- v2.2：全书一致性审计 ----- */
  runAudit(scope: 'whole' | 'volume', volumeIdx?: number): Promise<boolean>
  abortAudit(): void
  /* ----- v2.2：章节历史版本 ----- */
  openHistory(chapterId: string): void
  closeHistory(): void
  restoreChapterVersion(chapterId: string, fileName: string): Promise<boolean>
  /* ----- v2.3：书籍分析 ----- */
  runBookAnalysis(text: string): Promise<boolean>
  abortBookAnalysis(): void
  loadAnalysisReport(): Promise<void>
  /* ----- v2.4：拆书风格卡 / 每日写作目标 ----- */
  /** 打开书后加载全部风格卡 */
  loadStylecards(): Promise<void>
  /** 启动拆书分析（结果经 stylecard://done 事件回传；返回是否成功入队） */
  runStyleAnalyze(text: string, mode?: StyleAnalyzeMode): boolean
  /** 中止拆书任务 */
  abortStyleAnalyze(): void
  /** v4.7.4：为已有参考书补全人物档案（只补这一项） */
  fillStylecardCharacters(cardId: string): Promise<void>
  /** 挂载/卸载风格卡（cardId=null 卸载），写回 story.json */
  mountStylecard(cardId: string | null): Promise<void>
  /** 重命名风格卡 */
  renameStylecard(cardId: string, name: string): Promise<void>
  /** v4.7.7：保存/更新人设卡或参考书（id 为空由后端生成），刷新列表 */
  saveStylecard(card: StyleCard): Promise<StyleCard>
  /** v4.7.7：把参考书的人物档案提取为独立人设卡 */
  extractPersona(cardId: string): Promise<StyleCard>
  /** 删除风格卡（若已挂载则同时卸载） */
  removeStylecard(cardId: string): Promise<void>
  /* ----- v4.7：长书拆解 ----- */
  /** 加载全部长书索引 */
  loadRefIndexes(): Promise<void>
  /** 选择/取消选择问答用的索引 */
  selectRefIndex(id: string | null): void
  /** 开始建索引（来源文件未完成时自动续跑） */
  startRefIndex(path: string, title?: string): boolean
  /** 续跑已有索引 */
  resumeRefIndex(id: string): boolean
  /** 中止索引任务 */
  abortRefIndex(): void
  /** 删除索引 */
  removeRefIndex(id: string): Promise<void>
  /** 检索问答 */
  askRefIndex(id: string, question: string): Promise<void>
  /** 回读某章原文 */
  readRefIndexChapter(id: string, idx: number): Promise<string>
  /** 读取全局每日写作目标（config.json dailyGoal） */
  loadDailyGoal(): Promise<void>
  /* v2.10 */
  loadBudget(): Promise<void>
  setBudget(budget: number, unit: 'cny' | 'token', block: boolean): Promise<void>
  dismissSyncHint(): Promise<void>
  autoArchiveNow(): Promise<string[]>
  /** 写入全局每日写作目标 */
  saveDailyGoal(goal: number): Promise<void>
  /* ----- v2.7：备份管理/提醒 ----- */
  /** 读取备份设置（config.json；读取失败保持 null） */
  loadBackupSettings(): Promise<void>
  /** 写入备份设置并同步本地状态 */
  saveBackupSettings(s: {
    snapshotCleanupDays: number | null
    archiveReminderEnabled: boolean
    archiveReminderDays: number
    autoArchiveDays: number
    autoArchiveKeep: number
  }): Promise<void>
  /** 备份提醒条本会话隐藏 */
  hideBackupReminder(): void
  /* ----- v2.5：全书改稿指令 ----- */
  /** 打开书后加载全部改稿计划 */
  loadRevisions(): Promise<void>
  /** 切换当前查看的计划 */
  setActiveRevision(planId: string | null): void
  /** 分析指令 → 生成受影响章节清单（单次 LLM 调用），返回新计划（失败返回 null） */
  analyzeRevision(instruction: string): Promise<RevisionPlan | null>
  /** 执行已批准条目（按批 ≤3 章串行；结果经 revision://done 事件回传） */
  runRevision(planId: string): boolean
  /** 中止改稿执行（已执行条目保留，计划转 paused） */
  abortRevision(): void
  /** 修改单条目标状态并落盘（approved / planned） */
  setRevisionItemState(planId: string, chapterId: string, state: RevisionItemState): Promise<void>
  /** 批量批准全部 planned 条目 */
  approveAllRevisionItems(planId: string): Promise<void>
  /** 更新单条目修改要点并落盘 */
  updateRevisionItemNotes(planId: string, chapterId: string, notes: string): Promise<void>
  /** 删除改稿计划 */
  deleteRevisionPlan(planId: string): Promise<void>
  /* ----- v2.5：一致性 lint 本地筛查 ----- */
  /** 本地规则扫描全书（零 LLM） */
  lintBook(): Promise<void>
  /** 对单条可疑项发起 AI 复核（用户按项显式触发） */
  lintAiReview(finding: LintFinding): Promise<void>
  /** v4.2：本会话忽略的 lint 项（key = rule#chapter#character） */
  dismissedLint: string[]
  dismissLintFinding(key: string): void
  /* ----- v4.3：自动质检 ----- */
  /** 生成完成后自动执行：本地 lint + 全书一致性审计 */
  runAutoQuality(): Promise<void>
  /** 关闭自动质检结果面板 */
  dismissAutoQuality(): void
  /** 把自动质检发现的问题打包成改稿计划；「执行计划」开启时自动批准并执行 */
  createQualityRevision(): Promise<string | null>
  /** v4.3：成稿体检的「一键修复」——打包问题章节并立即批准执行改稿 */
  createAndRunQualityRevision(): Promise<string | null>
  /** v4.3：切换执行计划开关（开启后自动改写，关闭则生成待确认计划） */
  setAutoRunPlan(on: boolean): void
  /** v4.3：记录/清除自动质检触发的改稿计划（生成中心展示进度用） */
  setAutoRevisionPlanId(id: string | null): void
  /** v4.2：更新单条审计问题状态（返回同步后的整本书） */
  setAuditIssueStatus(issueId: string, status: 'pending' | 'ignored' | 'resolved'): Promise<void>
  /** v4.2：把若干章节加入一个新的改稿计划，返回计划 id（无有效章节返回 null） */
  createRevisionFromChapters(
    chapterIds: string[],
    instruction: string,
    notes: Record<string, string>
  ): Promise<string | null>
  /* ----- v2：伏笔登记表 ----- */
  upsertForeshadow(item: ForeshadowItem): Promise<void>
  confirmForeshadow(id: string): Promise<void>
  resolveForeshadow(id: string): Promise<void>
  reopenForeshadow(id: string): Promise<void>
  deleteForeshadow(id: string): Promise<void>
  confirmAllForeshadows(): Promise<void>
  aiScanForeshadows(): Promise<number>
  /* ----- v2：灵感碎片箱 ----- */
  addFragment(text: string): Promise<void>
  toggleFragmentUsed(id: string): Promise<void>
  deleteFragment(id: string): Promise<void>
  appendFragmentToOutline(fragmentId: string, outlineItemId: string): Promise<void>
  /* ----- 逐章成书 ----- */
  generateOne(itemId: string): Promise<boolean>
  generateAll(): Promise<void>
  stopGenerate(): void
  /** v4.3：一键成书完成后是否自动打开成品阅读页（仅「一句话开书」路径开启） */
  autoReadOnFinish: boolean
  setAutoReadOnFinish(on: boolean): void
  /** v2.3（R2）：流水线成功后，若生成章是当前打开章，重读正文刷新编辑器 */
  syncGeneratedChapter(fresh: Story, itemId: string): Promise<void>
  exportBook(format: 'txt' | 'md' | 'epub', options?: ExportOptions): Promise<void>
  /** v3.2：导出创作地图（故事圣经 + 三级大纲） */
  exportOutline(): Promise<void>
  genState: GenState
  refreshBooks(): Promise<void>
  createBook(title: string): Promise<void>
  /** v4.4.1：chapterId 可选，用于启动时恢复上次所在章节 */
  openBook(id: string, chapterId?: string): Promise<void>
  closeBook(options?: { skipAutoSync?: boolean }): Promise<void>
  /** 直接替换当前打开的 story（v2.6：WorldView 挂载/卸载/排除后由命令返回最新 story 写回） */
  setStory(story: Story | null): void
  selectChapter(id: string): Promise<void>
  setContent(text: string): void
  setTitleDraft(text: string): void
  commitTitle(): Promise<void>
  addChapter(volumeId: string, title: string): Promise<void>
  addVolume(title: string): Promise<void>
  removeChapter(id: string): Promise<void>
  /** v4.2：章节回收站 */
  listTrash(): Promise<TrashChapter[]>
  restoreTrash(trashId: string): Promise<boolean>
  emptyTrash(): Promise<boolean>
  persist(): Promise<void>
}

/** 逐章生成进度状态 */
export interface GenState {
  running: boolean
  total: number
  done: number
  currentTitle: string
  lastError: string | null
  stopRequested: boolean
  /** v4.3：本轮开始时间（ms；0 = 还没开始，用于已用时/预计剩余） */
  startedAt: number
  /** v4.3：本轮新增字数（让用户看见一键成书的产出量） */
  addedWords: number
  /** v4.3：当前章自动重试提示（null = 无） */
  retryNote: string | null
  /** v4.3：本次生成后字数仍偏少的章节标题（质量兜底提示） */
  shortChapters: string[]
}

/** v4.3：生成中心的空状态（避免各处以不同字段初始化漂移） */
export const EMPTY_GEN_STATE: GenState = {
  running: false,
  total: 0,
  done: 0,
  currentTitle: '',
  lastError: null,
  stopRequested: false,
  startedAt: 0,
  addedWords: 0,
  retryNote: null,
  shortChapters: []
}

/** v4.3：开书时若上次没生成完，用待生成章数恢复「继续生成」入口 */
function resumeGenState(pending: number): GenState {
  return pending > 0 ? { ...EMPTY_GEN_STATE, total: pending } : { ...EMPTY_GEN_STATE }
}

/** 全书字数合计（统计本次生成新增字数） */
function totalStoryWords(story: Story): number {
  return story.volumes.reduce(
    (n, v) => n + v.chapters.reduce((m, c) => m + (c.wordCount ?? 0), 0),
    0
  )
}

/**
 * v4.3：需要生成正文的大纲项。
 * 包含「还没有建章」以及「已建章但正文为空」两类——蓝图成书会预先建好空章，
 * 只按 chapterId 是否缺失判断会误认为全书已完成。
 */
export function pendingOutlineItems(story: Story): OutlineItem[] {
  const chapters = new Map(story.volumes.flatMap((v) => v.chapters).map((c) => [c.id, c]))
  return story.outline.filter((o) => {
    if (!o.chapterId) return true
    const chapter = chapters.get(o.chapterId)
    // 章节记录不存在或正文为空，都需要生成
    return (chapter?.wordCount ?? 0) === 0
  })
}

/** v4.3：自动质检结果（生成完成后自动跑本地 lint + 全书一致性审计） */
export interface AutoQualityState {
  running: boolean
  phase: 'lint' | 'audit' | 'done'
  lintCount: number
  highLintCount: number
  auditCount: number
  topIssues: string[]
  error: string | null
  at: string
}

const LINT_RULE_LABEL: Record<string, string> = {
  body_state: '身体状态前后不一致',
  location_jump: '位置跳跃缺少交代',
  dead_reappear: '已死亡角色再次出现',
  possession_shift: '物品归属异常',
  identity_drift: '身份信息漂移',
  foreshadow_timeline: '伏笔时间线矛盾'
}

const wordCount = (text: string): number => {
  const cjk = (text.match(/[\u3400-\u4dbf\u4e00-\u9fa5]/g) ?? []).length
  const words = (text.replace(/[\u3400-\u4dbf\u4e00-\u9fa5\s]/g, ' ').match(/\S+/g) ?? []).length
  return cjk + words
}

const loadTheme = (): Theme => {
  const t = localStorage.getItem('nw-theme')
  return t === 'dark' || t === 'sepia' ? t : 'light'
}

const loadFontSize = (): number => {
  const n = Number(localStorage.getItem('nw-font-size'))
  return n >= 14 && n <= 26 ? n : 17
}

/** v4.3：执行计划开关（默认关闭；仅用户显式开启后才自动改写） */
const loadAutoRunPlan = (): boolean => localStorage.getItem('nw-auto-run-plan') === '1'

/** v4.3：体检/质检创建的改稿计划固定指令（完成时据此回收审计问题、刷新 lint） */
export const QUALITY_REVISION_INSTRUCTION = '修复自动质检发现的问题'

/** v4.4.3：取消普通/专业模式切换，统一使用专业模式（旧本地设置不再生效） */
const loadUiMode = (): 'simple' | 'pro' => 'pro'

export const useStore = create<State>()((set, get) => ({
  theme: loadTheme(),
  books: [],
  story: null,
  chapterId: null,
  chapterTitle: '',
  content: '',
  savedContent: '',
  saving: false,
  memoryBusy: false,
  lastSavedAt: null,
  titleDraft: '',
  view: 'shelf',
  focusMode: false,
  fontSize: loadFontSize(),
  uiMode: loadUiMode(),
  config: null,
  aiMode: null,
  aiRunning: false,
  aiBuffer: '',
  aiError: null,
  aiTruncated: false,
  aiPreview: null,
  cursorPos: 0,
  selStart: null,
  selEnd: null,
  genLoading: false,
  lastInjected: [],
  lastInjectedKb: [],
  pipelineStage: null,
  pipelineLog: [],
  fsScanning: false,
  characterStates: [],
  characterRelations: [],
  hookPickerChapterId: null,
  hookPickerVisible: false,
  auditRunning: false,
  auditProgress: null,
  auditError: null,
  historyChapterId: null,
  analysisRunning: false,
  analysisProgress: null,
  analysisError: null,
  analysisReport: null,
  stylecards: [],
  styleRunning: false,
  styleProgress: null,
  styleError: null,
  refIndexes: [],
  refIndexRunning: false,
  refIndexProgress: null,
  refIndexError: null,
  activeRefIndexId: null,
  refAnswer: null,
  refAsking: false,
  dailyGoal: 0,
  budget: null,
  syncHint: null,
  autoArchiveMsg: null,
  toast: null,
  backupSettings: null,
  backupReminderHidden: false,
  revisionPlans: [],
  activeRevisionId: null,
  revisionAnalyzing: false,
  revisionRunning: false,
  revisionProgress: null,
  revisionError: null,
  lintFindings: [],
  dismissedLint: [],
  lintRunning: false,
  lintError: null,
  lintReviewing: null,
  lintReviews: {},
  autoQuality: null,
  autoRunPlan: loadAutoRunPlan(),
  autoRevisionPlanId: null,

  /* ----- v2.8：灵感模式（v2.9 多草稿） ----- */
  inspireDraft: null,
  inspireDrafts: [],
  activeDraftId: null,

  async loadInspireDraft() {
    const drafts = await window.api.blueprintDraftList()
    const active = get().activeDraftId
    const current = drafts.find((d) => d.id === active) ?? drafts[0] ?? null
    set({ inspireDrafts: drafts, inspireDraft: current, activeDraftId: current?.id ?? null })
  },

  async openInspire(id) {
    const drafts = await window.api.blueprintDraftList()
    const target = (id ? drafts.find((d) => d.id === id) : undefined) ?? drafts[0] ?? null
    set({ inspireDrafts: drafts, inspireDraft: target, activeDraftId: target?.id ?? null, view: 'inspire' })
  },

  newInspire() {
    set({ inspireDraft: null, activeDraftId: null, view: 'inspire' })
  },

  async saveInspireDraft(draft) {
    const prevDraft = get().inspireDraft
    const prevDrafts = get().inspireDrafts
    const prevActive = get().activeDraftId
    const exists = prevDrafts.some((d) => d.id === draft.id)
    const optimistic = exists
      ? prevDrafts.map((d) => (d.id === draft.id ? draft : d))
      : [...prevDrafts, draft]
    set({ inspireDraft: draft, inspireDrafts: optimistic, activeDraftId: draft.id || null })
    try {
      // 后端补齐 id/时间戳并 upsert；回写规范草稿防重复建条
      const saved = await window.api.blueprintDraftSave(draft)
      const latest = await window.api.blueprintDraftList()
      set({ inspireDraft: saved, inspireDrafts: latest, activeDraftId: saved.id })
      return saved
    } catch (e) {
      // v2.9：保存失败（达上限 / 写盘失败）→ 回滚乐观状态，避免"看起来保存了其实没有"
      set({ inspireDraft: prevDraft, inspireDrafts: prevDrafts, activeDraftId: prevActive })
      throw e
    }
  },

  async deleteInspireDraft(id) {
    await window.api.blueprintDraftDelete(id)
    const drafts = await window.api.blueprintDraftList()
    const wasActive = get().activeDraftId === id
    set({
      inspireDrafts: drafts,
      ...(wasActive ? { inspireDraft: null, activeDraftId: null } : {})
    })
  },

  async discardInspire() {
    // v3.0：先取消可能在跑的灵感任务（试写/生成），避免删稿后任务完成又把草稿写回磁盘
    try {
      window.api.inspirationAbort()
    } catch {
      /* 无任务时忽略 */
    }
    const id = get().activeDraftId
    if (id) {
      // 只删活跃草稿，其余草稿保留
      await window.api.blueprintDraftDelete(id)
    }
    // 无 activeDraftId = 新建草稿尚未落盘，磁盘无对应项，无需清理
    const drafts = await window.api.blueprintDraftList()
    set({ inspireDraft: null, activeDraftId: null, inspireDrafts: drafts, view: 'shelf' })
  },

  async createBookFromBlueprint(blueprint, draft) {
    // v2.9：优先用调用方传入的当前草稿（含尚未防抖落盘的资产选择），store 副本仅兜底
    const cur = draft ?? get().inspireDraft
    const story = await window.api.blueprintCreateBook(
      blueprint,
      cur?.volumes ?? [],
      cur?.previewChapter ?? null,
      cur?.styleCardRef ?? null,
      cur?.sharedWorldIds ?? []
    )
    // 成书成功 → 只删对应草稿（多草稿互不影响；id 取 activeDraftId 兜底防抖未回写场景）
    const draftId = cur?.id ?? get().activeDraftId ?? null
    if (draftId) await window.api.blueprintDraftDelete(draftId)
    const drafts = await window.api.blueprintDraftList()
    set({ inspireDraft: null, activeDraftId: null, inspireDrafts: drafts })
    await get().openBook(story.id)
    set({ view: 'write' })
    await get().refreshBooks()
  },

  async regenSection(draft, region, volumeIdx) {
    const result = await window.api.blueprintRegenSection(draft, region, volumeIdx)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async previewChapter(draft) {
    const result = await window.api.blueprintPreviewChapter(draft)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async addBlueprintVolume(draft) {
    const result = await window.api.blueprintAddVolume(draft)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async removeLastBlueprintVolume(draft) {
    const result = await window.api.blueprintRemoveLastVolume(draft)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async migrateDraftNumbering(draft) {
    const result = await window.api.blueprintMigrateNumbering(draft)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async insertBlueprintVolume(draft, afterIdx) {
    const result = await window.api.blueprintInsertVolume(draft, afterIdx)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async moveBlueprintVolume(draft, from, to) {
    const result = await window.api.blueprintMoveVolume(draft, from, to)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async mergeBlueprintVolume(draft, idx) {
    const result = await window.api.blueprintMergeVolume(draft, idx)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async moveBlueprintChapter(draft, fromVol, chapterIdx, direction) {
    const result = await window.api.blueprintMoveChapter(draft, fromVol, chapterIdx, direction)
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: result, activeDraftId: result.id })
    }
    set({ inspireDrafts: await window.api.blueprintDraftList() })
    return result
  },

  async followUp(draft) {
    const r = await window.api.interviewFollowup(draft)
    if (r.degraded) return r
    // 成功 → 追问题/空答案尾部追加 + 轮次 +1（既有题与答案原样保留）
    const next: InspirationDraft = {
      ...draft,
      questions: [...draft.questions, ...r.questions],
      answers: [...draft.answers, ...r.questions.map(() => '')],
      followupRounds: draft.followupRounds + 1
    }
    const cur = get().activeDraftId
    if (!cur || cur === draft.id) {
      set({ inspireDraft: next, activeDraftId: next.id })
    }
    await get().saveInspireDraft(next)
    return r
  },

  async loadStyleAssets() {
    // v2.9：allSettled——风格卡或世界观任一侧失败不拖垮另一侧（各自降级为空列表）
    const [styles, worlds] = await Promise.allSettled([window.api.styleListAll(), window.api.worldList()])
    return {
      styles: styles.status === 'fulfilled' ? styles.value : [],
      worlds: worlds.status === 'fulfilled' ? worlds.value : []
    }
  },

  setTheme(theme) {
    set({ theme })
    localStorage.setItem('nw-theme', theme)
  },

  setView(view) {
    set({ view, focusMode: false })
  },

  showToast(msg) {
    if (toastTimer) window.clearTimeout(toastTimer)
    set({ toast: msg })
    toastTimer = window.setTimeout(() => set({ toast: null }), 2600)
  },

  setAutoReadOnFinish(on) {
    set({ autoReadOnFinish: on })
  },

  setUiMode(mode) {
    try {
      localStorage.setItem('nw-ui-mode', mode)
    } catch {
      /* 隐私模式写入失败不影响本次会话 */
    }
    set({ uiMode: mode })
  },

  setFocusMode(on) {
    set({ focusMode: on })
  },

  setFontSize(px) {
    const fontSize = Math.min(26, Math.max(14, Math.round(px)))
    set({ fontSize })
    localStorage.setItem('nw-font-size', String(fontSize))
  },

  async loadConfig() {
    set({ config: await window.api.loadConfig() })
  },

  async saveConfig(config) {
    await window.api.saveConfig(config)
    set({ config })
  },

  setCursor(pos) {
    set({ cursorPos: pos })
  },

  setSelection(start, end) {
    set({ selStart: start, selEnd: end })
  },

  async runAi(mode, instruction) {
    const s = get()
    if (s.aiRunning) return
    if (!s.config?.apiKey || !s.config.baseUrl) {
      set({ aiError: 'NO_CONFIG' })
      return
    }
    if (!s.story) return
    const requestId = crypto.randomUUID()
    currentReqId = requestId
    // v2.9.2：记录归属与原文快照（切章后到达的增量据此丢弃；选区替换以快照重算）
    aiCtx = {
      reqId: requestId,
      bookId: s.story.id,
      chapterId: s.chapterId ?? '',
      base: s.content,
      selStart: s.selStart,
      selEnd: s.selEnd
    }
    // 按正文尾部匹配设定卡；知识库按需拉取
    const tail = s.content.slice(-3000)
    const matched = matchCards(tail, s.story.cards ?? [])
    const kb = matchKnowledge(tail, s.story.knowledge ?? [])
    set({
      aiRunning: true,
      aiMode: mode,
      aiBuffer: '',
      aiError: null,
      aiTruncated: false,
      aiPreview: null,
      lastInjected: matched.map((c) => c.title),
      lastInjectedKb: kb.map((k) => k.title)
    })
    // v2.3（R8）：aiStart 的 invoke 失败（命令异常/未注册）也要复位 aiRunning，
    // 否则按钮永久「生成中…」无法恢复；返回体 ok=false 同样透出错误
    try {
      const res = await window.api.aiStart({
        requestId,
        mode,
        config: s.config,
        title: s.story.title,
        text: s.content,
        constitution: s.story.constitution ?? '',
        cards: matched,
        knowledge: kb,
        selText:
          s.selStart !== null && s.selEnd !== null && s.selStart < s.selEnd
            ? s.content.slice(s.selStart, s.selEnd)
            : '',
        instruction: instruction?.trim() || undefined,
        // v2.2：用量归账（usage.json）需要书籍与章节定位
        bookId: s.story.id,
        chapterIdx: currentChapterOrder(s.story, s.chapterId) || undefined
      })
      if (!res?.ok) {
        set({ aiRunning: false, aiMode: null, aiError: res?.error ?? 'AI 启动失败' })
      }
    } catch (e) {
      set({ aiRunning: false, aiMode: null, aiError: String(e) })
    }
  },

  stopAi() {
    if (currentReqId) window.api.aiAbort(currentReqId)
  },

  /** v4.3：采用候选——按生成前快照把选区替换为新文 */
  applyAiPreview() {
    const { aiPreview } = get()
    if (!aiPreview) return
    const { base, selStart, selEnd, text } = aiPreview
    set({
      content: base.slice(0, selStart) + text + base.slice(selEnd),
      aiPreview: null,
      cursorPos: selStart + text.length,
      selStart: null,
      selEnd: null
    })
  },

  discardAiPreview() {
    set({ aiPreview: null })
  },

  /* ----- 设定库 ----- */

  async aiDraftCard(kind, prompt) {
    const s = get()
    if (!s.config?.apiKey || !s.story) return null
    set({ genLoading: true })
    try {
      const focus: Record<CardKind, string> = {
        character:
          'fields 应包含 5-8 个标签（如：身份、外貌、性格、动机/目标、说话风格、与人关系、弱点、秘密），aliases 给 1-3 个常见称呼或外号',
        world:
          'fields 应包含 5-8 个标签（如：时代背景、地理、势力/组织、规则体系、重要地点、核心冲突、禁忌），aliases 给 1-3 个别称',
        plot:
          'fields 应包含 5-8 个标签（如：主线、核心冲突、第一阶段、关键转折、伏笔清单、结局构想），aliases 可为空数组'
      }
      const res = await window.api.aiGenerate({
        config: s.config,
        system:
          '你是小说设定设计师。根据用户描述设计一张设定卡。只输出一个 JSON 对象，禁止输出任何其他文字或代码块标记：{"title":"名称","aliases":["别称"],"fields":[{"label":"标签","value":"内容"}]}。每个 value 20-80 字，内容具体、可直接用于写作。',
        user: `小说名《${s.story.title}》。设计一张${kind === 'character' ? '角色' : kind === 'world' ? '世界观' : '大纲'}卡。我的描述：${prompt}。要求：${focus[kind]}`
      })
      if (!res.ok || !res.text) return null
      const m = res.text.match(/\{[\s\S]*\}/)
      if (!m) return null
      const parsed = JSON.parse(m[0]) as {
        title?: string
        aliases?: string[]
        fields?: { label: string; value: string }[]
      }
      if (!parsed.title || !Array.isArray(parsed.fields)) return null
      return {
        kind,
        title: parsed.title,
        aliases: Array.isArray(parsed.aliases) ? parsed.aliases.filter((a) => typeof a === 'string') : [],
        fields: parsed.fields
          .filter((f) => f && typeof f.label === 'string' && typeof f.value === 'string')
          .map((f) => ({ label: f.label, value: f.value }))
      }
    } catch {
      return null
    } finally {
      set({ genLoading: false })
    }
  },

  async aiDraftConstitution(prompt) {
    const s = get()
    if (!s.config?.apiKey || !s.story) return null
    set({ genLoading: true })
    try {
      const res = await window.api.aiGenerate({
        config: s.config,
        system:
          '你是小说顾问。请把用户的想法整理成一段「故事宪法」：100-200 字，涵盖题材类型、基调、叙事视角、文风要求、核心冲突与创作禁忌。只输出宪法正文，不要标题、分条符号或任何解释。',
        user: `小说名《${s.story.title}》。我的想法：${prompt}`
      })
      return res.ok && res.text ? res.text.trim() : null
    } catch {
      return null
    } finally {
      set({ genLoading: false })
    }
  },

  async upsertCard(card) {
    const { story } = get()
    if (!story) return
    const next: Story = {
      ...story,
      cards: [...(story.cards ?? []).filter((c) => c.id !== card.id), { ...card, updatedAt: new Date().toISOString() }]
    }
    await saveStoryNow(next)
    set({ story: next })
  },

  async deleteCard(id) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, cards: (story.cards ?? []).filter((c) => c.id !== id) }
    await saveStoryNow(next)
    set({ story: next })
  },

  async setConstitution(text) {
    const { story } = get()
    if (!story || story.constitution === text) return
    const next: Story = { ...story, constitution: text }
    await saveStoryNow(next)
    set({ story: next })
  },

  /* ----- 知识库 ----- */

  async aiDraftKnowledge(prompt) {
    const s = get()
    if (!s.config?.apiKey || !s.story) return null
    set({ genLoading: true })
    try {
      const res = await window.api.aiGenerate({
        config: s.config,
        system:
          '你是小说资料顾问。根据用户描述整理一条可以辅助写作的知识条目。只输出一个 JSON 对象，禁止任何其他文字：{"title":"条目标题(2-10字)","aliases":["触发别称"],"content":"知识正文 150-400 字，信息密度高、可直接作为写作参考，如时代细节/专业领域常识/组织规则/风物民俗等"}',
        user: `小说名《${s.story.title}》。条目描述：${prompt}`
      })
      if (!res.ok || !res.text) return null
      const m = res.text.match(/\{[\s\S]*\}/)
      if (!m) return null
      const p = JSON.parse(m[0]) as { title?: string; aliases?: string[]; content?: string }
      if (!p.title || !p.content) return null
      return {
        title: p.title,
        aliases: Array.isArray(p.aliases) ? p.aliases.filter((a) => typeof a === 'string') : [],
        content: p.content
      }
    } catch {
      return null
    } finally {
      set({ genLoading: false })
    }
  },

  async upsertKnowledge(item) {
    const { story } = get()
    if (!story) return
    const next: Story = {
      ...story,
      knowledge: [...(story.knowledge ?? []).filter((k) => k.id !== item.id), { ...item, updatedAt: new Date().toISOString() }]
    }
    await saveStoryNow(next)
    set({ story: next })
  },

  async deleteKnowledge(id) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, knowledge: (story.knowledge ?? []).filter((k) => k.id !== id) }
    await saveStoryNow(next)
    set({ story: next })
  },

  /* ----- 灵感 → 大纲 ----- */

  async aiDraftQuestions(idea) {
    const s = get()
    if (!s.config?.apiKey) return []
    set({ genLoading: true })
    try {
      const res = await window.api.aiGenerate({
        config: s.config,
        system:
          '你是小说策划顾问。用户会告诉你一个模糊的小说想法，为了帮你后续整理出可执行的故事种子，请提出 3-5 个最关键的澄清问题（如题材方向、主角设定、核心冲突、结局倾向、篇幅）。只输出 JSON：{"questions":["问题1","问题2"]}，每个问题一句话，不要解释。',
        user: `我的小说想法：${idea}`
      })
      if (!res.ok || !res.text) return []
      const m = res.text.match(/\{[\s\S]*\}/)
      if (!m) return []
      const parsed = JSON.parse(m[0]) as { questions?: string[] }
      return (parsed.questions ?? []).filter((q) => typeof q === 'string' && q.trim()).slice(0, 5)
    } catch {
      return []
    } finally {
      set({ genLoading: false })
    }
  },

  async aiDraftSeed(idea, answers) {
    const s = get()
    if (!s.config?.apiKey || !s.story) return null
    set({ genLoading: true })
    try {
      const qa = answers
        .filter((a) => a.answer.trim())
        .map((a) => `问：${a.question}\n答：${a.answer.trim()}`)
        .join('\n')
      const res = await window.api.aiGenerate({
        config: s.config,
        system:
          '你是小说策划。根据用户的想法与澄清问答，沉淀一份「故事种子」。只输出一个 JSON 对象，禁止任何其他文字：{"title":"书名(4-8字，有记忆点)","genre":"题材类型","premise":"一句话核心设定，50-100字","protagonist":"主角简介，50字内","world":"世界观要点，80字内","conflict":"核心冲突，80字内","tone":"基调与文风，30字内"}',
        user: `小说想法：${idea}\n\n澄清问答：\n${qa || '（用户未作答，请基于想法合理推断）'}`
      })
      if (!res.ok || !res.text) return null
      const m = res.text.match(/\{[\s\S]*\}/)
      if (!m) return null
      const p = JSON.parse(m[0]) as Partial<StorySeed>
      if (!p.title || !p.premise) return null
      return {
        title: p.title,
        genre: p.genre ?? '',
        premise: p.premise,
        protagonist: p.protagonist ?? '',
        world: p.world ?? '',
        conflict: p.conflict ?? '',
        tone: p.tone ?? ''
      }
    } catch {
      return null
    } finally {
      set({ genLoading: false })
    }
  },

  async aiDraftOutline(count) {
    const s = get()
    if (!s.config?.apiKey || !s.story) return []
    set({ genLoading: true })
    try {
      const seed = s.story.seed
      const brief = seed
        ? `书名《${seed.title}》（${seed.genre}）。核心设定：${seed.premise}。主角：${seed.protagonist}。世界观：${seed.world}。核心冲突：${seed.conflict}。基调：${seed.tone}。`
        : ''
      const constitution = s.story.constitution ? `故事宪法：${s.story.constitution}\n` : ''
      const res = await window.api.aiGenerate({
        config: s.config,
        maxTokens: 4000, // v2.9.2：20 章 × 60~120 字要点 ≈ 1800~4000 token，原默认 1200 必然截断
        system: `你是小说大纲师。${constitution}根据故事简报生成章节大纲。只输出 JSON：{"chapters":[{"title":"章节标题","summary":"本章剧情梗概 60-120 字，写清情节推进与章末钩子","hookType":"悬念反转|危机|谜团|情绪爆点 之一"}]}，共 ${count} 章。节奏遵循起承转合，核心冲突贯穿始终，前几章建立悬念，中段推进升级，末章留出续写空间或收束主线。`,
        user: brief || `书名《${s.story.title}》，请基于书名合理构思一个完整的故事大纲。`
      })
      if (!res.ok || !res.text) return []
      const m = res.text.match(/\{[\s\S]*\}/)
      if (!m) return []
      const p = JSON.parse(m[0]) as {
        chapters?: { title?: string; summary?: string; hookType?: string }[]
      }
      return (p.chapters ?? [])
        .filter((c) => c && typeof c.title === 'string' && typeof c.summary === 'string')
        .map((c) => ({
          id: crypto.randomUUID(),
          title: c.title!,
          summary: c.summary!,
          hookType: (['悬念反转', '危机', '谜团', '情绪爆点'] as const).includes(c.hookType as never)
            ? (c.hookType as OutlineItem['hookType'])
            : undefined
        }))
    } catch {
      return []
    } finally {
      set({ genLoading: false })
    }
  },

  async aiRewriteOutlineItem(item, instruction) {
    const s = get()
    if (!s.config?.apiKey || !s.story) return null
    set({ genLoading: true })
    try {
      const idx = s.story.outline.findIndex((o) => o.id === item.id)
      const prev = s.story.outline[idx - 1]
      const next = s.story.outline[idx + 1]
      const ctx = [
        prev && `上一章《${prev.title}》：${prev.summary}`,
        next && `下一章《${next.title}》：${next.summary}`
      ]
        .filter(Boolean)
        .join('\n')
      const res = await window.api.aiGenerate({
        config: s.config,
        system:
          '你是小说大纲师。根据上下文重写指定章节的大纲条目。只输出 JSON：{"title":"章节标题","summary":"本章剧情梗概 60-120 字，含章末钩子"}，禁止任何其他文字。',
        user: [
          s.story.seed ? `故事简报：${s.story.seed.premise}（冲突：${s.story.seed.conflict}）` : '',
          ctx && `前后章节：\n${ctx}`,
          `待重写的章节《${item.title}》：${item.summary}`,
          instruction.trim() && `用户要求：${instruction.trim()}`
        ]
          .filter(Boolean)
          .join('\n\n')
      })
      if (!res.ok || !res.text) return null
      const m = res.text.match(/\{[\s\S]*\}/)
      if (!m) return null
      const p = JSON.parse(m[0]) as { title?: string; summary?: string }
      if (!p.title || !p.summary) return null
      return { ...item, title: p.title, summary: p.summary }
    } catch {
      return null
    } finally {
      set({ genLoading: false })
    }
  },

  async setSeed(seed) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, seed }
    await saveStoryNow(next)
    set({ story: next })
  },

  /* ----- v3.2：故事圣经 + 全书/本卷大纲 ----- */

  async setBible(patch) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, bible: { ...(story.bible ?? EMPTY_BIBLE), ...patch } }
    await saveStoryNow(next)
    set({ story: next })
  },

  async setBookOutline(text) {
    const { story } = get()
    if (!story || (story.bookOutline ?? '') === text) return
    const next: Story = { ...story, bookOutline: text }
    await saveStoryNow(next)
    set({ story: next })
  },

  async setVolumeOutline(volumeId, text) {
    const { story } = get()
    if (!story) return
    const prev = story.volumes.find((v) => v.id === volumeId)
    if (!prev || (prev.outline ?? '') === text) return
    const next: Story = {
      ...story,
      volumes: story.volumes.map((v) => (v.id === volumeId ? { ...v, outline: text } : v))
    }
    await saveStoryNow(next)
    set({ story: next })
  },

  /* ----- v2.9.6：大纲保存防抖 + 串行队列 ----- */
  /* 原实现每次按键都整本 saveStory（300 章 = 每字几百 KB 落盘），且并发无序：后 resolve 者覆盖前者。
     现在：立即乐观更新 UI，800ms 防抖合并，落盘走串行队列保证顺序。 */
  async setOutline(items) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, outline: items }
    set({ story: next }) // 乐观更新：输入框立刻反映
    outlineSaveState.pending = next
    if (outlineSaveState.timer) window.clearTimeout(outlineSaveState.timer)
    outlineSaveState.timer = window.setTimeout(() => {
      outlineSaveState.timer = null
      void flushOutlineSave()
    }, 800)
  },

  /* ----- v2：大纲项钩子类型 ----- */

  async setOutlineHookType(itemId, hookType) {
    const { story } = get()
    if (!story) return
    const next: Story = {
      ...story,
      outline: story.outline.map((o) => (o.id === itemId ? { ...o, hookType } : o))
    }
    set({ story: next })
    outlineSaveState.pending = next
    if (outlineSaveState.timer) window.clearTimeout(outlineSaveState.timer)
    outlineSaveState.timer = window.setTimeout(() => {
      outlineSaveState.timer = null
      void flushOutlineSave()
    }, 800)
  },

  /** v2.9.6：立即落盘挂起的大纲改动（切书/生成/关闭前调用，防丢） */
  async flushOutline() {
    if (outlineSaveState.timer) {
      window.clearTimeout(outlineSaveState.timer)
      outlineSaveState.timer = null
    }
    await flushOutlineSave()
  },

  /* ----- v2：流水线配置（书级） ----- */

  async updatePipeline(patch) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, pipeline: { ...story.pipeline, ...patch } }
    await saveStoryNow(next)
    set({ story: next })
  },

  async updateHooksConfig(patch) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, hooks: { ...story.hooks, ...patch } }
    await saveStoryNow(next)
    set({ story: next })
  },

  /* ----- v4.4：记忆自动维护 ----- */

  async refreshCurrentMemory(updateCharacters = true) {
    const { story, chapterId, content, savedContent, aiRunning, genState, memoryBusy } = get()
    if (!story || !chapterId || memoryBusy) return
    if (aiRunning || genState.running) {
      get().showToast('请先等待当前 AI 任务结束')
      return
    }
    set({ memoryBusy: true })
    try {
      // 先落盘，保证摘要基于最新正文
      if (content !== savedContent) await get().persist()
      const fresh = await window.api.memoryRefreshChapter(story.id, chapterId, updateCharacters)
      get().applyMemoryRefresh(fresh)
      get().showToast(updateCharacters ? '本章记忆与人物状态已更新' : '本章记忆已更新')
    } catch (e) {
      const msg = typeof e === 'string' ? e : e instanceof Error ? e.message : String(e)
      get().showToast(`记忆更新失败：${msg}`)
    } finally {
      set({ memoryBusy: false })
    }
  },

  async refreshVolumeMemory() {
    const { story, memoryBusy, aiRunning, genState } = get()
    if (!story || memoryBusy) return
    if (aiRunning || genState.running) {
      get().showToast('请先等待当前 AI 任务结束')
      return
    }
    set({ memoryBusy: true })
    try {
      const fresh = await window.api.memoryRefreshVolumes(story.id)
      get().applyMemoryRefresh(fresh)
      get().showToast('卷摘要已更新，远层记忆已刷新')
    } catch (e) {
      const msg = typeof e === 'string' ? e : e instanceof Error ? e.message : String(e)
      get().showToast(`卷摘要更新失败：${msg}`)
    } finally {
      set({ memoryBusy: false })
    }
  },

  applyMemoryRefresh(fresh) {
    const cur = get().story
    if (!cur || cur.id !== fresh.id) return
    const summaries = new Map<string, string | undefined>()
    for (const v of fresh.volumes) for (const c of v.chapters) summaries.set(c.id, c.summary)
    set({
      story: {
        ...cur,
        memory: fresh.memory,
        characterStates: fresh.characterStates,
        volumes: cur.volumes.map((v) => ({
          ...v,
          chapters: v.chapters.map((c) => {
            if (!summaries.has(c.id)) return c
            return { ...c, summary: summaries.get(c.id) }
          })
        }))
      },
      characterStates: fresh.characterStates
    })
  },

  /* ----- v2：章末钩子挑选 ----- */

  /** 采用指定版本的钩子：走 Rust set_chapter_hook（替换正文末尾钩子段 + 原子写），
   *  并同步刷新章元数据与当前编辑器正文 */
  async applyHook(chapterId, index) {
    const s = get()
    if (!s.story) return false
    // v2.9.3：先落盘当前章缓冲——set_chapter_hook 读的是磁盘正文并整体重写，
    // 不 flush 的话刚打的字会被磁盘旧正文覆盖
    await s.persist()
    const chapters = s.story.volumes.flatMap((v) => v.chapters)
    const order = chapters.findIndex((c) => c.id === chapterId) + 1
    const meta = chapters.find((c) => c.id === chapterId)
    const hooks = meta?.hooks ?? []
    if (order <= 0 || !meta || !hooks[index]) return false
    try {
      const next = await window.api.setChapterHook(s.story.id, order, hooks[index])
      const current = get().story
      if (current) {
        set({
          story: {
            ...current,
            volumes: current.volumes.map((v) => ({
              ...v,
              chapters: v.chapters.map((c) => (c.id === chapterId ? { ...c, hook: hooks[index] } : c))
            }))
          }
        })
      }
      if (s.chapterId === chapterId) {
        set({ content: next, savedContent: next, lastSavedAt: new Date().toISOString() })
      }
      return true
    } catch {
      return false
    }
  },

  /** 打开钩子挑选卡（默认当前章；可指定章 id，用于章详情入口） */
  openHookPicker(chapterId) {
    const s = get()
    const target = chapterId ?? s.chapterId
    if (!target) return
    set({ hookPickerChapterId: target, hookPickerVisible: true })
  },

  /** "稍后再挑"：收起挑选卡（章元数据 hooks 保留，可随时重新打开） */
  closeHookPicker() {
    set({ hookPickerVisible: false })
  },

  /* ----- v2.1：人物状态机 ----- */

  async loadCharacterStates() {
    const { story } = get()
    if (!story) return
    try {
      set({ characterStates: await window.api.listCharacterStates(story.id) })
    } catch {
      set({ characterStates: [] })
    }
  },

  async saveCharacterState(character) {
    const { story } = get()
    if (!story) return
    set({ characterStates: await window.api.updateCharacterState(story.id, character) })
  },

  async removeCharacterState(name) {
    const { story } = get()
    if (!story) return
    set({ characterStates: await window.api.deleteCharacterState(story.id, name) })
  },

  /* ----- v4.1：人物关系（故事地图） ----- */

  async loadCharacterRelations() {
    const { story } = get()
    if (!story) return
    try {
      set({ characterRelations: await window.api.listCharacterRelations(story.id) })
    } catch {
      set({ characterRelations: [] })
    }
  },

  async saveCharacterRelation(relation) {
    const { story } = get()
    if (!story) return
    set({ characterRelations: await window.api.saveCharacterRelation(story.id, relation) })
  },

  async removeCharacterRelation(id) {
    const { story } = get()
    if (!story) return
    set({ characterRelations: await window.api.deleteCharacterRelation(story.id, id) })
  },

  /* ----- v2.2：全书一致性审计 ----- */

  async runAudit(scope, volumeIdx) {
    const s = get()
    if (!s.story || s.auditRunning) return false
    set({ auditRunning: true, auditProgress: null, auditError: null })
    try {
      await window.api.runBookAudit(s.story.id, scope, volumeIdx)
      // 报告已写入 story.audit → 重载拿最新
      const fresh = await window.api.loadBook(s.story.id)
      set({ story: fresh, auditRunning: false, auditProgress: null })
      return true
    } catch (e) {
      const msg = String(e)
      set({ auditRunning: false, auditProgress: null, auditError: msg.includes('STOPPED') ? null : msg })
      return false
    }
  },

  abortAudit() {
    window.api.auditAbort()
  },

  /* ----- v2.3：书籍分析 ----- */

  /** 逐块 LLM 分析文本（进度走 analysis://progress；报告落盘 analysis.json 并存入 store） */
  async runBookAnalysis(text) {
    const s = get()
    if (!s.story || s.analysisRunning) return false
    set({ analysisRunning: true, analysisProgress: null, analysisError: null })
    try {
      const report = await window.api.analyzeBook(s.story.id, s.story.title, text)
      set({ analysisRunning: false, analysisProgress: null, analysisReport: report })
      return true
    } catch (e) {
      const msg = String(e)
      set({
        analysisRunning: false,
        analysisProgress: null,
        analysisError: msg.includes('STOPPED') ? null : msg
      })
      return false
    }
  },

  abortBookAnalysis() {
    window.api.analysisAbort()
  },

  /** 读取已落盘的分析报告（analysis.json；无则保持 null） */
  async loadAnalysisReport() {
    const { story } = get()
    if (!story) return
    try {
      set({ analysisReport: await window.api.getAnalysis(story.id) })
    } catch {
      /* 读不到就保持空，不阻塞视图 */
    }
  },

  /* ----- v2.4：拆书风格卡 ----- */

  /** v4.5：加载全局文风库（不依赖是否打开书） */
  async loadStylecards() {
    try {
      set({ stylecards: await window.api.styleLibraryList() })
    } catch {
      /* 读取失败保持空列表 */
    }
  },

  /** 启动拆书分析：未开书时只入库（bookId 传空），mode=reference 时额外提炼参考书内容 */
  runStyleAnalyze(text, mode = 'reference') {
    const s = get()
    if (s.styleRunning) return false
    if (!text.trim()) {
      set({ styleError: '请先粘贴或导入要拆解的文本' })
      return false
    }
    set({ styleRunning: true, styleProgress: null, styleError: null })
    // 结果经 stylecard://done / stylecard://error 事件回传；invoke 的 rejection 同样由 error 事件兜底
    window.api.styleAnalyze(s.story?.id ?? '', text, mode).catch(() => {})
    return true
  },

  abortStyleAnalyze() {
    window.api.styleAnalyzeAbort()
  },

  /** v4.7.4：补全已有参考书的人物档案，并刷新列表 */
  async fillStylecardCharacters(cardId) {
    const saved = await window.api.stylecardFillCharacters(cardId)
    set({ stylecards: get().stylecards.map((c) => (c.id === cardId ? saved : c)) })
  },

  /** 挂载/卸载风格卡：仅打开书时写回 story.styleCardId */
  async mountStylecard(cardId) {
    const s = get()
    if (!s.story) return
    const story = { ...s.story, styleCardId: cardId }
    set({ story })
    await saveStoryNow(story)
  },

  /** 重命名风格卡并刷新列表 */
  async renameStylecard(cardId, name) {
    const s = get()
    const card = s.stylecards.find((c) => c.id === cardId)
    if (!card || !name.trim()) return
    const saved = await window.api.styleLibrarySave({ ...card, name: name.trim() })
    set({ stylecards: s.stylecards.map((c) => (c.id === cardId ? saved : c)) })
  },

  /** v4.7.7：保存/更新人设卡或参考书，刷新列表（新卡插入最前） */
  async saveStylecard(card) {
    const saved = await window.api.styleLibrarySave(card)
    const rest = get().stylecards.filter((c) => c.id !== saved.id)
    set({ stylecards: [saved, ...rest] })
    return saved
  },

  /** v4.7.7：把参考书的人物档案提取为独立人设卡（清空参考书专属字段，避免被当成参考书） */
  async extractPersona(cardId) {
    const card = get().stylecards.find((c) => c.id === cardId)
    if (!card) throw new Error('参考书不存在或已删除')
    const sheet = card.characterSheet.trim()
    if (!sheet) throw new Error('该参考书还没有人物档案，请先补全')
    const now = new Date().toISOString()
    return get().saveStylecard({
      ...card,
      id: '',
      kind: 'persona',
      name: `${card.name} · 人设`,
      source: { ...card.source },
      structure: '',
      hooks: '',
      characters: '',
      prose: '',
      samples: [],
      plot: '',
      characterSheet: sheet,
      worldSetting: '',
      outline: '',
      createdAt: now,
      updatedAt: now
    })
  },

  /** 删除风格卡；若正是当前书挂载卡则同时卸载 */
  async removeStylecard(cardId) {
    const s = get()
    await window.api.styleLibraryDelete(cardId)
    const patch: Partial<State> = { stylecards: s.stylecards.filter((c) => c.id !== cardId) }
    if (s.story && s.story.styleCardId === cardId) {
      const story = { ...s.story, styleCardId: null }
      patch.story = story
      await saveStoryNow(story)
    }
    set(patch as never)
  },

  /* ----- v4.7：长书拆解 ----- */

  async loadRefIndexes() {
    try {
      set({ refIndexes: await window.api.refIndexList() })
    } catch {
      /* 读取失败保持空列表 */
    }
  },

  selectRefIndex(id) {
    set({ activeRefIndexId: id, refAnswer: null, refIndexError: null })
  },

  startRefIndex(path, title) {
    const s = get()
    if (s.refIndexRunning) return false
    set({ refIndexRunning: true, refIndexProgress: null, refIndexError: null, refAnswer: null })
    window.api
      .refIndexStart(path, title)
      .then((meta) => set({ activeRefIndexId: meta.id }))
      .catch((e) => set({ refIndexRunning: false, refIndexProgress: null, refIndexError: String(e) }))
    return true
  },

  resumeRefIndex(id) {
    const s = get()
    if (s.refIndexRunning) return false
    set({ refIndexRunning: true, refIndexProgress: null, refIndexError: null, activeRefIndexId: id })
    window.api
      .refIndexResume(id)
      .catch((e) => set({ refIndexRunning: false, refIndexProgress: null, refIndexError: String(e) }))
    return true
  },

  abortRefIndex() {
    window.api.refIndexAbort()
  },

  async removeRefIndex(id) {
    await window.api.refIndexDelete(id)
    const s = get()
    set({
      refIndexes: s.refIndexes.filter((m) => m.id !== id),
      activeRefIndexId: s.activeRefIndexId === id ? null : s.activeRefIndexId,
      refAnswer: s.activeRefIndexId === id ? null : s.refAnswer
    })
  },

  async askRefIndex(id, question) {
    const q = question.trim()
    if (!q || get().refAsking) return
    set({ refAsking: true, refIndexError: null })
    try {
      set({ refAnswer: await window.api.refIndexAsk(id, q), refAsking: false })
    } catch (e) {
      set({ refAsking: false, refIndexError: String(e) })
    }
  },

  async readRefIndexChapter(id, idx) {
    return window.api.refIndexChapter(id, idx)
  },

  /* ----- v2.4：每日写作目标 ----- */
  /** 读取全局每日写作目标（config.json dailyGoal） */
  async loadDailyGoal() {
    try {
      set({ dailyGoal: await window.api.getDailyGoal() })
    } catch {
      /* 读不到保持 0 */
    }
  },

  /* ----- v2.10：预算 / 同步盘 / 自动归档 ----- */

  async loadBudget() {
    try {
      set({ budget: await window.api.getBudgetOverview() })
    } catch {
      /* 读不到保持 null（统计页显示"未加载"） */
    }
  },

  async setBudget(budget, unit, block) {
    await window.api.setBudget(budget, unit, block)
    await get().loadBudget()
  },

  async dismissSyncHint() {
    set({ syncHint: null })
    await window.api.dismissSyncHint().catch(() => {})
  },

  async autoArchiveNow() {
    const list = await window.api.autoArchiveNow()
    set({ autoArchiveMsg: list.length ? `已自动归档 ${list.length} 本书到 backups/auto/` : '没有可归档的书籍' })
    window.setTimeout(() => set({ autoArchiveMsg: null }), 6000)
    return list
  },

  /** 写入全局每日写作目标 */
  async saveDailyGoal(goal) {
    const goalNum = Math.max(0, Math.round(goal) || 0)
    set({ dailyGoal: goalNum })
    await window.api.setDailyGoal(goalNum)
  },

  /* ----- v2.7：备份管理/提醒 ----- */

  /** 读取备份设置（config.json） */
  async loadBackupSettings() {
    try {
      set({ backupSettings: await window.api.backupSettingsGet() })
    } catch {
      /* 读不到保持 null（视为从未备份，不打扰） */
    }
  },

  /** 写入备份设置并同步本地状态 */
  async saveBackupSettings(s) {
    await window.api.backupSettingsSave(s)
    const cur = get().backupSettings
    set({
      backupSettings: {
        lastArchiveAt: cur?.lastArchiveAt ?? null,
        snapshotCleanupDays: s.snapshotCleanupDays,
        archiveReminderEnabled: s.archiveReminderEnabled,
        archiveReminderDays: s.archiveReminderDays,
        autoArchiveDays: s.autoArchiveDays,
        autoArchiveKeep: s.autoArchiveKeep,
        lastAutoArchiveAt: cur?.lastAutoArchiveAt ?? null
      }
    })
  },

  /** 备份提醒条本会话隐藏 */
  hideBackupReminder() {
    set({ backupReminderHidden: true })
  },

  /* ----- v2.5：全书改稿指令 ----- */

  /** 打开书后加载全部改稿计划 */
  async loadRevisions() {
    const { story } = get()
    if (!story) return
    try {
      set({ revisionPlans: await window.api.listRevisions(story.id) })
    } catch {
      /* 读取失败保持空列表 */
    }
  },

  setActiveRevision(planId) {
    set({ activeRevisionId: planId, revisionError: null, revisionProgress: null })
  },

  /** 分析指令 → 受影响章节清单（单次 LLM 调用；planId 由 Rust 生成 rev_ 前缀） */
  async analyzeRevision(instruction) {
    const s = get()
    if (!s.story || s.revisionAnalyzing) return null
    if (!instruction.trim()) {
      set({ revisionError: '请先填写改稿指令' })
      return null
    }
    if (!s.config?.apiKey) {
      set({ revisionError: '未配置 API Key，请先到设置页填写' })
      return null
    }
    set({ revisionAnalyzing: true, revisionError: null })
    try {
      const plan = await window.api.analyzeRevision(s.story.id, instruction.trim())
      // 分析结果已落盘，重载列表并聚焦新计划
      const plans = await window.api.listRevisions(s.story.id)
      set({ revisionAnalyzing: false, revisionPlans: plans, activeRevisionId: plan.id })
      return plan
    } catch (e) {
      set({ revisionAnalyzing: false, revisionError: String(e) })
      return null
    }
  },

  /** 执行已批准条目：后台任务，进度/完成/错误全走 revision://* 事件 */
  runRevision(planId) {
    const s = get()
    if (!s.story || s.revisionRunning) return false
    const plan = s.revisionPlans.find((p) => p.id === planId)
    if (!plan) {
      set({ revisionError: '找不到该改稿计划' })
      return false
    }
    if (!plan.items.some((i) => i.state === 'approved')) {
      set({ revisionError: '没有已批准的条目——请先批准要执行的章节' })
      return false
    }
    if (!s.config?.apiKey) {
      set({ revisionError: '未配置 API Key，请先到设置页填写' })
      return false
    }
    set({ revisionRunning: true, revisionProgress: null, revisionError: null, activeRevisionId: planId })
    // 结果经 revision://done / revision://error 事件回传；invoke 的 rejection 同样由 error 事件兜底
    window.api.runRevision(s.story.id, planId).catch((e) => {
      const msg = String(e)
      set({ revisionRunning: false, revisionProgress: null, revisionError: msg.includes('STOPPED') ? null : msg })
    })
    return true
  },

  abortRevision() {
    window.api.revisionAbort()
  },

  /** 修改单条目标状态并落盘（approved 是用户显式闸门） */
  async setRevisionItemState(planId, chapterId, state) {
    const s = get()
    if (!s.story) return
    const plan = s.revisionPlans.find((p) => p.id === planId)
    if (!plan) return
    const next: RevisionPlan = {
      ...plan,
      items: plan.items.map((i) => (i.chapterId === chapterId ? { ...i, state } : i))
    }
    try {
      const saved = await window.api.saveRevision(s.story.id, next)
      set({ revisionPlans: s.revisionPlans.map((p) => (p.id === planId ? saved : p)), revisionError: null })
    } catch (e) {
      set({ revisionError: String(e) })
    }
  },

  /** 批量批准全部 planned 条目（一次落盘） */
  async approveAllRevisionItems(planId) {
    const s = get()
    if (!s.story) return
    const plan = s.revisionPlans.find((p) => p.id === planId)
    if (!plan) return
    const next: RevisionPlan = {
      ...plan,
      items: plan.items.map((i) => (i.state === 'planned' ? { ...i, state: 'approved' } : i))
    }
    try {
      const saved = await window.api.saveRevision(s.story.id, next)
      set({ revisionPlans: s.revisionPlans.map((p) => (p.id === planId ? saved : p)) })
    } catch (e) {
      set({ revisionError: String(e) })
    }
  },

  /** 更新单条目修改要点并落盘 */
  async updateRevisionItemNotes(planId, chapterId, notes) {
    const s = get()
    if (!s.story) return
    const plan = s.revisionPlans.find((p) => p.id === planId)
    if (!plan) return
    const next: RevisionPlan = {
      ...plan,
      items: plan.items.map((i) => (i.chapterId === chapterId ? { ...i, notes } : i))
    }
    try {
      const saved = await window.api.saveRevision(s.story.id, next)
      set({ revisionPlans: s.revisionPlans.map((p) => (p.id === planId ? saved : p)) })
    } catch (e) {
      set({ revisionError: String(e) })
    }
  },

  /** 删除改稿计划 */
  async deleteRevisionPlan(planId) {
    const s = get()
    if (!s.story) return
    try {
      await window.api.deleteRevision(s.story.id, planId)
      set({
        revisionPlans: s.revisionPlans.filter((p) => p.id !== planId),
        activeRevisionId: s.activeRevisionId === planId ? null : s.activeRevisionId
      })
    } catch (e) {
      set({ revisionError: String(e) })
    }
  },

  /* ----- v2.5：一致性 lint 本地筛查 ----- */

  /** 本地规则扫描全书（零 LLM）：输出可疑项 + 证据 */
  async lintBook() {
    const s = get()
    if (!s.story || s.lintRunning) return
    set({ lintRunning: true, lintError: null })
    try {
      const findings = await window.api.lintBook(s.story.id)
      set({ lintFindings: findings, lintRunning: false, dismissedLint: [] })
    } catch (e) {
      set({ lintRunning: false, lintError: String(e) })
    }
  },

  /** v4.2：忽略一条 lint 可疑项（仅本会话；重新扫描后恢复） */
  dismissLintFinding(key) {
    const cur = get().dismissedLint
    if (!cur.includes(key)) set({ dismissedLint: [...cur, key] })
  },

  /** v4.2：审计问题状态流转；后端返回同步后的整本书 */
  async setAuditIssueStatus(issueId, status) {
    const s = get()
    if (!s.story) return
    try {
      const story = await window.api.setAuditIssueStatus(s.story.id, issueId, status)
      set({ story, auditError: null })
    } catch (e) {
      set({ auditError: String(e) })
    }
  },

  /** v4.2：把审计/lint 命中的章节转成一个待确认的改稿计划 */
  async createRevisionFromChapters(chapterIds, instruction, notes) {
    const s = get()
    if (!s.story) return null
    const chapters = s.story.volumes.flatMap((v) => v.chapters)
    const items = Array.from(new Set(chapterIds)).flatMap((chapterId) => {
      const idx = chapters.findIndex((c) => c.id === chapterId)
      if (idx < 0) return []
      return [
        {
          chapterId,
          chapterIdx: idx + 1,
          title: chapters[idx].title,
          impact: 'high' as const,
          notes: notes[chapterId] ?? '',
          state: 'planned' as const
        }
      ]
    })
    if (items.length === 0) return null
    const plan: RevisionPlan = {
      id: '',
      createdAt: new Date().toISOString(),
      instruction,
      status: 'planned',
      snapshotTaken: false,
      items
    }
    try {
      const saved = await window.api.saveRevision(s.story.id, plan)
      set({
        revisionPlans: [saved, ...s.revisionPlans],
        activeRevisionId: saved.id,
        revisionError: null
      })
      return saved.id
    } catch (e) {
      set({ revisionError: String(e) })
      return null
    }
  },

  /** 对单条可疑项发起 AI 复核（用户按项显式触发；Rust 返回模型原文，前端解析 JSON） */
  async lintAiReview(finding) {
    const s = get()
    if (!s.story) return
    if (!s.config?.apiKey) {
      set({ lintError: '未配置 API Key，无法进行 AI 复核' })
      return
    }
    const key = lintKey(finding)
    set({ lintReviewing: key, lintError: null })
    try {
      const raw = await window.api.lintAiReview(s.story.id, finding)
      const review = parseLintReview(raw)
      set({
        lintReviewing: null,
        lintReviews: { ...get().lintReviews, [key]: review }
      })
    } catch (e) {
      set({ lintReviewing: null, lintError: String(e) })
    }
  },

  /* ----- v2.2：章节历史版本 ----- */

  openHistory(chapterId) {
    set({ historyChapterId: chapterId })
  },

  closeHistory() {
    set({ historyChapterId: null })
  },

  /** 恢复指定备份：Rust 侧已自动备份当前正文并刷新字数；当前章则同步编辑器正文 */
  async restoreChapterVersion(chapterId, fileName) {
    const s = get()
    if (!s.story) return false
    const order = currentChapterOrder(s.story, chapterId)
    if (order <= 0) return false
    // 恢复当前章前先落盘 0.8s 防抖的脏缓冲，确保 Rust 侧强制备份捕获的是用户最新内容
    if (s.chapterId === chapterId) {
      await s.persist()
    }
    try {
      const content = await window.api.restoreChapterBackup(s.story.id, order, fileName)
      const wc = wordCount(content)
      const current = get().story
      if (current) {
        set({
          story: {
            ...current,
            volumes: current.volumes.map((v) => ({
              ...v,
              chapters: v.chapters.map((c) => (c.id === chapterId ? { ...c, wordCount: wc } : c))
            }))
          }
        })
      }
      if (get().chapterId === chapterId) {
        set({ content, savedContent: content, lastSavedAt: new Date().toISOString() })
      }
      return true
    } catch {
      return false
    }
  },

  /* ----- v2：伏笔登记表 ----- */

  async upsertForeshadow(item) {
    const s = get()
    if (!s.story) return
    const next = await window.api.foreshadowCrud(s.story.id, { op: 'upsert', item })
    set({ story: next })
  },

  async confirmForeshadow(id) {
    const s = get()
    if (!s.story) return
    const next = await window.api.foreshadowCrud(s.story.id, { op: 'confirm', id })
    set({ story: next })
  },

  async resolveForeshadow(id) {
    const s = get()
    if (!s.story) return
    const order = currentChapterOrder(s.story, s.chapterId)
    const next = await window.api.foreshadowCrud(s.story.id, { op: 'resolve', id, currentOrder: order })
    set({ story: next })
  },

  async reopenForeshadow(id) {
    const s = get()
    if (!s.story) return
    const next = await window.api.foreshadowCrud(s.story.id, { op: 'reopen', id })
    set({ story: next })
  },

  async deleteForeshadow(id) {
    const s = get()
    if (!s.story) return
    const next = await window.api.foreshadowCrud(s.story.id, { op: 'delete', id })
    set({ story: next })
  },

  async confirmAllForeshadows() {
    const s = get()
    if (!s.story) return
    const next = await window.api.foreshadowCrud(s.story.id, { op: 'autoConfirm' })
    set({ story: next })
  },

  /**
   * AI 扫描本章伏笔。
   * v2.3（R1）：不再吞错——invoke 失败（参数缺失/未配置 Key/网络异常）原样抛出，
   * 由 ForeshadowView catch 后把真实错误显示给用户（而不是误报「没有新伏笔」）。
   */
  async aiScanForeshadows() {
    const s = get()
    if (!s.story || !s.chapterId || !s.content.trim()) return 0
    const order = currentChapterOrder(s.story, s.chapterId)
    if (order <= 0) return 0
    set({ fsScanning: true })
    try {
      const before = (get().story?.foreshadows ?? []).length
      const next = await window.api.aiRecognizeForeshadows(s.story.id, order, s.content)
      const added = (next.foreshadows?.length ?? 0) - before
      set({ story: next })
      return Math.max(0, added)
    } finally {
      set({ fsScanning: false })
    }
  },

  /* ----- v2：灵感碎片箱 ----- */

  async addFragment(text) {
    const { story } = get()
    if (!story || !text.trim()) return
    const next: Story = {
      ...story,
      inspiration: [
        { id: crypto.randomUUID(), text: text.trim(), createdAt: new Date().toISOString(), used: false },
        ...(story.inspiration ?? [])
      ]
    }
    await saveStoryNow(next)
    set({ story: next })
  },

  async toggleFragmentUsed(id) {
    const { story } = get()
    if (!story) return
    const next: Story = {
      ...story,
      inspiration: (story.inspiration ?? []).map((f) => (f.id === id ? { ...f, used: !f.used } : f))
    }
    await saveStoryNow(next)
    set({ story: next })
  },

  async deleteFragment(id) {
    const { story } = get()
    if (!story) return
    const next: Story = { ...story, inspiration: (story.inspiration ?? []).filter((f) => f.id !== id) }
    await saveStoryNow(next)
    set({ story: next })
  },

  async appendFragmentToOutline(fragmentId, outlineItemId) {
    const { story } = get()
    if (!story) return
    const frag = (story.inspiration ?? []).find((f) => f.id === fragmentId)
    if (!frag) return
    const next: Story = {
      ...story,
      outline: story.outline.map((o) =>
        o.id === outlineItemId ? { ...o, summary: (o.summary ? o.summary + '\n' : '') + `〔灵感〕${frag.text}` } : o
      )
    }
    await saveStoryNow(next)
    set({ story: next })
  },

  /* ----- 逐章成书（章级流水线） ----- */

  genState: { ...EMPTY_GEN_STATE },
  autoReadOnFinish: false,

  /**
   * v2.3（R2）：流水线成功后，若生成章就是当前打开章，重读正文刷新编辑器。
   * 修复 P0-2：此前只更新 story 元数据，编辑器里仍是旧缓冲，
   * 自动保存会用旧内容覆盖刚生成的新章正文。
   */
  async syncGeneratedChapter(fresh: Story, itemId: string) {
    const cur = get()
    // v2.9.2：书籍守卫——别处的生成结果不许写回当前书
    if (!cur.story || cur.story.id !== fresh.id) return
    const chapterId = fresh.outline.find((o) => o.id === itemId)?.chapterId
    if (!chapterId) {
      set({ story: fresh })
      return
    }
    // v2.9.2：生成的非当前章也要更新 story 元数据（此前直接 return，
    // 导致 outline[].chapterId 永不回写、UI 一直显示「未生成」，用户反复重跑白烧额度）
    if (cur.chapterId !== chapterId) {
      set({ story: fresh })
      return
    }
    try {
      const content = await window.api.loadChapter(fresh.id, chapterId)
      set({
        story: fresh,
        content,
        savedContent: content,
        lastSavedAt: new Date().toISOString()
      })
    } catch {
      // 重读失败时至少同步元数据，正文保持不变（用户手动刷新可恢复）
      set({ story: fresh })
    }
  },

  async generateOne(itemId) {
    const { story } = get()
    if (!story) return false
    const item = story.outline.find((o) => o.id === itemId)
    // 生成前先把未保存缓冲与挂起的大纲改动落盘（流水线会重写该章并强制备份）
    await get().flushOutline()
    await get().persist()
    set({
      genState: { ...get().genState, running: true, currentTitle: item?.title ?? '', lastError: null },
      pipelineStage: null,
      pipelineLog: [],
      hookPickerVisible: false,
      hookPickerChapterId: null
    })
    const res = await window.api.genChapter(story.id, itemId)
    if (!res.ok || !res.story) {
      const stopped = res.error === 'STOPPED'
      set({ genState: { ...get().genState, running: false, currentTitle: '', lastError: stopped ? null : (res.error ?? '生成失败') } })
      return false
    }
    await get().syncGeneratedChapter(res.story, itemId)
    set({ genState: { ...get().genState, running: false, currentTitle: '' } })
    await get().refreshBooks()
    return true
  },

  async generateAll() {
    const { story } = get()
    if (!story) return
    if (get().genState.running) return
    const missing = pendingOutlineItems(story)
    if (!missing.length) return
    // 生成前先把未保存缓冲与挂起的大纲改动落盘
    await get().flushOutline()
    await get().persist()
    let addedWords = 0
    set({
      genState: {
        running: true,
        total: missing.length,
        done: 0,
        currentTitle: missing[0].title,
        lastError: null,
        stopRequested: false,
        startedAt: Date.now(),
        addedWords: 0,
        retryNote: null,
        shortChapters: []
      },
      pipelineStage: null,
      pipelineLog: [],
      hookPickerVisible: false,
      hookPickerChapterId: null
    })
    // v4.3：单章失败自动重试（最多 3 次，退避 1.2s / 2.4s）——
    // 一次网络波动或模型超时不该让整本「一键成书」中断
    const MAX_ATTEMPTS = 3
    /** v4.3：质量兜底——记录补写后仍偏短的章节，完成后在生成中心提示复查 */
    const shortChapters: string[] = []
    for (const item of missing) {
      if (get().genState.stopRequested) break
      set({ genState: { ...get().genState, currentTitle: item.title, retryNote: null } })
      let res = await window.api.genChapter(story.id, item.id)
      let attempt = 1
      while (!res.ok && res.error !== 'STOPPED' && !get().genState.stopRequested && attempt < MAX_ATTEMPTS) {
        set({
          genState: {
            ...get().genState,
            retryNote: `「${item.title}」生成失败，正在第 ${attempt} 次重试…`
          }
        })
        await new Promise((r) => window.setTimeout(r, 1200 * attempt))
        res = await window.api.genChapter(story.id, item.id)
        attempt += 1
      }
      if (!res.ok) {
        if (res.error !== 'STOPPED') {
          set({
            genState: {
              ...get().genState,
              running: false,
              currentTitle: '',
              lastError: res.error ?? '生成失败',
              retryNote: null
            }
          })
        } else {
          set({ genState: { ...get().genState, retryNote: null } })
        }
        break
      }
      const beforeWords = get().story ? totalStoryWords(get().story!) : 0
      if (res.story) await get().syncGeneratedChapter(res.story, item.id)
      const afterWords = get().story ? totalStoryWords(get().story!) : beforeWords
      if (afterWords > beforeWords) addedWords += afterWords - beforeWords
      // v4.3：流水线会先自动补写；补写后仍低于兜底线则记下来，完成后统一提示
      const genChapterId = res.story?.outline.find((o) => o.id === item.id)?.chapterId
      const genWords =
        (genChapterId
          ? res.story?.volumes.flatMap((v) => v.chapters).find((c) => c.id === genChapterId)?.wordCount
          : 0) ?? 0
      if (genWords > 0 && genWords < MIN_CHAPTER_WORDS) shortChapters.push(item.title)
      set({
        genState: {
          ...get().genState,
          done: get().genState.done + 1,
          addedWords,
          retryNote: null,
          shortChapters: [...shortChapters]
        }
      })
    }
    const wasStopped = get().genState.stopRequested
    set({
      genState: {
        ...get().genState,
        running: false,
        currentTitle: '',
        stopRequested: false,
        retryNote: null
      }
    })
    await get().refreshBooks()
    const storyNow = get().story
    const allDone =
      !wasStopped && !get().genState.lastError && !!storyNow && pendingOutlineItems(storyNow).length === 0
    if (allDone) {
      // v4.3：全书生成完成后自动进入质检（本地 lint + 一致性审计）
      void get().runAutoQuality()
      // v4.3：从「一句话开书」发起的一键成书，完成后直接打开成品阅读页
      if (get().autoReadOnFinish) {
        set({ autoReadOnFinish: false })
        get().setView('read')
      }
    }
  },

  stopGenerate() {
    set({ genState: { ...get().genState, stopRequested: true } })
    window.api.genStop()
  },

  /* ----- v4.3：自动质检 ----- */

  async runAutoQuality() {
    const s = get()
    if (!s.story || s.autoQuality?.running) return
    const base: AutoQualityState = {
      running: true,
      phase: 'lint',
      lintCount: 0,
      highLintCount: 0,
      auditCount: 0,
      topIssues: [],
      error: null,
      at: new Date().toISOString()
    }
    set({ autoQuality: base })
    try {
      await get().lintBook()
      const lint = get().lintFindings
      const high = lint.filter((f) => (f.confidence ?? 0) >= 80)
      const lintTop = high
        .slice(0, 2)
        .map((f) => `第 ${f.chapterIdx} 章：${LINT_RULE_LABEL[f.rule] ?? f.rule}`)
      set({
        autoQuality: {
          ...base,
          phase: 'audit',
          lintCount: lint.length,
          highLintCount: high.length,
          topIssues: lintTop
        }
      })

      const ok = await get().runAudit('whole')
      if (!ok) {
        set({
          autoQuality: {
            ...get().autoQuality!,
            running: false,
            phase: 'done',
            error: get().auditError ?? '一致性检查已停止'
          }
        })
        return
      }

      const audit = (get().story?.audit?.issues ?? []).filter((i) => (i.status ?? 'pending') === 'pending')
      const auditTop = audit.slice(0, 2).map((i) => i.description)
      set({
        autoQuality: {
          ...get().autoQuality!,
          running: false,
          phase: 'done',
          auditCount: audit.length,
          topIssues: [...lintTop, ...auditTop].slice(0, 3),
          at: new Date().toISOString()
        }
      })

      // v4.3：执行计划开启且有可疑项时，质检结束后自动创建并执行改稿（真正无人值守）
      const issueCount = high.length + audit.length
      if (get().autoRunPlan && issueCount > 0) {
        const planId = await get().createQualityRevision()
        if (planId) set({ autoRevisionPlanId: planId })
      }
    } catch (e) {
      set({
        autoQuality: {
          ...get().autoQuality!,
          running: false,
          phase: 'done',
          error: e instanceof Error ? e.message : String(e)
        }
      })
    }
  },

  dismissAutoQuality() {
    set({ autoQuality: null })
  },

  setAutoRevisionPlanId(id) {
    set({ autoRevisionPlanId: id })
  },

  async createQualityRevision() {
    const s = get()
    if (!s.story) return null
    const byIndex = new Map(s.story.volumes.flatMap((v) => v.chapters).map((c, i) => [i + 1, c.id]))
    const ids = new Set<string>()
    const notes: Record<string, string> = {}
    for (const f of s.lintFindings) {
      if ((f.confidence ?? 0) < 80) continue
      if (s.dismissedLint.includes(lintKey(f))) continue
      const id = byIndex.get(f.chapterIdx)
      if (!id) continue
      ids.add(id)
      notes[id] = notes[id] ?? `第 ${f.chapterIdx} 章：${LINT_RULE_LABEL[f.rule] ?? f.rule}`
    }
    for (const issue of s.story.audit?.issues ?? []) {
      if ((issue.status ?? 'pending') !== 'pending') continue
      for (const id of issue.chapterIds ?? []) {
        ids.add(id)
        notes[id] = notes[id] ?? issue.description
      }
    }
    if (!ids.size) return null
    const planId = await get().createRevisionFromChapters([...ids], QUALITY_REVISION_INSTRUCTION, notes)
    // v4.3：执行计划开启时，自动批准全部条目并立即执行（关闭则保持待确认计划）
    if (planId && get().autoRunPlan) {
      await get().approveAllRevisionItems(planId)
      get().runRevision(planId)
    }
    return planId
  },

  setAutoRunPlan(on) {
    try {
      localStorage.setItem('nw-auto-run-plan', on ? '1' : '0')
    } catch {
      /* 隐私模式写入失败不影响本次会话 */
    }
    set({ autoRunPlan: on })
  },

  /** v4.3：成稿体检「一键修复」——不依赖用户是否开启自动执行，直接批准并跑改稿 */
  async createAndRunQualityRevision() {
    const planId = await get().createQualityRevision()
    if (!planId) return null
    if (!get().autoRunPlan) {
      await get().approveAllRevisionItems(planId)
      get().runRevision(planId)
    }
    return planId
  },

  async exportBook(format, options) {
    const { story } = get()
    if (!story) return
    const res = await window.api.exportBook(story.id, format, options)
    if (res.ok && res.path) {
      window.alert(`✅ 已导出到：\n${res.path}`)
    } else if (res.error && res.error !== '已取消') {
      window.alert(`导出失败：${res.error}`)
    }
  },

  async exportOutline() {
    const { story } = get()
    if (!story) return
    const res = await window.api.exportOutline(story.id, story.title)
    if (res.ok && res.path) {
      window.alert(`✅ 创作地图已导出到：\n${res.path}`)
    } else if (res.error && res.error !== '已取消') {
      window.alert(`导出失败：${res.error}`)
    }
  },

  async refreshBooks() {
    const books = await window.api.listBooks()
    // 性能实测书只服务于设置页基准测试，正常用户不可见
    set({ books: books.filter((b) => b.id !== PERF_BOOK_ID) })
  },

  async createBook(title) {
    const story = await window.api.createBook(title)
    set({ story, chapterId: null, content: '', savedContent: '', lastSavedAt: null, titleDraft: '', view: 'write' })
    await get().refreshBooks()
  },

  async openBook(id, chapterId) {
    // v2.9.3：切书前中止全部后台任务（改稿/审计/分析/流水线/流式生成），
    // 否则旧任务跑完会把旧书结果写回当前 store
    abortAllBackground()
    // 切书前先把挂起的大纲改动与当前章节的未保存内容落盘；落盘失败（章节归属异常等）不阻塞开书
    await get().flushOutline()
    try {
      await get().persist()
    } catch {
      /* 落盘失败继续开书，编辑器会载入磁盘上的正文 */
    }
    const story = await window.api.loadBook(id)
    // v4.4.1：优先恢复上次所在章节；章节已被删除时回退到第一章
    const allChapters = story.volumes.flatMap((v) => v.chapters)
    const first = (chapterId ? allChapters.find((c) => c.id === chapterId) : undefined) ?? story.volumes[0]?.chapters[0]
    const content = first ? await window.api.loadChapter(id, first.id) : ''
    // v4.3：上次没写完的书，打开时恢复「继续生成」入口（一件成书可跨重启续跑）
    const pendingCount = pendingOutlineItems(story).length
    const completedCount = Math.max(0, story.outline.length - pendingCount)
    const resumedGenState =
      pendingCount > 0 && completedCount > 0 ? resumeGenState(pendingCount) : { ...EMPTY_GEN_STATE }
    set({
      story,
      chapterId: first?.id ?? null,
      chapterTitle: first?.title ?? '',
      titleDraft: first?.title ?? '',
      content,
      savedContent: content,
      lastSavedAt: null,
      // v2.9.4 修复：开书必须切到写作视图——此前不切，书架点「继续」只是把书装进内存，
      // 界面纹丝不动（看起来"点击无反应"）
      view: 'write',
      focusMode: false,
      // v2.9.4：切书重置光标与选区（沿用 selectChapter 的约定，防选区偏移带到新书）
      cursorPos: 0,
      selStart: null,
      selEnd: null,
      // v4.3：切书重置生成中心；本书若还有没写完的章节，恢复「继续生成」入口
      genState: resumedGenState,
      autoReadOnFinish: false,
      pipelineStage: null,
      autoQuality: null,
      autoRevisionPlanId: null,
      aiPreview: null,
      aiBuffer: ''
    })
    // 非关键数据载入失败不阻塞开书（此前 await，人物状态接口失败会让 openBook 整体 reject）
    void get().loadCharacterStates().catch(() => {})
    void get().loadCharacterRelations().catch(() => {})
    void get().loadStylecards()
    void get().loadDailyGoal()
    void get().loadRevisions()
    // v4.4.1：记住上次打开的书与章节，下次启动自动恢复
    try {
      localStorage.setItem('nw-last-book', id)
      if (first?.id) localStorage.setItem('nw-last-chapter', first.id)
    } catch {
      /* localStorage 不可用时忽略 */
    }
  },

  /** v2.6：WorldView 挂载/卸载/排除单条后由命令返回最新 story，直接写回 */
  setStory(story) {
    set({ story })
  },

  async closeBook(options) {
    // v2.9.3：合书前中止全部后台任务（同 openBook）
    abortAllBackground()
    await get().flushOutline()
    await get().persist()
    set({
      story: null,
      chapterId: null,
      content: '',
      savedContent: '',
      lastSavedAt: null,
      view: 'shelf',
      characterStates: [],
      characterRelations: [],
      hookPickerChapterId: null,
      hookPickerVisible: false,
      auditRunning: false,
      auditProgress: null,
      auditError: null,
      historyChapterId: null,
      analysisRunning: false,
      analysisProgress: null,
      analysisError: null,
      analysisReport: null,
      stylecards: [],
      styleRunning: false,
      styleProgress: null,
      styleError: null,
      refIndexes: [],
      refIndexRunning: false,
      refIndexProgress: null,
      refIndexError: null,
      activeRefIndexId: null,
      refAnswer: null,
      refAsking: false,
      dailyGoal: 0,
  budget: null,
  syncHint: null,
  autoArchiveMsg: null,
      toast: null,
      revisionPlans: [],
      activeRevisionId: null,
      revisionAnalyzing: false,
      revisionRunning: false,
      revisionProgress: null,
      revisionError: null,
      lintFindings: [],
      dismissedLint: [],
      lintRunning: false,
      lintError: null,
      lintReviewing: null,
      lintReviews: {},
      genState: { ...EMPTY_GEN_STATE },
      autoReadOnFinish: false,
      pipelineStage: null,
      autoQuality: null,
      autoRevisionPlanId: null,
      aiPreview: null,
      aiBuffer: ''
    })
    // v4.4.1：用户主动合书，清掉自动恢复记录（下次启动回书架）
    try {
      localStorage.removeItem('nw-last-book')
      localStorage.removeItem('nw-last-chapter')
    } catch {
      /* 忽略 */
    }
    await get().refreshBooks()
    // v4.4：关书后自动同步（开启 WebDAV 自动同步时）。延迟 2 秒，
    // 给「关书后立刻打开另一本」留出取消窗口；任何书籍/AI 任务开始都会跳过。
    if (!options?.skipAutoSync) {
      void (async () => {
        await new Promise((r) => setTimeout(r, 2000))
        const st = get()
        if (st.story || st.aiRunning || st.genState.running) return
        try {
          const wd = await window.api.webdavConfigGet()
          if (!wd.enabled || !wd.url.trim()) return
          const r = await window.api.webdavSync()
          await get().refreshBooks()
          const changed = r.uploaded + r.downloaded + r.conflicts
          if (changed > 0) {
            get().showToast(`WebDAV 自动同步：上传 ${r.uploaded}，下载 ${r.downloaded}`)
          }
          if (r.errors.length > 0) {
            get().showToast(`WebDAV 自动同步有 ${r.errors.length} 项失败，请到设置页查看`)
          }
        } catch {
          // 关书自动同步失败静默，不打断用户
        }
      })()
    }
  },

  async selectChapter(id) {
    const { story, content, savedContent, chapterId } = get()
    if (!story) return
    if (chapterId === id) return
    // v2.9.2：切章前停掉在飞的流式生成（否则增量被归属守卫丢弃、按钮永久「生成中」）
    if (get().aiRunning) get().stopAi()
    // 切章前先把当前章节的未保存内容落盘
    if (chapterId && content !== savedContent) await get().persist()
    const text = await window.api.loadChapter(story.id, id)
    const meta = story.volumes.flatMap((v) => v.chapters).find((c) => c.id === id)
    set({
      chapterId: id,
      chapterTitle: meta?.title ?? '',
      titleDraft: meta?.title ?? '',
      content: text,
      savedContent: text,
      lastSavedAt: null,
      // v2.9.2：切章重置光标与选区（否则上一章的选区偏移会带到新章，润色/扩写会替换错区间）
      cursorPos: 0,
      selStart: null,
      selEnd: null,
      // v4.3：待确认的改写候选属于上一章，切章即丢弃
      aiPreview: null
    })
    // v4.4.1：记住当前章节，下次启动恢复到这一章
    try {
      localStorage.setItem('nw-last-book', story.id)
      localStorage.setItem('nw-last-chapter', id)
    } catch {
      /* 忽略 */
    }
  },

  setContent(text) {
    set({ content: text })
  },

  setTitleDraft(text) {
    set({ titleDraft: text })
  },

  async commitTitle() {
    const { story, chapterId, titleDraft, chapterTitle } = get()
    if (!story || !chapterId || titleDraft === chapterTitle) return
    const next: Story = {
      ...story,
      volumes: story.volumes.map((v) => ({
        ...v,
        chapters: v.chapters.map((c) =>
          c.id === chapterId ? { ...c, title: titleDraft || '未命名章节' } : c
        )
      }))
    }
    await saveStoryNow(next)
    set({ story: next, chapterTitle: titleDraft || '未命名章节' })
  },

  async addChapter(volumeId, title) {
    const { story } = get()
    if (!story) return
    const next = await window.api.createChapter(story.id, volumeId, title)
    set({ story: next })
    const created = next.volumes.find((v) => v.id === volumeId)?.chapters.at(-1)
    if (created) await get().selectChapter(created.id)
  },

  async addVolume(title) {
    const { story } = get()
    if (!story) return
    const next = await window.api.createVolume(story.id, title)
    set({ story: next })
  },

  async removeChapter(id) {
    const { story, chapterId } = get()
    if (!story) return
    if (!window.confirm('确定删除这一章吗？正文会进入回收站，可稍后从目录栏恢复。')) return
    // v2.9.8：先停流式生成、flush 大纲防抖、落盘脏缓冲——否则 pending 快照的 volumes 仍含被删章，
    // 下次 flush 会把它"复活"；当前章若有未保存改动也应先落盘再删
    if (get().aiRunning) get().stopAi()
    await get().flushOutline()
    await get().persist()
    const next = await window.api.deleteChapter(story.id, id)
    if (chapterId === id) {
      const first = next.volumes.flatMap((v) => v.chapters)[0]
      const content = first ? await window.api.loadChapter(story.id, first.id) : ''
      set({
        story: next,
        chapterId: first?.id ?? null,
        chapterTitle: first?.title ?? '',
        titleDraft: first?.title ?? '',
        content,
        savedContent: content,
        lastSavedAt: null
      })
    } else {
      set({ story: next })
    }
    // v4.2：删章后改稿条目的章节序号由后端按 id 重算，这里重新拉取计划
    void get().loadRevisions().catch(() => {})
  },

  /** v4.2：回收站列表 */
  async listTrash() {
    const s = get()
    if (!s.story) return []
    try {
      return await window.api.listTrashChapters(s.story.id)
    } catch {
      return []
    }
  },

  /** v4.2：恢复回收站章节（放回原卷原位置） */
  async restoreTrash(trashId) {
    const s = get()
    if (!s.story) return false
    try {
      const story = await window.api.restoreTrashChapter(s.story.id, trashId)
      set({ story })
      void get().loadRevisions().catch(() => {})
      return true
    } catch {
      return false
    }
  },

  /** v4.2：清空回收站（不可撤销） */
  async emptyTrash() {
    const s = get()
    if (!s.story) return false
    try {
      await window.api.emptyTrash(s.story.id)
      return true
    } catch {
      return false
    }
  },

  async persist() {
    // v2.9.3：队列化落盘。原实现 `if (content === savedContent || saving) return`
    // 在保存飞行中直接丢弃本次请求 → 「切章/生成前先落盘」落空，脏缓冲被后续写入覆盖。
    // 现在改为串行队列：调用即入队，执行时取最新 state（连续调用自然合并）。
    const { story, chapterId, content, savedContent } = get()
    if (!story || !chapterId || content === savedContent) return
    // v2.9.8：捕获快照入队，而非让 doPersist 到执行时再读 state——
    // 队列积压期间若用户切了章，doPersist 读到的已是新章（content===savedContent）直接 return，
    // 旧章的脏缓冲就丢了。快照按「书/章/内容」三元组落盘，与当前视图解耦。
    const snap = { bookId: story.id, chapterId, content, savedContent }
    const run = persistQueue.then(() => doPersist(snap))
    persistQueue = run.catch(() => {})
    return run
  }
}))

/* ---------- v2.9.3：串行落盘队列 ---------- */

/** 落盘队列：所有 persist() 串行执行，避免「保存飞行中丢弃本次请求」导致的丢字 */
let persistQueue: Promise<void> = Promise.resolve()

/* ---------- v4.4：保存后 30 秒防抖上传（仅上传，不下载） ---------- */

let webdavUploadTimer: number | null = null

/**
 * 每次落盘成功后重置 30 秒计时；静置期满仍打开着书、且没有 AI 任务时，
 * 只把本地较新的书推到远端。远端有未拉取改动时后端会跳过，不会覆盖。
 */
function scheduleWebdavUpload(): void {
  if (webdavUploadTimer !== null) window.clearTimeout(webdavUploadTimer)
  webdavUploadTimer = window.setTimeout(() => {
    webdavUploadTimer = null
    void (async () => {
      const st = useStore.getState()
      if (!st.story || st.aiRunning || st.genState.running) return
      try {
        const wd = await window.api.webdavConfigGet()
        if (!wd.enabled || !wd.url.trim()) return
        await window.api.webdavSyncUploadOnly()
      } catch {
        // 静默；需要看错误时用设置页的「立即同步」
      }
    })()
  }, 30000)
}

/* ---------- v2.9.6：大纲保存（防抖 + 串行） ---------- */

/**
 * v2.9.6：大纲保存状态——pending 为最新待落盘快照，timer 为防抖句柄，queue 保证串行。
 * 原实现每次按键整本 saveStory 且并发无序（后 resolve 者覆盖前者）。
 */
const outlineSaveState: { pending: Story | null; timer: number | null; queue: Promise<void> } = {
  pending: null,
  timer: null,
  queue: Promise.resolve()
}

async function flushOutlineSave(): Promise<void> {
  const next = outlineSaveState.pending
  if (!next) return
  outlineSaveState.pending = null
  const run = outlineSaveState.queue.then(async () => {
    try {
      await window.api.saveStory(next.id, next)
    } catch (e) {
      // 落盘失败：把这份快照放回 pending，下次 flush 重试；并向用户提示
      if (!outlineSaveState.pending) outlineSaveState.pending = next
      const msg = typeof e === 'string' ? e : String(e)
      useStore.setState({ aiError: `大纲保存失败：${msg}` })
    }
  })
  outlineSaveState.queue = run.catch(() => {})
  return run
}

/**
 * v2.9.8：立即整对象保存（供 pipeline/hooks/宪法/设定卡/知识库等「非大纲」改动使用）。
 * 此前这些路径直接 saveStory，若此时大纲防抖还挂着一份 800ms 前的旧快照，
 * 随后 flush 会用旧快照把刚改的宪法/卡片/配置**回退**（Rust 侧 merge 只保护"磁盘拥有"字段，
 * 这些属于"前端拥有"字段，会被覆盖）。现在：取消挂起的防抖（next 已包含最新大纲），串行落盘。
 */
async function saveStoryNow(next: Story): Promise<void> {
  if (outlineSaveState.timer) {
    window.clearTimeout(outlineSaveState.timer)
    outlineSaveState.timer = null
  }
  // 调用方传入的 next 基于当前 story 构造，已包含最新大纲改动；丢弃过期 pending 快照
  outlineSaveState.pending = null
  const run = outlineSaveState.queue.then(async () => {
    await window.api.saveStory(next.id, next)
  })
  outlineSaveState.queue = run.catch(() => {})
  return run
}

/* ----- v4.4：自动记忆维护（书级开关 autoMemory，默认关闭） -----
 * 保存后静置 45s 再刷新，避免每敲一句就调用模型；
 * 同一章再次刷新需新增 300 字以上，且 10 分钟内不重复。 */
const MEMORY_AUTO_IDLE_MS = 45_000
const MEMORY_AUTO_MIN_CHARS = 300
let memoryAutoTimer: number | null = null
let memoryAutoLast: { bookId: string; chapterId: string; at: number; length: number } | null = null

function scheduleAutoMemory(bookId: string, chapterId: string, length: number): void {
  const story = useStore.getState().story
  if (!story || story.id !== bookId || !story.pipeline?.autoMemory) return
  if (length < MEMORY_AUTO_MIN_CHARS) return
  if (
    memoryAutoLast &&
    memoryAutoLast.bookId === bookId &&
    memoryAutoLast.chapterId === chapterId &&
    Math.abs(length - memoryAutoLast.length) < MEMORY_AUTO_MIN_CHARS &&
    Date.now() - memoryAutoLast.at < 10 * 60_000
  ) {
    return
  }
  if (memoryAutoTimer) window.clearTimeout(memoryAutoTimer)
  memoryAutoTimer = window.setTimeout(() => {
    memoryAutoTimer = null
    void runAutoMemory(bookId, chapterId)
  }, MEMORY_AUTO_IDLE_MS)
}

async function runAutoMemory(bookId: string, chapterId: string): Promise<void> {
  const s = useStore.getState()
  if (!s.story || s.story.id !== bookId || !s.story.pipeline?.autoMemory) return
  if (s.chapterId !== chapterId || s.saving || s.memoryBusy) return
  if (s.aiRunning || s.genState.running) return
  if (s.content !== s.savedContent || s.content.length < MEMORY_AUTO_MIN_CHARS) return
  useStore.setState({ memoryBusy: true })
  try {
    const fresh = await window.api.memoryRefreshChapter(bookId, chapterId, false)
    useStore.getState().applyMemoryRefresh(fresh)
    memoryAutoLast = { bookId, chapterId, at: Date.now(), length: s.content.length }
  } catch {
    // 自动维护失败保持静默，不打扰写作；下次保存再试
  } finally {
    useStore.setState({ memoryBusy: false })
  }
}

/** 单次落盘（队列内执行）：按入队时的快照落盘，回写时若视图仍是该章则更新 savedContent */
async function doPersist(snap: { bookId: string; chapterId: string; content: string; savedContent: string }): Promise<void> {
  const { bookId, chapterId, content } = snap
  if (content === snap.savedContent) return
  useStore.setState({ saving: true })
  try {
    const { wordCount, savedAt } = await window.api.saveChapter(bookId, chapterId, content)
    // v4.4：保存成功后安排防抖上传
    scheduleWebdavUpload()
    const current = useStore.getState()
    // 期间切了书：丢弃这次回写（正文已落盘到原书目录，不应污染新书状态）
    if (!current.story || current.story.id !== bookId) return
    const prevChapter =
      current.story.volumes.flatMap((v) => v.chapters).find((c) => c.id === chapterId)?.wordCount ?? 0
    const delta = Math.max(0, wordCount - prevChapter)
    const dayKey = `nw-words-${new Date().toISOString().slice(0, 10)}`
    localStorage.setItem(dayKey, String(Number(localStorage.getItem(dayKey) ?? 0) + delta))
    const view = useStore.getState()
    useStore.setState({
      story: {
        ...current.story,
        volumes: current.story.volumes.map((v) => ({
          ...v,
          chapters: v.chapters.map((c) => (c.id === chapterId ? { ...c, wordCount } : c))
        }))
      },
      // 仅当视图仍停在该章、且编辑器内容没在保存期间再次变化时，才认为「已保存」
      savedContent: view.chapterId === chapterId && view.content === content ? content : view.savedContent,
      // lastSavedAt 同理：视图已切到别的章时不冒充「该章已保存」
      lastSavedAt: view.chapterId === chapterId && view.content === content ? savedAt : view.lastSavedAt
    })
    // v4.4：自动记忆维护（有开关且内容足够长时，静置后后台刷新）
    scheduleAutoMemory(bookId, chapterId, content.length)
  } finally {
    useStore.setState({ saving: false })
  }
}

/**
 * v2.9.3：切书前统一中止所有后台任务。
 * 原实现只 abort 改稿，审计/分析/拆书/流水线/流式生成会继续跑，
 * 完成后把旧书结果写回 store（旧 story 覆盖新书、分析报告塞进新书视图）。
 */
function abortAllBackground(): void {
  const s = useStore.getState()
  if (s.aiRunning) s.stopAi()
  if (s.genState.running) s.stopGenerate()
  if (s.auditRunning) s.abortAudit()
  if (s.styleRunning) s.abortStyleAnalyze()
  if (s.revisionRunning) s.abortRevision()
  useStore.setState({
    aiRunning: false,
    aiBuffer: '',
    auditRunning: false,
    auditProgress: null,
    styleRunning: false,
    revisionRunning: false,
    revisionProgress: null,
    genState: { ...useStore.getState().genState, running: false, stopRequested: false }
  })
}

/* ---------- AI 流式接线（模块级单例监听） ---------- */

let currentReqId: string | null = null

/** v4.3：全局轻提示的自动消失定时器 */
let toastTimer: number | null = null

/**
 * v2.9.2：AI 生成上下文（归属 + 原文快照 + 选区）。
 * - 归属用于丢弃「生成中切章/切书」之后到达的增量，避免写错章节；
 * - base 快照用于润色/扩写时幂等重算选区替换（原实现多帧增量会吞字并重复）。
 */
let aiCtx: {
  reqId: string
  bookId: string
  chapterId: string
  base: string
  selStart: number | null
  selEnd: number | null
} | null = null

/** 当前打开章节的全书序号（从 1 起，未找到返回 0） */
function currentChapterOrder(story: Story, chapterId: string | null): number {
  if (!chapterId) return 0
  return story.volumes.flatMap((v) => v.chapters).findIndex((c) => c.id === chapterId) + 1
}

/** lint 可疑项的稳定 key（用于 AI 复核结论映射） */
export function lintKey(f: LintFinding): string {
  return `${f.rule}#${f.chapterIdx}#${f.character ?? ''}`
}

/**
 * 解析 AI 复核原文为结构化结论。
 * Rust 侧返回模型原文（可能带代码块围栏/前后说明），按 `{...}` 贪婪提取后解析；
 * 解析失败降级为「待定 + 原文摘要」，保证 UI 始终有内容可展示。
 */
export function parseLintReview(raw: string): { verdict: string; reason: string; suggestion: string } {
  const fallback = { verdict: 'uncertain', reason: raw.trim() || '（模型未返回内容）', suggestion: '' }
  const m = raw.match(/\{[\s\S]*\}/)
  if (!m) return fallback
  try {
    const p = JSON.parse(m[0]) as { verdict?: string; reason?: string; suggestion?: string }
    const verdict =
      p.verdict === 'confirmed' || p.verdict === 'false_positive' || p.verdict === 'uncertain'
        ? p.verdict
        : 'uncertain'
    return {
      verdict,
      reason: typeof p.reason === 'string' ? p.reason : '',
      suggestion: typeof p.suggestion === 'string' ? p.suggestion : ''
    }
  } catch {
    return fallback
  }
}

/** 依据当前模式把增量文本落到编辑器内容上 */
function applyDelta(delta: string): void {
  const s = useStore.getState()
  // v2.9.2：归属守卫——生成期间切章/切书时丢弃增量，避免续写灌进另一个章节
  if (aiCtx && (aiCtx.bookId !== s.story?.id || aiCtx.chapterId !== (s.chapterId ?? ''))) return
  const buffer = s.aiBuffer + delta
  const patch: Partial<State> = { aiBuffer: buffer }
  const replacing = !!aiCtx && aiCtx.selStart !== null && aiCtx.selEnd !== null && s.aiMode !== 'continue'

  if (!replacing) {
    // 续写/无选区：插在光标处，光标随之前移
    const pos = s.cursorPos
    patch.content = s.content.slice(0, pos) + delta + s.content.slice(pos)
    patch.cursorPos = pos + delta.length
  }
  // v4.3：润色/扩写在生成期间只更新 aiBuffer 做预览，不直接改正文；
  // 完成后由 AiPanel 展示 diff，用户点「采用」才写回（避免边写边改、无法回退）
  useStore.setState(patch)
}

tauriApi.onAiChunk((id, delta) => {
  if (id !== currentReqId) return
  applyDelta(delta)
})

tauriApi.onAiDone((id, error, finishReason) => {
  if (id !== currentReqId) return
  currentReqId = null
  const s = useStore.getState()
  const stopped = error === 'STOPPED'
  const ctx = aiCtx
  aiCtx = null
  // v4.3：选区改写（润色/扩写）生成完成后转成待确认的 diff 预览
  const selMode = s.aiMode === 'polish' || s.aiMode === 'expand'
  const canPreview =
    !stopped && !error && selMode && !!ctx &&
    ctx!.selStart !== null && ctx!.selEnd !== null && s.aiBuffer.trim().length > 0
  const preview: AiPreview | null = canPreview
    ? {
        mode: s.aiMode!,
        text: s.aiBuffer,
        base: ctx!.base,
        selStart: ctx!.selStart!,
        selEnd: ctx!.selEnd!
      }
    : null
  useStore.setState({
    aiRunning: false,
    aiError: stopped ? null : error,
    aiBuffer: '',
    // v3.0：输出被截断时提示"可再点一次"（已插入的部分保留，再点续写会接着写）
    aiTruncated: preview ? false : !stopped && !error && finishReason === 'length',
    aiPreview: preview
  })
})

/* ---------- v2：流水线事件接线 ---------- */

const STAGE_LABEL: Record<string, string> = {
  plan: '📋 章纲规划',
  draft: '✍️ 撰写初稿',
  critique: '🗡️ 毒舌编辑',
  revise: '🔧 修订',
  finalize: '🪝 章末钩子',
  foreshadow: '🕸️ 伏笔登记',
  summarize: '📝 摘要入链',
  characters: '👥 人物状态',
  done: '✅ 完成'
}

tauriApi.onPipelineStage((e) => {
  const s = useStore.getState()
  // v2.9.3：书籍守卫——切书后旧书流水线事件不再写进当前书的日志/钩子挑选卡
  if (!s.story || (e.bookId && s.story.id !== e.bookId)) return
  const entry: PipelineLogEntry = {
    stage: STAGE_LABEL[e.stage] ?? e.stage,
    message: e.message,
    at: new Date().toLocaleTimeString('zh-CN', { hour12: false })
  }
  const patch: Partial<State> = { pipelineStage: e, pipelineLog: [entry, ...s.pipelineLog].slice(0, 40) }
  // 流水线完成且带钩子候选：自动弹出钩子挑选卡（Finalize 已默认采用第 1 版，可换）
  const hooks = e.payload?.hooks ?? []
  const chapterId = e.payload?.chapterId
  if ((e.stage === 'finalize' || e.stage === 'done') && hooks.length > 0 && chapterId) {
    patch.hookPickerChapterId = chapterId
    patch.hookPickerVisible = true
  }
  useStore.setState(patch)
})

tauriApi.onForeshadowUpdated((e) => {
  const s = useStore.getState()
  // 其他书的事件忽略；当前书由命令返回值更新，流水线场景下热刷新
  if (!s.story || s.story.id !== e.bookId) return
  void (async () => {
    // v3.0：整本刷新前先落盘挂起的大纲改动，否则 loadBook 会用旧磁盘内容覆盖刚编辑的大纲
    try {
      await s.flushOutline()
    } catch {
      /* 落盘失败不阻塞热刷新 */
    }
    try {
      const fresh = await window.api.loadBook(e.bookId)
      useStore.setState({ story: fresh })
    } catch {
      /* 保持旧数据 */
    }
  })()
})

tauriApi.onCharactersUpdated((e) => {
  const s = useStore.getState()
  // 流水线提取完成后热刷新人物状态表（其他书的事件忽略）
  if (!s.story || s.story.id !== e.bookId) return
  void s.loadCharacterStates()
})

/* ---------- v2.2：审计事件接线 ---------- */

tauriApi.onAuditProgress((e) => {
  useStore.setState({ auditProgress: { batch: e.batch, totalBatches: e.totalBatches } })
})

tauriApi.onAuditDone(() => {
  // 报告落盘后 runAudit 会重载 story；这里兜底复位进度态（防止 abort 后残留）
  useStore.setState({ auditProgress: null, auditRunning: false })
})

/* ---------- v2.3：书籍分析事件接线 ---------- */

tauriApi.onAnalysisProgress((e) => {
  const s = useStore.getState()
  // 其他书的事件忽略
  if (!s.story || s.story.id !== e.bookId) return
  useStore.setState({ analysisProgress: { chunk: e.chunk, totalChunks: e.totalChunks } })
})

/* ---------- v2.4：拆书风格卡事件接线 ---------- */

tauriApi.onStylecardProgress((e) => {
  useStore.setState({ styleProgress: { current: e.current, total: e.total, phase: e.phase } })
})

tauriApi.onStylecardDone((e) => {
  const s = useStore.getState()
  const cardId = e.cardId
  const finish = async () => {
    // 新卡落盘后重载全局文风库并复位进度态
    try {
      const cards = await window.api.styleLibraryList()
      useStore.setState({ stylecards: cards.some((c) => c.id === cardId) ? cards : s.stylecards })
    } catch {
      /* 保持旧列表 */
    }
    const patch: Partial<State> = { styleRunning: false, styleProgress: null }
    // 有书时后端会把它设为该书挂载卡，本地 story 同步更新（不重读 story.json，避免覆盖未保存编辑）
    if (s.story) patch.story = { ...s.story, styleCardId: cardId }
    useStore.setState(patch)
  }
  void finish()
})

tauriApi.onStylecardError((e) => {
  useStore.setState({
    styleRunning: false,
    styleProgress: null,
    styleError: e.error
  })
})

/* ---------- v4.7：长书索引事件接线 ---------- */

tauriApi.onRefIndexProgress((e) => {
  useStore.setState({ refIndexProgress: { current: e.current, total: e.total } })
})

tauriApi.onRefIndexDone((e) => {
  const s = useStore.getState()
  const has = s.refIndexes.some((m) => m.id === e.meta.id)
  useStore.setState({
    refIndexRunning: false,
    refIndexProgress: null,
    refIndexes: has
      ? s.refIndexes.map((m) => (m.id === e.meta.id ? e.meta : m))
      : [e.meta, ...s.refIndexes],
    activeRefIndexId: e.meta.id
  })
})

tauriApi.onRefIndexError((e) => {
  useStore.setState({ refIndexRunning: false, refIndexProgress: null, refIndexError: e.error })
})

/* ---------- v2.5：改稿执行事件接线 ---------- */

tauriApi.onRevisionProgress((e) => {
  // QA P3-5：按 planId 过滤——旧计划尾部事件不得覆盖新计划进度
  const s = useStore.getState()
  if (e.planId !== s.activeRevisionId) return
  useStore.setState({ revisionProgress: e })
})

tauriApi.onRevisionDone((e) => {
  // QA P3-5：done 同样按 planId 过滤（payload 带 planId；不匹配视为旧计划尾部事件，丢弃）
  const s = useStore.getState()
  if (e.planId !== s.activeRevisionId) return
  const finish = async () => {
    // 执行完成后重载计划列表（条目状态已在 Rust 侧落盘）与书籍元数据（章节已改写）
    let qualityPlan = false
    if (s.story) {
      try {
        // v3.0：整本刷新前先 flush 大纲防抖，避免改稿完成后的 loadBook 覆盖刚编辑的大纲
        await s.flushOutline()
        const plans = await window.api.listRevisions(s.story.id)
        const plan = plans.find((p) => p.id === e.planId)
        let fresh = await window.api.loadBook(s.story.id)
        // v4.3：体检/质检触发的改稿完成后，把被改写章节上的审计问题标记为已解决，
        // 避免下次体检对同一批问题反复报错、反复创建改稿计划
        if (plan?.instruction === QUALITY_REVISION_INSTRUCTION) {
          qualityPlan = true
          const revised = new Set(plan.items.filter((i) => i.state === 'executed').map((i) => i.chapterId))
          const ids = (fresh.audit?.issues ?? [])
            .filter((i) => (i.status ?? 'pending') === 'pending')
            .filter((i) => (i.chapterIds ?? []).some((id) => revised.has(id)))
            .map((i) => i.id)
            .filter((id): id is string => !!id)
          for (const id of ids) fresh = await window.api.setAuditIssueStatus(fresh.id, id, 'resolved')
        }
        useStore.setState({ revisionPlans: plans, story: fresh })
      } catch {
        /* 重载失败保持旧数据，用户可手动刷新 */
      }
    }
    // v4.3：体检计划执行完后重跑本地筛查，让体检页的章节清单反映改写后的状态（零模型调用）
    if (qualityPlan) void useStore.getState().lintBook()
    useStore.setState({ revisionRunning: false, revisionProgress: null })
    // v2.9.8：截断跳过的章保持"已批准"可重试，告知用户
    const skipped = e.skippedTruncated ?? 0
    if (skipped > 0) {
      useStore.setState({
        aiError: `有 ${skipped} 章重写输出被截断，已保留原稿未覆盖；可对该章单独重试`
      })
    }
  }
  void finish()
})

tauriApi.onRevisionError((e) => {
  // QA P3-5：error 同样按 planId 过滤（payload 带 planId；旧计划尾部错误不覆盖当前 UI 状态）
  const s = useStore.getState()
  if (e.planId !== s.activeRevisionId) return
  useStore.setState({
    revisionRunning: false,
    revisionProgress: null,
    revisionError: e.error.includes('STOPPED') ? null : e.error
  })
})

export { wordCount, AUTOSAVE_DELAY }
