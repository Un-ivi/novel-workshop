/** 卷（一部书可分多卷，支撑超长篇） */
export interface Volume {
  id: string
  title: string
  chapters: ChapterMeta[]
  /** v3.2 本卷大纲（三级大纲第二级；旧稿缺省为空） */
  outline?: string
}

/** 章节元信息（正文存在独立的 chapters/<id>.md 中） */
export interface ChapterMeta {
  id: string
  title: string
  wordCount: number
  updatedAt: string
  /** 前情摘要（剧情档案） */
  summary?: string
  /** 已采用的章末钩子 */
  hook?: string
  /** 章末钩子 3 版候选 */
  hooks?: string[]
  /** 张力曲线期望强度（0-10） */
  tensionTarget?: number
  /** 流水线修订前的 AI 初稿（v2.3，供「对比初稿」差异视图） */
  draft?: string
}

/** v4.2：章节回收站记录（正文存独立 md，列表只回传元数据） */
export interface TrashChapter {
  trashId: string
  chapter: ChapterMeta
  volumeId: string
  volumeTitle: string
  /** 删除时的全书序号（展示用） */
  order: number
  index: number
  deletedAt: string
}

/** 伏笔状态机 */
export type ForeshadowStatus = 'pendingConfirm' | 'planted' | 'due' | 'resolved'

/** 伏笔登记表条目（v2） */
export interface ForeshadowItem {
  id: string
  title: string
  desc: string
  keywords: string[]
  /** 埋设章（全书序号，从 1 起；v4.2 起为派生缓存） */
  plantChapter: number
  /** v4.2：埋设章 id（权威值；旧稿读取时由后端回填） */
  plantChapterId?: string
  status: ForeshadowStatus
  /** 期望回收章 */
  dueChapter?: number
  /** v4.2：期望回收章 id（章节已存在时由后端回填） */
  dueChapterId?: string
  resolvedChapter?: number
  /** v4.2：回收章 id（权威值） */
  resolvedChapterId?: string
  /** true = 全自动入账 */
  auto: boolean
}

/** 章级流水线阶段开关（书级） */
export interface PipelineConfig {
  plan: boolean
  draft: boolean
  critique: boolean
  revise: boolean
  maxReviseRounds: number
  /** 每章流水线自动提取/更新人物状态 */
  updateCharacters: boolean
  /** v4.4：手动写作保存后自动刷新本章剧情档案（默认关闭） */
  autoMemory?: boolean
}

/** v4.4：记忆维护进度事件 */
export interface MemoryProgressEvent {
  bookId: string
  done: number
  total: number
  title: string
}

/** v4.4：记忆维护单章错误事件 */
export interface MemoryErrorEvent {
  bookId: string
  title: string
  error: string
}

/** 分层记忆条目 */
export interface MemoryEntry {
  key: string
  text: string
}

/** 分层记忆（卷摘要 / 场景摘要） */
export interface StoryMemory {
  volSummaries: MemoryEntry[]
  sceneSummaries: MemoryEntry[]
}

/** 章末钩子配置 */
export interface HooksConfig {
  enabled: boolean
  /** 悬念反转 / 危机 / 谜团 / 情绪爆点 */
  type?: string
}

/** 张力曲线/节拍器配置 */
export interface TensionConfig {
  enabled: boolean
  /** 起承转合节拍模板，如 [0.3, 0.5, 0.9, 0.6] */
  beatProfile: number[]
}

/** 灵感碎片箱条目 */
export interface InspirationFragment {
  id: string
  text: string
  createdAt: string
  used: boolean
}

/** v3.2 故事圣经：一本书的定海神针，写作时常驻参照 */
export interface StoryBible {
  /** 一句话卖点 / 核心钩子 */
  logline: string
  /** 主题内核 */
  theme: string
  /** 基调与文风 */
  tone: string
  /** 主角弧线（从哪来 → 到哪去） */
  protagonistArc: string
  /** 世界规则（不可违背的硬设定） */
  worldRules: string
  /** 核心冲突 */
  mainConflict: string
  /** 禁忌红线（AI 不可触碰的内容） */
  taboo: string
  /** 其他备注 */
  notes: string
}

/** 一本书的结构化档案 */
export interface Story {
  id: string
  title: string
  createdAt: string
  updatedAt: string
  volumes: Volume[]
  /** 故事宪法：题材/基调/文风/视角，续写时常驻注入 */
  constitution: string
  /** 设定卡库：角色/世界观/大纲 */
  cards: SettingCard[]
  /** 故事种子：灵感对话的产出（可为空=未做过灵感整理） */
  seed: StorySeed | null
  /** 章节大纲 */
  outline: OutlineItem[]
  /** 知识库：按需拉取的背景资料 */
  knowledge: KnowledgeItem[]
  /* ----- v2 新增 ----- */
  /** 章级流水线阶段开关 */
  pipeline: PipelineConfig
  /** 伏笔登记表 */
  foreshadows: ForeshadowItem[]
  /** 分层记忆 */
  memory: StoryMemory
  /** 章末钩子配置 */
  hooks: HooksConfig
  /** 张力曲线/节拍器配置 */
  tension: TensionConfig
  /** 灵感碎片箱 */
  inspiration: InspirationFragment[]
  /** 人物状态表（每章追踪，注入后续章 prompt） */
  characterStates: CharacterState[]
  /** 最近一次全书一致性审计报告（v2.2，旧稿缺省为空） */
  audit?: AuditReport | null
  /** v2.4 已挂载风格卡 id（单一挂载） */
  styleCardId?: string | null
  /** v2.6 挂载的共享世界观库（整库挂载 + 书侧排除单条） */
  sharedRefs?: WorldRef[]
  /** v2.6 封面文件名（约定 cover.png；缺省无封面） */
  cover?: string | null
  /** v3.2 故事圣经（旧稿缺省为空） */
  bible?: StoryBible
  /** v3.2 全书大纲（三级大纲第一级；旧稿缺省为空） */
  bookOutline?: string
  /** v4.1 人物关系边（故事地图；旧稿缺省为空） */
  characterRelations?: CharacterRelation[]
}

/* ----- v2.6 多书世界观共享 ----- */

/** 共享世界观条目类型（对齐知识库枚举） */
export type WorldEntryType = 'character' | 'faction' | 'location' | 'rule' | 'misc'

/** 共享世界观条目（shared-worlds/<worldId>/entries/<entryId>.json） */
export interface WorldEntry {
  id: string
  type: WorldEntryType
  title: string
  aliases: string[]
  fields: { label: string; value: string }[]
  notes?: string
  updatedAt: string
}

/** 共享世界观库元信息 */
export interface WorldMeta {
  id: string
  name: string
  createdAt: string
  updatedAt: string
  entryCount: number
}

/** 共享世界观库（列表/详情返回） */
export interface WorldSummary {
  meta: WorldMeta
  entries: WorldEntry[]
}

/** 书侧共享库引用（story.sharedRefs 元素） */
export interface WorldRef {
  worldId: string
  /** 书侧排除的条目 id（不注入 prompt） */
  excluded: string[]
  /** 上次同步检查时间 */
  syncedAt?: string | null
}

/** 上游更新对账报告（仅提示，不自动改写） */
export interface WorldSyncReport {
  updates: string[]
  missing: string[]
  syncedAt: string
}

/* ----- v2.6 整书备份/导出归档 ----- */

/** .nwarc 包内条目 */
export interface ArchiveEntry {
  path: string
  size: number
}

/** .nwarc 包清单（manifest.json） */
export interface ArchiveManifest {
  format: string
  formatVersion: number
  appVersion: string
  createdAt: string
  bookName: string
  bookId: string
  includeVersions: boolean
  entries: ArchiveEntry[]
  checksum: string
}

/** 归档预检结果 */
export interface ArchiveCheckResult {
  ok: boolean
  error?: string
  manifest?: ArchiveManifest
  bookIdExists: boolean
  nameConflict: boolean
}

/** 导入归档结果 */
export interface ArchiveImportResult {
  ok: boolean
  error?: string
  bookId?: string
  overwrote: boolean
}

/** 归档进度事件（archive://progress） */
export interface ArchiveProgressEvent {
  phase: 'collect' | 'pack' | 'unpack' | 'verify' | 'replace' | 'done'
  current: number
  total: number
}

/* ----- v4.3：存量书稿导入（txt/md） ----- */

/** 导入预览：单章 */
export interface ManuscriptChapterPreview {
  title: string
  wordCount: number
}

/** 导入预览：单卷 */
export interface ManuscriptVolumePreview {
  title: string
  chapters: ManuscriptChapterPreview[]
}

/** 导入预览（不含正文） */
export interface ManuscriptPreview {
  title: string
  volumes: ManuscriptVolumePreview[]
  totalChapters: number
  totalWords: number
}

/** 导入结果 */
export interface ManuscriptImportResult {
  ok: boolean
  error?: string
  bookId?: string
  title?: string
  totalChapters: number
  totalWords: number
}

/* ----- v2.6 封面 ----- */

/** 封面生成 API 配置（OpenAI-compatible images 端点） */
export interface ImageApiConfig {
  baseUrl: string
  apiKey: string
  model: string
  /** 请求尺寸（如 1024x1024，可空） */
  size?: string | null
}

/** 封面命令返回 */
export interface CoverResult {
  ok: boolean
  /** cover.png 绝对路径（预览用 convertFileSrc） */
  path?: string
  error?: string
}

/** 人物状态机：每章更新人物位置/状态，治长篇 AI 忘记人物当前状态 */
export interface CharacterState {
  name: string
  aliases: string[]
  location: string
  condition: string
  possessions: string[]
  emotion: string
  /** 最后更新的章（全书序号，1 起；0 = 手动录入未关联章节） */
  updatedChapter: number
}

/** 人物关系边（v4.1 故事地图；手动维护，仅展示与参考，不参与 prompt 注入） */
export interface CharacterRelation {
  id: string
  /** 起点人物（CharacterState.name） */
  from: string
  /** 终点人物 */
  to: string
  /** 关系类型：师徒 / 亲属 / 盟友 / 敌对 / 爱慕 / 其他 */
  kind: string
  note: string
  createdAt: string
}

/* ----- 知识库 ----- */

/** 知识条目：正文出现标题/别称时自动拉取注入，勾选「常驻」则每次都带 */
export interface KnowledgeItem {
  id: string
  title: string
  /** 触发别称（正文出现即拉取） */
  aliases: string[]
  /** 知识正文（建议 100-500 字） */
  content: string
  /** 常驻拉取：不依赖关键词，每次续写/成章都带上 */
  pinned?: boolean
  updatedAt: string
}

/* ----- 灵感 → 大纲 ----- */

/** 故事种子：结构化的想法档案，大纲生成的输入 */
export interface StorySeed {
  title: string
  genre: string
  /** 一句话核心设定 */
  premise: string
  protagonist: string
  world: string
  conflict: string
  /** 基调与文风 */
  tone: string
}

/** 章末钩子类型 */
export type HookType = '悬念反转' | '危机' | '谜团' | '情绪爆点'

/** 章纲条目（逐章生成时按序落成章节） */
export interface OutlineItem {
  id: string
  title: string
  /** 本章剧情梗概（含章末钩子） */
  summary: string
  /** 已生成的正文章节 id */
  chapterId?: string
  /** 章末钩子类型（大纲项指定） */
  hookType?: HookType
  /** 张力目标强度（大纲项指定） */
  tensionTarget?: number
}

/** 书籍列表条目 */
export interface BookMeta {
  id: string
  title: string
  updatedAt: string
  totalChapters: number
  totalWords: number
}

/* ----- 设定库与上下文注入 ----- */

/** 设定卡类型 */
export type CardKind = 'character' | 'world' | 'plot'

/** 设定卡：正文出现标题或别称即注入续写上下文 */
export interface SettingCard {
  id: string
  kind: CardKind
  title: string
  /** 触发别称（如角色的外号/全名） */
  aliases: string[]
  /** 结构化字段（标签 → 内容） */
  fields: { label: string; value: string }[]
  /** 补充备注 */
  notes?: string
  /** 常驻注入：不依赖关键词，每次续写都带上 */
  alwaysInject?: boolean
  updatedAt: string
  /** v2.6 派生副本来源（共享世界观条目 id；缺省 = 本书自有设定） */
  derivedFrom?: string | null
  /** v2.6 派生副本来源库名（仅展示） */
  worldSourceName?: string | null
}

/** 注入引擎挑选后传给主进程的精简卡（避免整库传输） */
export interface InjectCard {
  kind: CardKind
  title: string
  aliases: string[]
  fields: { label: string; value: string }[]
  notes?: string
}

/** 一次性（非流式）生成请求：设定卡 / 故事宪法等结构化产出 */
export interface GenRequest {
  config: LlmConfig
  system: string
  user: string
  maxTokens?: number
}

/* ----- v4.4：WebDAV 同步 ----- */

export interface WebdavConfig {
  url: string
  username: string
  password: string
  /** 启动时自动同步 */
  enabled: boolean
  lastSyncAt?: string | null
}

export interface WebdavSyncSummary {
  uploaded: number
  downloaded: number
  conflicts: number
  skipped: number
  errors: string[]
  lastSyncAt: string
}

export interface WebdavProgressEvent {
  phase: string
  current: number
  total: number
  message: string
}

/** AI 操作模式 */
export type AiMode = 'continue' | 'polish' | 'expand' | 'test'

/** v4.4.2：单个服务商的独立凭据（切换服务商时各自记忆） */
export interface ProviderProfile {
  baseUrl: string
  apiKey: string
  model: string
}

/** 用户本地保存的 LLM 配置（OpenAI 兼容协议） */
export interface LlmConfig {
  /** 提供商标识：deepseek / kimi / glm / qwen / custom */
  provider: string
  /** OpenAI 兼容 base URL，如 https://api.deepseek.com/v1 */
  baseUrl: string
  apiKey: string
  model: string
  /** v4.4.2：每个服务商各自保存的凭据，key 为 provider；切换时互不覆盖 */
  providerProfiles?: Record<string, ProviderProfile>
  /** 毒舌编辑预设（可选，缺省回落主模型） */
  editor?: LlmConfig
  /** v2.10：写作模型预设（初稿/摘要/伏笔/人物/续写/润色/扩写；缺省回落主模型） */
  drafter?: LlmConfig
  /** v2.10：输入单价（元 / 百万 token；0 = 未知） */
  priceInput?: number
  /** v2.10：输出单价（元 / 百万 token；0 = 未知） */
  priceOutput?: number
  /** v2.10：模型输出上限（润色/扩写动态预算取 min） */
  maxOutputTokens?: number | null
}

/** v2.10：预算总览（get_budget_overview 返回） */
export interface BudgetOverview {
  usedCny: number
  usedTokens: number
  calls: number
  truncated: number
  budget: number
  unit: 'cny' | 'token'
  ratio: number
  blockEnabled: boolean
  blocked: boolean
  monthLabel: string
}

/** 发起一次 AI 流式请求 */
export interface AiRequest {
  requestId: string
  mode: AiMode
  config: LlmConfig
  /** 书名（供续写上下文） */
  title: string
  /** 光标前的正文片段（续写用，约 2000 字） */
  text: string
  /** 选中文本（润色/扩写用） */
  selText?: string
  /** v4.3：选区指令的额外要求（如「更紧张一点」） */
  instruction?: string
  /** 故事宪法（常驻注入） */
  constitution?: string
  /** 已匹配待注入的设定卡 */
  cards?: InjectCard[]
  /** 已匹配待注入的知识条目（按需拉取） */
  knowledge?: { title: string; content: string }[]
  /** 书籍 id（v2.2：用量归账到 novels/<书>/usage.json） */
  bookId?: string
  /** 当前章的全书序号（v2.2：用量按章统计） */
  chapterIdx?: number
}

/** 流式回调签名 */
export type AiChunkListener = (requestId: string, delta: string) => void
/** v3.0：finishReason "length" = 输出被截断（续写可再点一次）；provider 未回时为 null */
export type AiDoneListener = (requestId: string, error: string | null, finishReason?: string | null) => void

/* ----- 流水线事件 ----- */

/** pipeline://stage 载荷 */
export interface PipelineStageEvent {
  bookId: string
  itemId: string
  /** plan | draft | critique | revise | finalize | foreshadow | summarize | done */
  stage: string
  message: string
  round?: number
  payload?: {
    beats?: string
    hookType?: string
    tensionTarget?: number
    length?: number
    preview?: string
    issues?: { kind: string; severity: string; desc: string }[]
    verdict?: string
    hooks?: string[]
    chosen?: string
    chapterId?: string
    wordCount?: number
    [k: string]: unknown
  }
}

/** foreshadow://updated 载荷 */
export interface ForeshadowUpdatedEvent {
  bookId: string
  added?: number
}

/** characters://updated 载荷 */
export interface CharactersUpdatedEvent {
  bookId: string
  /** 更新后的状态表条数 */
  count?: number
}

/** 伏笔 CRUD 操作 */
export type ForeshadowOp = 'upsert' | 'delete' | 'confirm' | 'resolve' | 'reopen' | 'autoConfirm'

/** 伏笔 CRUD 参数 */
export interface ForeshadowCrudArgs {
  op: ForeshadowOp
  item?: ForeshadowItem
  id?: string
  currentOrder?: number
}

/* ----- 章节历史版本 / 审计 / 用量（v2.2） ----- */

/** 章节备份条目（list_chapter_backups 返回） */
export interface ChapterBackupInfo {
  fileName: string
  /** 显示用时间戳（2026-12-05T10:30:00） */
  timestamp: string
  wordCount: number
}

/** 审计问题类型 */
export type AuditIssueType = '人设' | '时间线' | '伏笔' | '设定矛盾' | '文风'

/** 审计问题条目（type 键为 LLM/UI 约定） */
export interface AuditIssue {
  /** v4.2：稳定标识（旧报告由后端加载时补齐） */
  id?: string
  /** v4.2：pending | ignored | resolved（旧报告默认 pending） */
  status?: 'pending' | 'ignored' | 'resolved' | string
  /** 涉及章节（全书序号，从 1 起；v4.2 起为派生缓存） */
  chapterRefs: number[]
  /** v4.2：涉及章节 id（权威值；旧报告由后端按序号回填） */
  chapterIds?: string[]
  type: AuditIssueType | string
  description: string
  suggestion: string
}

/** 审计报告（story.audit） */
export interface AuditReport {
  runAt: string
  /** whole | volume */
  scope: string
  issues: AuditIssue[]
}

/** audit://progress 载荷 */
export interface AuditProgressEvent {
  batch: number
  totalBatches: number
}

/** audit://done 载荷 */
export interface AuditDoneEvent {
  bookId: string
  issueCount: number
}

/** 单次 LLM 用量明细（usage.json entries） */
export interface UsageEntry {
  ts: string
  stage: string
  chapterIdx?: number
  model: string
  promptTokens: number
  completionTokens: number
  /** true = provider 未返回 usage，按字符粗估 */
  estimated: boolean
}

export interface UsageStageStat {
  stage: string
  calls: number
  promptTokens: number
  completionTokens: number
}

export interface UsageChapterStat {
  chapterIdx: number
  promptTokens: number
  completionTokens: number
}

export interface UsageDayStat {
  day: string
  promptTokens: number
  completionTokens: number
}

/** 用量汇总（get_usage 返回；只展示 token 数，不做价格换算） */
export interface UsageSummary {
  totalCalls: number
  totalPromptTokens: number
  totalCompletionTokens: number
  stages: UsageStageStat[]
  chapters: UsageChapterStat[]
  days: UsageDayStat[]
  /** 最近 20 条明细（新→旧） */
  recent: UsageEntry[]
}

/* ----- v2.7：备份管理 ----- */

/** 备份设置（config.json，serde default 零迁移） */
export interface BackupSettings {
  lastArchiveAt: string | null
  /** 过期快照清理天数；null = 永不清理 */
  snapshotCleanupDays: number | null
  archiveReminderEnabled: boolean
  archiveReminderDays: number
  /** v2.10：自动归档周期（天；0 = 关） */
  autoArchiveDays: number
  /** v2.10：每本书保留份数（0 = 不限） */
  autoArchiveKeep: number
  lastAutoArchiveAt: string | null
}

/** pre-import 快照信息 */
export interface SnapshotInfo {
  name: string
  bookId: string
  createdAt: string
  sizeBytes: number
}

/** 世界观条目冲突状态（保存前三选一确认框） */
export interface WorldEntryConflict {
  exists: boolean
  /** 现有条目标题（不存在为空串） */
  existingTitle: string
  nameMatches: boolean
}

/* ----- v4.3：范围 / 平台化导出 ----- */

/** 平台模板：通用 / 起点 / 番茄 / 晋江 */
export type ExportPlatform = 'plain' | 'qidian' | 'fanqie' | 'jj'

/** 导出范围与平台参数（全部缺省 = 全书通用导出） */
export interface ExportOptions {
  /** 只导出某一卷（卷 id；空 = 全部卷） */
  volumeId?: string | null
  /** 起始章（全书连续序号，1-based） */
  chapterFrom?: number | null
  /** 结束章（含） */
  chapterTo?: number | null
  /** 平台模板（仅 TXT 生效） */
  platform?: ExportPlatform
}

/** 渲染进程可调用的 API（Tauri 适配层实现，同名同签名） */
export interface Api {
  /* ----- v2.6：整书备份/导出归档 ----- */
  /** 导出整书为 .nwarc（弹保存对话框；includeVersions 决定是否打包历史快照） */
  exportArchive(bookId: string, includeVersions: boolean): Promise<{ ok: boolean; path?: string; error?: string }>
  /** 归档预检（读 manifest，不做导入） */
  archiveCheck(path: string): Promise<ArchiveCheckResult>
  /** 导入归档（mode = overwrite/rename/cancel；newTitle 仅 rename 时传入） */
  importArchive(path: string, mode: string, newTitle?: string | null): Promise<ArchiveImportResult>
  /** 打开文件选择对话框选 .nwarc */
  pickArchiveFile(): Promise<string | null>
  /** archive://progress 事件订阅 */
  onArchiveProgress(listener: (e: ArchiveProgressEvent) => void): () => void
  /** archive://done 事件订阅 */
  onArchiveDone(listener: (name: string) => void): () => void
  /** archive://error 事件订阅 */
  onArchiveError(listener: (msg: string) => void): () => void

  /* ----- v4.3：存量书稿导入（txt/md） ----- */
  /** 打开文件选择对话框选 txt/md 书稿 */
  pickManuscriptFile(): Promise<string | null>
  /** 导入预检：识别分卷分章（只回标题与字数） */
  manuscriptPreview(path: string): Promise<ManuscriptPreview>
  /** 正式导入为新书；title 为空时用文件名 */
  importManuscript(path: string, title?: string | null): Promise<ManuscriptImportResult>

  /* ----- v2.6：多书世界观共享 ----- */
  worldList(): Promise<WorldSummary[]>
  worldCreate(name: string): Promise<WorldMeta>
  worldGet(worldId: string): Promise<WorldSummary>
  worldSaveEntry(worldId: string, entry: WorldEntry, overwrite?: boolean): Promise<WorldEntry>
  /** v2.7：查询条目冲突状态（保存前弹三选一确认框用） */
  worldEntryConflict(worldId: string, entryId: string, title: string): Promise<WorldEntryConflict>
  worldDeleteEntry(worldId: string, entryId: string): Promise<void>
  worldDelete(worldId: string): Promise<void>
  worldMount(bookId: string, worldId: string): Promise<Story>
  worldUnmount(bookId: string, worldId: string): Promise<Story>
  worldExclude(bookId: string, worldId: string, entryId: string, excluded: boolean): Promise<Story>
  worldDerive(bookId: string, worldId: string, entryId: string): Promise<SettingCard>
  worldSync(bookId: string, worldId: string): Promise<WorldSyncReport>
  /** v4.0.1：导出单个世界观库为 JSON 包 */
  worldExport(worldId: string, worldName: string): Promise<{ ok: boolean; path?: string; error?: string }>
  /** v4.0.1：从 JSON 包导入为新的世界观库 */
  worldImport(): Promise<{ ok: boolean; meta?: WorldMeta; error?: string }>
  /** world://updated 事件订阅（payload = worldId） */
  onWorldUpdated(listener: (worldId: string) => void): () => void

  /* ----- v2.6：封面 ----- */
  /** 读取封面生成 API 配置（未配置返回 null） */
  imageApiGet(): Promise<ImageApiConfig | null>
  /** 保存封面生成 API 配置（传 null 清除） */
  imageApiSave(config: ImageApiConfig | null): Promise<void>
  coverGenerate(bookId: string, prompt: string): Promise<CoverResult>
  coverImport(bookId: string, sourcePath: string): Promise<CoverResult>
  coverRemove(bookId: string): Promise<void>
  coverGet(bookId: string): Promise<string | null>
  coverCancel(): void
  /** 打开文件选择对话框选本地图片 */
  pickImageFile(): Promise<string | null>

  listBooks(): Promise<BookMeta[]>
  createBook(title: string): Promise<Story>
  loadBook(bookId: string): Promise<Story>
  loadChapter(bookId: string, chapterId: string): Promise<string>
  saveChapter(bookId: string, chapterId: string, content: string): Promise<{ wordCount: number; savedAt: string }>
  createChapter(bookId: string, volumeId: string, title: string): Promise<Story>
  createVolume(bookId: string, title: string): Promise<Story>
  deleteChapter(bookId: string, chapterId: string): Promise<Story>
  /** v4.2：章节回收站（列表 / 恢复 / 清空） */
  listTrashChapters(bookId: string): Promise<TrashChapter[]>
  restoreTrashChapter(bookId: string, trashId: string): Promise<Story>
  emptyTrash(bookId: string): Promise<void>
  saveStory(bookId: string, story: Story): Promise<void>

  /* ----- LLM 配置与流式 AI ----- */
  loadConfig(): Promise<LlmConfig | null>
  saveConfig(config: LlmConfig): Promise<void>
  /** v4.4.2：拉取服务商模型列表（GET /models） */
  listModels(baseUrl: string, apiKey: string): Promise<string[]>
  aiStart(req: AiRequest): Promise<{ ok: boolean; error?: string }>
  aiAbort(requestId: string): void
  onAiChunk(listener: AiChunkListener): () => void
  onAiDone(listener: AiDoneListener): () => void

  /* ----- 一次性结构化生成（设定卡/故事宪法） ----- */
  aiGenerate(req: GenRequest): Promise<{ ok: boolean; text?: string; error?: string }>

  /* ----- 章级流水线与导出 ----- */
  /** 按章纲流水线生成一章（阻塞式，返回最新 Story；阶段进度走 onPipelineStage） */
  genChapter(bookId: string, itemId: string): Promise<{ ok: boolean; error?: string; story?: Story }>
  /** 中止当前正在生成的章节 */
  genStop(): void
  /** 导出全书（弹保存对话框；v2.3 支持 epub；v4.3 支持范围与平台模板） */
  exportBook(
    bookId: string,
    format: 'txt' | 'md' | 'epub',
    options?: ExportOptions
  ): Promise<{ ok: boolean; path?: string; error?: string }>
  /** v3.2：导出创作地图（故事圣经 + 三级大纲，Markdown） */
  exportOutline(bookId: string, bookTitle: string): Promise<{ ok: boolean; path?: string; error?: string }>

  /* ----- 伏笔登记表（v2） ----- */
  aiRecognizeForeshadows(bookId: string, chapterOrder: number, text: string): Promise<Story>
  foreshadowCrud(bookId: string, args: ForeshadowCrudArgs): Promise<Story>

  /* ----- 分层记忆（v2） ----- */
  memoryGet(bookId: string, chapterId: string): Promise<StoryMemory>
  memoryUpdate(bookId: string, chapterId: string, layer: 'vol' | 'scene', text: string): Promise<Story>
  /* ----- v4.4：记忆自动维护 ----- */
  /** 刷新单章剧情档案（updateCharacters 默认 true），返回最新整书 */
  memoryRefreshChapter(bookId: string, chapterId: string, updateCharacters?: boolean): Promise<Story>
  /** 补全全书缺失的剧情档案（导入旧稿/手动写作章节） */
  memoryRefreshMissing(bookId: string): Promise<Story>
  /** v4.4：更新全书各卷的卷摘要（远层记忆） */
  memoryRefreshVolumes(bookId: string): Promise<Story>
  memoryRefreshAbort(): void
  onMemoryProgress(listener: (e: MemoryProgressEvent) => void): () => void
  onMemoryError(listener: (e: MemoryErrorEvent) => void): () => void

  /* ----- v4.4：WebDAV 同步 ----- */
  webdavConfigGet(): Promise<WebdavConfig>
  webdavConfigSave(config: WebdavConfig): Promise<WebdavConfig>
  webdavTest(url: string, username: string, password: string): Promise<string>
  webdavSync(): Promise<WebdavSyncSummary>
  /** v4.4：仅上传模式（保存后防抖同步，不下载、不推进同步时间） */
  webdavSyncUploadOnly(): Promise<WebdavSyncSummary>
  onWebdavProgress(listener: (e: WebdavProgressEvent) => void): () => void

  /* ----- 章末钩子挑选卡（v2.1） ----- */
  /** 采用指定钩子：替换正文末尾旧钩子段并写回章元数据，返回更新后的正文 */
  setChapterHook(bookId: string, chapterIdx: number, hook: string): Promise<string>

  /* ----- 章节历史版本（v2.2） ----- */
  listChapterBackups(bookId: string, chapterIdx: number): Promise<ChapterBackupInfo[]>
  readChapterBackup(bookId: string, chapterIdx: number, fileName: string): Promise<string>
  /** 恢复指定备份（恢复前自动备份当前正文），返回恢复后的正文 */
  restoreChapterBackup(bookId: string, chapterIdx: number, fileName: string): Promise<string>

  /* ----- 全书一致性审计（v2.2） ----- */
  runBookAudit(bookId: string, scope: 'whole' | 'volume', volumeIdx?: number): Promise<AuditReport>
  auditAbort(): void
  /** v4.2：更新单条审计问题状态（pending | ignored | resolved），返回同步后的整本书 */
  setAuditIssueStatus(bookId: string, issueId: string, status: 'pending' | 'ignored' | 'resolved'): Promise<Story>
  onAuditProgress(listener: (e: AuditProgressEvent) => void): () => void
  onAuditDone(listener: (e: AuditDoneEvent) => void): () => void

  /* ----- 写作成本看板（v2.2） ----- */
  getUsage(bookId: string): Promise<UsageSummary>
  /* ----- v2.10：预算 / 自动归档 / 同步盘提示 ----- */
  getBudgetOverview(): Promise<BudgetOverview>
  setBudget(budget: number, unit: 'cny' | 'token', block: boolean): Promise<void>
  autoArchiveNow(): Promise<string[]>
  setAutoArchive(days: number, keep: number): Promise<void>
  dismissSyncHint(): Promise<void>
  /** 通用事件监听（app://sync-hint / app://auto-archived） */
  onEvent<T>(event: string, handler: (payload: T) => void): () => void

  /* ----- 人物状态机（v2.1） ----- */
  listCharacterStates(bookId: string): Promise<CharacterState[]>
  updateCharacterState(bookId: string, character: CharacterState): Promise<CharacterState[]>
  deleteCharacterState(bookId: string, name: string): Promise<CharacterState[]>

  /* ----- v4.1：人物关系（故事地图） ----- */
  listCharacterRelations(bookId: string): Promise<CharacterRelation[]>
  saveCharacterRelation(bookId: string, relation: CharacterRelation): Promise<CharacterRelation[]>
  deleteCharacterRelation(bookId: string, id: string): Promise<CharacterRelation[]>

  /* ----- 流水线/伏笔事件订阅（v2） ----- */
  onPipelineStage(listener: (e: PipelineStageEvent) => void): () => void
  onForeshadowUpdated(listener: (e: ForeshadowUpdatedEvent) => void): () => void
  onCharactersUpdated(listener: (e: CharactersUpdatedEvent) => void): () => void

  /* ----- 数据目录（v2） ----- */
  getDataDir(): Promise<string>
  setDataDir(path: string): Promise<void>

  /* ----- v2.3：写作目标统计 / 书籍分析 ----- */
  /** 读取每日写作字数统计（writing.json） */
  getWritingStats(bookId: string): Promise<WritingFile>
  /** 逐块 LLM 分析书籍文本，返回结构化报告（进度走 onAnalysisProgress） */
  analyzeBook(bookId: string, title: string, text: string): Promise<BookAnalysis>
  /** 读取已落盘的分析报告（analysis.json；无则返回 null） */
  getAnalysis(bookId: string): Promise<BookAnalysis | null>
  /** 中止当前分析任务 */
  analysisAbort(): void
  /** analysis://progress 事件订阅 */
  onAnalysisProgress(listener: (e: AnalysisProgressEvent) => void): () => void
  /** 读取本地 TXT 文件（参考书拆解导入，上限 32MB；超过 maxChars 时均匀抽样） */
  readTextFile(path: string, maxChars?: number): Promise<string>

  /* ----- v2.4：拆书风格卡 / 每日写作目标 / 初稿对比 ----- */
  /** v4.5：列出全局文风库（data/style-library/，按创建时间倒序；无需打开书） */
  styleLibraryList(): Promise<StyleCard[]>
  /** v4.5：保存/更新全局文风库中的风格卡（id 为空则由后端生成 sc_ 前缀 id），返回带 id 的卡片 */
  styleLibrarySave(card: StyleCard): Promise<StyleCard>
  /** v4.5：从全局文风库删除风格卡（幂等） */
  styleLibraryDelete(cardId: string): Promise<void>
  /** 启动拆书分析（阻塞式；bookId 为空表示只入库不挂载；mode=reference 时额外提炼结构/剧情/人设/世界观；进度走 onStylecardProgress，结果走 onStylecardDone） */
  styleAnalyze(bookId: string, text: string, mode?: StyleAnalyzeMode): Promise<void>
  /** 中止当前拆书分析 */
  styleAnalyzeAbort(): void
  /** v4.7.4：为已有参考书补全人物档案（只补这一项，不重新拆全书） */
  stylecardFillCharacters(cardId: string): Promise<StyleCard>
  /** stylecard://progress 事件订阅 */
  onStylecardProgress(listener: (e: StylecardProgressEvent) => void): () => void
  /** stylecard://done 事件订阅 */
  onStylecardDone(listener: (e: StylecardDoneEvent) => void): () => void
  /** stylecard://error 事件订阅 */
  onStylecardError(listener: (e: StylecardErrorEvent) => void): () => void

  /* ----- v4.7：长书拆解 ----- */
  /** 预检导入文件：识别书名、章数与总字数 */
  refIndexPreview(path: string): Promise<RefIndexPreview>
  /** 开始建索引（同一来源文件未完成时自动续跑；进度走 onRefIndexProgress） */
  refIndexStart(path: string, title?: string | null): Promise<RefIndexMeta>
  /** 续跑指定索引 */
  refIndexResume(id: string): Promise<RefIndexMeta>
  /** 列出全部长书索引（按更新时间倒序） */
  refIndexList(): Promise<RefIndexMeta[]>
  /** 删除索引（含原文缓存） */
  refIndexDelete(id: string): Promise<void>
  /** 中止当前索引任务（已写入章节保留） */
  refIndexAbort(): void
  /** 检索问答：本地召回 Top 章 + 回读原文片段后由模型回答 */
  refIndexAsk(id: string, question: string): Promise<RefAskResult>
  /** 回读某章原文 */
  refIndexChapter(id: string, idx: number): Promise<string>
  /** refindex://progress 事件订阅 */
  onRefIndexProgress(listener: (e: RefIndexProgressEvent) => void): () => void
  /** refindex://done 事件订阅 */
  onRefIndexDone(listener: (e: RefIndexDoneEvent) => void): () => void
  /** refindex://error 事件订阅 */
  onRefIndexError(listener: (e: RefIndexErrorEvent) => void): () => void
  /** 读取全局每日写作目标字数（config.json dailyGoal，0 = 未设置） */
  getDailyGoal(): Promise<number>
  /** 写入全局每日写作目标字数 */
  setDailyGoal(goal: number): Promise<void>

  /** 关窗前保存握手（Tauri 版退化为自动保存，接口保留兼容） */
  onRequestSave(listener: () => void): () => void
  confirmClose(): void

  /* ----- v2.5：全书改稿指令 ----- */
  /** 列出书籍全部改稿计划（revisions/，按创建时间倒序） */
  listRevisions(bookId: string): Promise<RevisionPlan[]>
  /** 读取单份改稿计划（不存在返回 null） */
  loadRevision(bookId: string, planId: string): Promise<RevisionPlan | null>
  /** 保存改稿计划（id 为空则由后端生成 rev_ 前缀 id） */
  saveRevision(bookId: string, plan: RevisionPlan): Promise<RevisionPlan>
  /** 删除改稿计划（幂等） */
  deleteRevision(bookId: string, planId: string): Promise<void>
  /** 单次 LLM 分析全书改稿指令 → 生成受影响章节清单（阻塞式返回新计划） */
  analyzeRevision(bookId: string, instruction: string): Promise<RevisionPlan>
  /** 启动改稿执行（阻塞式；进度走 onRevisionProgress，批间落盘可续跑） */
  runRevision(bookId: string, planId: string): Promise<{ executed: number }>
  /** 中止当前改稿执行 */
  revisionAbort(): void
  /** revision://progress 事件订阅 */
  onRevisionProgress(listener: (e: RevisionProgressEvent) => void): () => void
  /** revision://done 事件订阅 */
  onRevisionDone(listener: (e: RevisionDoneEvent) => void): () => void
  /** revision://error 事件订阅 */
  onRevisionError(listener: (e: RevisionErrorEvent) => void): () => void

  /* ----- v2.5：一致性 lint 本地筛查 ----- */
  /** 零 LLM 本地扫描全书，返回可疑项清单 */
  lintBook(bookId: string): Promise<LintFinding[]>
  /** 按项 LLM 复核一条可疑项（用户显式触发；Rust 返回模型原文，前端解析为结构化结论） */
  lintAiReview(bookId: string, finding: LintFinding): Promise<string>

  /* ----- v2.7：备份管理 ----- */
  /** 读取备份设置（快照清理天数/最近备份时间/提醒开关与周期） */
  backupSettingsGet(): Promise<BackupSettings>
  /** 保存备份设置（snapshotCleanupDays 传 null 表示永不清理） */
  backupSettingsSave(s: {
    snapshotCleanupDays: number | null
    archiveReminderEnabled: boolean
    archiveReminderDays: number
    autoArchiveDays: number
    autoArchiveKeep: number
  }): Promise<void>
  /** 列出全部 pre-import 快照（新→旧） */
  backupSnapshotList(): Promise<SnapshotInfo[]>
  /** 删除指定快照（非法快照名报错） */
  backupSnapshotDelete(name: string): Promise<void>

  /* ----- v2.5：性能实测（仅 dev 构建注册） ----- */
  /** 程序化生成测试书（100 章 × 5000 字 + 全套数据，走真实存储路径） */
  generatePerfBook(): Promise<Story>
  /** 对测试书跑性能实测，返回三组指标 */
  measurePerfOps(bookId: string): Promise<PerfResult>

  /* ----- v2.8：灵感模式（与灵感碎片箱零交集） ----- */
  /** 读取灵感草稿（兼容期语义：返回最近一份；无/损坏返回 null） */
  blueprintDraftGet(): Promise<InspirationDraft | null>
  /** 保存灵感草稿（v2.9 按 id upsert 多草稿，800ms 防抖由调用方控制；达上限 10 返回错误）。
   * 返回补齐 id/时间戳后的草稿，调用方必须回写本地，否则 upsert 会重复建条 */
  blueprintDraftSave(draft: InspirationDraft): Promise<InspirationDraft>
  /** v2.9：草稿列表（按更新时间降序） */
  blueprintDraftList(): Promise<InspirationDraft[]>
  /** v2.9：删除指定草稿（成书/放弃只删对应项；幂等） */
  blueprintDraftDelete(draftId: string): Promise<void>
  /** 想法 → 澄清问题（LLM 两次失败自动降级保底六问，fallbackUsed=true） */
  interviewGenerate(idea: string): Promise<InterviewResult>
  /** v2.9：追问一轮（2~4 题；未配置/失败/解析失败降级返回 degraded=true，不中断流程） */
  interviewFollowup(draft: InspirationDraft): Promise<FollowupResult>
  /** 访谈档案 → 蓝图（分区分批生成；每区落盘 + inspiration://progress 事件；可取消保留已完成区） */
  blueprintGenerate(draft: InspirationDraft, planOnly?: boolean): Promise<InspirationDraft>
  /** v2.9：蓝图分区单独重新生成（region ∈ core|world|volume|chapters；其余区含手改逐字保留）
   * v3.0：多卷模式传 volumeIdx 只重生成该卷（core/world 为全书共享，忽略该参数） */
  blueprintRegenSection(draft: InspirationDraft, region: BlueprintRegion, volumeIdx?: number): Promise<InspirationDraft>
  /** 中止当前灵感任务（已完成分区保留） */
  inspirationAbort(): void
  /** 确认成书（后端暂存目录 + rename 原子落盘；失败不建书、草稿保留）。
   * v2.9 扩展可选资产参数：风格卡深拷贝进新书并设 styleCardId，共享世界观写入 sharedRefs；缺失资产静默跳过。
   * v3.0 扩展多卷与试写：volumes 非空 = 多卷成书；previewChapter 写入第 1 章正文 */
  blueprintCreateBook(
    blueprint: Blueprint,
    volumes?: BlueprintVolume[] | null,
    previewChapter?: string | null,
    styleCardRef?: StyleCardRef | null,
    sharedWorldIds?: string[]
  ): Promise<Story>
  /** v3.0：试写开篇（不建书，生成 600~1000 字第 1 章试写并存入草稿） */
  blueprintPreviewChapter(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.0：追加一卷（单卷书自动转为两卷） */
  blueprintAddVolume(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.0：删除末卷（删到只剩 1 卷时回到单卷模式） */
  blueprintRemoveLastVolume(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.1：旧草稿章号一键重排（按卷序改为全书连续编号；内容标题不动，幂等） */
  blueprintMigrateNumbering(draft: InspirationDraft): Promise<InspirationDraft>
  /** v3.1：多卷生产力——在指定卷之后插入空卷 / 卷排序 / 合并卷 / 跨卷移动一章 */
  blueprintInsertVolume(draft: InspirationDraft, afterIdx: number): Promise<InspirationDraft>
  blueprintMoveVolume(draft: InspirationDraft, from: number, to: number): Promise<InspirationDraft>
  blueprintMergeVolume(draft: InspirationDraft, idx: number): Promise<InspirationDraft>
  blueprintMoveChapter(draft: InspirationDraft, fromVol: number, chapterIdx: number, direction: number): Promise<InspirationDraft>
  /** v3.1：蓝图生成成本粗估（按卷/章数估算调用次数与 token） */
  blueprintCostEstimate(draft: InspirationDraft): Promise<CostEstimate>
  /** v2.9：跨书列举风格卡（含来源书名；书按最近更新降序、书内卡按创建时间降序） */
  styleListAll(): Promise<StyleCardListItem[]>
  /** 读取书内蓝图原文（novels/<书>/blueprint.json；无则 null） */
  blueprintRead(bookId: string): Promise<Blueprint | null>
  /** inspiration://progress 事件订阅 */
  onInspirationProgress(listener: (e: InspirationProgressEvent) => void): () => void
}

export type Theme = 'light' | 'dark' | 'sepia'

/* ----- v2.3：写作目标统计 / EPUB 导出 / 书籍分析 ----- */

/** 每日写作字数统计（novels/<书>/writing.json） */
export interface WritingFile {
  /** 日期（YYYY-MM-DD 本地时区）→ 当日新增字数（可为负） */
  days: Record<string, number>
  /** 累计净增字数 */
  total: number
}

/** 书籍分析报告（novels/<书>/analysis.json） */
export interface BookAnalysis {
  runAt: string
  /** 参与分析的文本块数 */
  chunkCount: number
  /** 文风分析 */
  style: string
  /** 结构分析 */
  structure: string
  /** 对话占比（如「约 35%」） */
  dialogueRatio: string
  pros: string[]
  cons: string[]
  techniques: string[]
}

/** analysis://progress 载荷 */
export interface AnalysisProgressEvent {
  bookId: string
  chunk: number
  totalChunks: number
}

/** 行级差异行（LCS，v2.3 对比初稿） */
export interface DiffRow {
  type: 'same' | 'add' | 'del'
  text: string
}

/* ----- v2.4：拆书风格卡 ----- */

/** 风格卡来源元数据 */
export interface StyleCardSource {
  /** 参与拆书的总字数（截断后实际送入模型的字数） */
  chars: number
  /** 参与拆书的批次数 */
  batches: number
}

/** 风格卡 / 参考书（全局 data/style-library/<id>.json） */
export interface StyleCard {
  /** 后端生成，sc_ 前缀 */
  id: string
  name: string
  createdAt: string
  /** v4.5：最后修改时间（WebDAV 同步变更判定） */
  updatedAt: string
  /** v4.6：`style` 仅文风 / `reference` 完整参考书；旧卡空串按 style 处理 */
  kind: string
  source: StyleCardSource
  /** 情节结构规律 */
  structure: string
  /** 钩子写法规律 */
  hooks: string
  /** 人物塑造手法 */
  characters: string
  /** 文笔风格特征 */
  prose: string
  /** 范文片段（1-3 段） */
  samples: string[]
  /** v4.6：剧情主线与关键事件（参考书） */
  plot: string
  /** v4.6：主要人物档案（参考书） */
  characterSheet: string
  /** v4.6：世界观与关键设定（参考书） */
  worldSetting: string
  /** v4.6：全书结构拆解（参考书） */
  outline: string
}

/** v4.6：拆书模式——仅文风 / 完整参考书 */
export type StyleAnalyzeMode = 'style' | 'reference'

/** stylecard://progress 载荷 */
export interface StylecardProgressEvent {
  taskId: string
  current: number
  total: number
  phase: 'map' | 'reduce'
}

/** stylecard://done 载荷 */
export interface StylecardDoneEvent {
  taskId: string
  cardId: string
}

/** stylecard://error 载荷 */
export interface StylecardErrorEvent {
  taskId: string
  error: string
}

/* ----- v4.7：长书拆解（章节索引 + 按需检索问答） ----- */

/** 单章索引（data/reference-index/<id>/chapters.jsonl） */
export interface RefChapterIndex {
  idx: number
  volume: string
  title: string
  words: number
  summary: string
  characters: string[]
  places: string[]
  events: string[]
  tags: string[]
}

/** 长书索引元信息 */
export interface RefIndexMeta {
  /** rx_ 前缀 */
  id: string
  title: string
  sourcePath: string
  sourceChars: number
  totalChapters: number
  indexedChapters: number
  /** indexing / ready / stopped */
  status: string
  createdAt: string
  updatedAt: string
}

/** 建索引前的预检结果 */
export interface RefIndexPreview {
  title: string
  totalChapters: number
  totalWords: number
}

/** 检索命中的章节 + 回读的原文片段 */
export interface RefSearchHit {
  idx: number
  volume: string
  title: string
  score: number
  snippet: string
}

/** 检索问答结果 */
export interface RefAskResult {
  answer: string
  hits: RefSearchHit[]
}

/** refindex://progress 载荷 */
export interface RefIndexProgressEvent {
  taskId: string
  current: number
  total: number
}

/** refindex://done 载荷 */
export interface RefIndexDoneEvent {
  taskId: string
  meta: RefIndexMeta
}

/** refindex://error 载荷 */
export interface RefIndexErrorEvent {
  taskId: string
  error: string
}

/* ----- v2.5：全书改稿指令 / 一致性 lint / 性能实测 ----- */

/** 改稿计划条目状态：planned → approved（用户显式批准闸门）→ executed */
export type RevisionItemState = 'planned' | 'approved' | 'executed'

/** 改稿计划整体状态：planned（待批准）/ paused（可续跑）/ completed */
export type RevisionPlanStatus = 'planned' | 'paused' | 'completed'

/** 改稿计划受影响章节条目 */
export interface RevisionItem {
  chapterId: string
  /** 全书序号（从 1 起，Rust 校验存在性后写入） */
  chapterIdx: number
  title: string
  /** high | medium | low */
  impact: 'high' | 'medium' | 'low' | string
  /** 该章修改要点 */
  notes: string
  state: RevisionItemState
}

/** 改稿计划（revisions/<planId>.json 独立存储） */
export interface RevisionPlan {
  /** 后端生成，rev_ 前缀 */
  id: string
  createdAt: string
  /** 用户输入的全书改稿指令 */
  instruction: string
  status: RevisionPlanStatus
  /** 执行前已做全书快照 */
  snapshotTaken: boolean
  items: RevisionItem[]
}

/** lint 规则 id */
export type LintRuleId =
  | 'body_state'
  | 'location_jump'
  | 'dead_reappear'
  | 'possession_shift'
  | 'identity_drift'
  | 'foreshadow_timeline'

/** lint 可疑项（零 LLM 本地扫描产出；AI 复核为用户按项显式触发） */
export interface LintFinding {
  rule: LintRuleId | string
  /** 关键人物名（有则填） */
  character?: string | null
  /** 可疑章节（全书序号，从 1 起） */
  chapterIdx: number
  /** 证据片段（原文摘录） */
  evidence: string[]
  /** 置信度 0-100 */
  confidence: number
}

/** lint 规则开关与关键词表（lint_rules.json 配置文件级，无 UI 编辑） */
export interface LintRules {
  enabled: Record<string, boolean>
  keywords: Record<string, string[]>
}

/** 性能实测结果 */
export interface PerfResult {
  /** 打开书籍耗时 ms */
  openMs: number
  /** 搜索（进程内缓存）耗时 ms */
  searchMs: number
  /** 搜索冷读（无缓存直读磁盘）耗时 ms */
  searchColdMs: number
  /** 章节切换耗时 ms */
  switchMs: number
  chapterCount: number
  ranAt: string
}

/** revision://progress 载荷 */
export interface RevisionProgressEvent {
  taskId: string
  planId: string
  /** 当前批内第几章（1 起） */
  current: number
  /** 计划总章数 */
  total: number
  /** 当前章全书序号 */
  chapterIdx: number
  phase: 'rewrite' | 'saving'
}

/** revision://done 载荷 */
export interface RevisionDoneEvent {
  taskId: string
  planId: string
  executed: number
  /** v2.9.8：因输出被截断而跳过（保留原稿）的章数，保持 approved 可重试 */
  skippedTruncated?: number
}

/** revision://error 载荷 */
export interface RevisionErrorEvent {
  taskId: string
  planId: string
  error: string
}

/* ----- v2.8：灵感模式（访谈 + 蓝图；与灵感碎片箱 InspirationFragment 命名隔离） ----- */

/** 访谈问题（kind：single 单选 / multi 多选 / text 自由文本） */
export interface InterviewQuestion {
  id: string
  text: string
  kind: 'single' | 'multi' | 'text'
  options: string[]
  required: boolean
  /** genre | protagonist | goal | hook | world | length */
  dimension: 'genre' | 'protagonist' | 'goal' | 'hook' | 'world' | 'length' | string
}

/** interview_generate 返回（fallbackUsed=true 表示已切换为通用问题） */
export interface InterviewResult {
  questions: InterviewQuestion[]
  fallbackUsed: boolean
  /** v4.7.11：降级原因（未配置 / 接口报错 / 解析失败），仅提示用 */
  fallbackReason?: string
}

/** 蓝图设定卡草案（成书映射为 SettingCard） */
export interface BlueprintCard {
  kind: 'character' | 'world' | 'plot'
  title: string
  aliases: string[]
  fields: { label: string; value: string }[]
  notes: string | null
}

/** 蓝图世界观条目草案（成书映射为书内世界观库） */
export interface BlueprintWorldEntry {
  kind: 'character' | 'faction' | 'location' | 'rule' | 'misc'
  title: string
  aliases: string[]
  content: string
}

/** 蓝图章节细纲条目（一条 = 一个大纲条目 = 一章） */
export interface BlueprintChapter {
  title: string
  summary: string
  /** 悬念反转 / 危机 / 谜团 / 情绪爆点，null = 未指定 */
  hookType: string | null
  /** v4.0.1：true = 占位章纲（卷规划模式或生成失败），禁止直接成书 */
  placeholder: boolean
}

/** 蓝图（访谈档案 → 四区草案，全部可编辑后确认成书） */
export interface Blueprint {
  title: string
  genre: string
  premise: string
  protagonist: string
  conflict: string
  tone: string
  /** 世界观摘要 */
  worldBrief: string
  /** 字数预期（如 200000 = 20 万字） */
  wordTarget: number
  /** 章节数（后端按 ceil(words/2500) clamp 20..300 换算） */
  chapterCount: number
  constitution: string
  cards: BlueprintCard[]
  /** 世界观条目（留空 = 成书不建条目） */
  worldEntries: BlueprintWorldEntry[]
  volumeTitle: string
  volumeSummary: string
  chapters: BlueprintChapter[]
}

/** v3.0：一卷蓝图（每卷一份完整 Blueprint，核心设定/世界观为全书共享副本） */
export interface BlueprintVolume {
  /** 卷名（与 blueprint.volumeTitle 同步） */
  title: string
  /** 卷梗概（与 blueprint.volumeSummary 同步） */
  summary: string
  /** 本卷目标字数 */
  wordTarget: number
  /** 本卷完整蓝图：core 字段为共享副本，chapters 为本卷细纲 */
  blueprint: Blueprint
}

/** v3.1：蓝图生成成本粗估（token 数；不做价格换算） */
export interface CostEstimate {
  calls: number
  promptTokens: number
  completionTokens: number
}

/** 灵感草稿状态机：thinking（想法/访谈中）→ answered（待生成蓝图）→ blueprinted（蓝图已生成） */
export type InspireStage = 'thinking' | 'answered' | 'blueprinted'

/** 灵感草稿（blueprints.json 多草稿存储，上限 10） */
export interface InspirationDraft {
  id: string
  stage: InspireStage
  idea: string
  questions: InterviewQuestion[]
  /** 与 questions 一一对应的答案（空串 = 跳过） */
  answers: string[]
  fallbackUsed: boolean
  blueprint: Blueprint | null
  /** v3.0：多卷规划（非空 = 多卷模式；空 = 旧单卷模式，读 blueprint） */
  volumes: BlueprintVolume[]
  /** v3.0：试写开篇正文（null = 未试写；成书时写入第 1 章） */
  previewChapter: string | null
  /** v3.0：蓝图页当前卷（前端状态；缺省 0） */
  activeVolume: number
  /** v2.9：已追问轮次（0~2，后端强制拒绝第 3 轮） */
  followupRounds: number
  /** v2.9：选用的风格卡来源（null = 不使用；成书时深拷贝进新书） */
  styleCardRef: StyleCardRef | null
  /** v2.9：选用的共享世界观库 id 列表（成书时写入 sharedRefs） */
  sharedWorldIds: string[]
  /** v4.7.7：选用的独立人设卡 id 列表（仅用于人物生成时参考；旧草稿缺省空） */
  referencePersonaIds: string[]
  createdAt: string
  updatedAt: string
}

/** v2.9：风格卡引用（灵感阶段跨书选用） */
export interface StyleCardRef {
  bookId: string
  cardId: string
}

/** v2.9：追问分区枚举 */
export type BlueprintRegion = 'core' | 'world' | 'volume' | 'chapters'

/** v2.9：interview_followup 返回（degraded=true 表示已切换为通用问题，questions 为空） */
export interface FollowupResult {
  questions: InterviewQuestion[]
  degraded: boolean
}

/** v2.9：跨书风格卡列表条目（style_list_all 返回，标注来源书名；v4.5 全局库条目 bookId 为空、书名为「参考书库」） */
export interface StyleCardListItem {
  bookId: string
  bookTitle: string
  card: StyleCard
}

/** v2.9：blueprints.json 多草稿存储（旧单对象由后端 load 层自动包装，零迁移） */
export interface DraftStore {
  drafts: InspirationDraft[]
}

/** inspiration://progress 载荷 */
export interface InspirationProgressEvent {
  stage: string
  message: string
  /** 当前第几步（1 起） */
  region: number
  /** 总步数（核心设定/世界观/卷概要 + 章细纲批数） */
  total: number
}
