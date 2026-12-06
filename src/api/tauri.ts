/**
 * window.api 适配层：Tauri 2.x invoke + listen 实现与 Electron preload 同名同签名接口
 * 命令参数 camelCase（Tauri 自动映射 Rust snake_case）；事件名统一「域://事件」
 */
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { save, open } from '@tauri-apps/plugin-dialog'
import type {
  AiChunkListener,
  AiDoneListener,
  AiRequest,
  AnalysisProgressEvent,
  Api,
  ArchiveCheckResult,
  ArchiveImportResult,
  ArchiveProgressEvent,
  AuditDoneEvent,
  AuditProgressEvent,
  AuditReport,
  BackupSettings,
  Blueprint,
  BookAnalysis,
  BookMeta,
  ChapterBackupInfo,
  CharacterState,
  CharacterRelation,
  CharactersUpdatedEvent,
  CostEstimate,
  CoverResult,
  ForeshadowCrudArgs,
  ForeshadowUpdatedEvent,
  GenRequest,
  FollowupResult,
  InspirationDraft,
  InspirationProgressEvent,
  LintFinding,
  LlmConfig,
  PerfResult,
  PipelineStageEvent,
  RevisionDoneEvent,
  RevisionErrorEvent,
  RevisionPlan,
  RevisionProgressEvent,
  SettingCard,
  SnapshotInfo,
  Story,
  StoryMemory,
  StyleCard,
  StyleCardListItem,
  StylecardDoneEvent,
  StylecardErrorEvent,
  StylecardProgressEvent,
  TrashChapter,
  UsageSummary,
  BudgetOverview,
  WorldEntry,
  WorldEntryConflict,
  WorldMeta,
  WorldSummary,
  WorldSyncReport,
  ImageApiConfig,
  InterviewResult,
  WritingFile
} from '../shared/types'

function on<T>(event: string, handler: (payload: T) => void): () => void {
  const p = listen<T>(event, (e) => handler(e.payload))
  return () => {
    void p.then((un) => un())
  }
}

const api: Api = {
  /** v2.10：通用事件监听（app://sync-hint / app://auto-archived 等） */
  onEvent: <T>(event: string, handler: (payload: T) => void) => on<T>(event, handler),
  /* ----- v2.6：整书备份/导出归档 ----- */
  exportArchive: async (bookId, includeVersions) => {
    const path = await save({
      title: '导出整书备份',
      defaultPath: '整书备份.nwarc',
      filters: [{ name: '小说工坊归档', extensions: ['nwarc'] }]
    })
    if (!path) return { ok: false, error: '已取消' }
    try {
      return await invoke<{ ok: boolean; path?: string; error?: string }>('export_archive', {
        bookId,
        includeVersions,
        path
      })
    } catch (e) {
      return { ok: false, error: String(e) }
    }
  },
  archiveCheck: (path) => invoke<ArchiveCheckResult>('archive_check', { path }),
  importArchive: (path, mode, newTitle) =>
    invoke<ArchiveImportResult>('import_archive', { path, mode, newTitle: newTitle ?? null }),
  pickArchiveFile: async () => {
    const r = await open({
      title: '选择整书备份',
      multiple: false,
      filters: [{ name: '小说工坊归档', extensions: ['nwarc'] }]
    })
    return typeof r === 'string' ? r : null
  },
  onArchiveProgress: (listener) => on<ArchiveProgressEvent>('archive://progress', listener),
  onArchiveDone: (listener) => on<string>('archive://done', listener),
  onArchiveError: (listener) => on<string>('archive://error', listener),

  /* ----- v2.6：多书世界观共享 ----- */
  worldList: () => invoke<WorldSummary[]>('world_list'),
  worldCreate: (name) => invoke<WorldMeta>('world_create', { name }),
  worldGet: (worldId) => invoke<WorldSummary>('world_get', { worldId }),
  worldSaveEntry: (worldId, entry, overwrite) =>
    invoke<WorldEntry>('world_save_entry', { worldId, entry, overwrite: overwrite ?? null }),
  worldEntryConflict: (worldId, entryId, title) =>
    invoke<WorldEntryConflict>('world_entry_conflict', { worldId, entryId, title }),
  worldDeleteEntry: (worldId, entryId) =>
    invoke<void>('world_delete_entry', { worldId, entryId }),
  worldDelete: (worldId) => invoke<void>('world_delete', { worldId }),
  worldMount: (bookId, worldId) => invoke<Story>('world_mount', { bookId, worldId }),
  worldUnmount: (bookId, worldId) => invoke<Story>('world_unmount', { bookId, worldId }),
  worldExclude: (bookId, worldId, entryId, excluded) =>
    invoke<Story>('world_exclude', { bookId, worldId, entryId, excluded }),
  worldDerive: (bookId, worldId, entryId) =>
    invoke<SettingCard>('world_derive', { bookId, worldId, entryId }),
  worldSync: (bookId, worldId) => invoke<WorldSyncReport>('world_sync', { bookId, worldId }),
  // v4.0.1（R-09）：世界观独立导入/导出（JSON 包）
  worldExport: async (worldId, worldName) => {
    const path = await save({
      title: '导出世界观',
      defaultPath: `${worldName || '世界观'}.nwworld.json`,
      filters: [{ name: '世界观 JSON', extensions: ['json'] }]
    })
    if (!path) return { ok: false, error: '已取消' }
    try {
      await invoke('world_export', { worldId, path })
      return { ok: true, path }
    } catch (e) {
      return { ok: false, error: String(e) }
    }
  },
  worldImport: async () => {
    const r = await open({
      title: '导入世界观',
      multiple: false,
      filters: [{ name: '世界观 JSON', extensions: ['json'] }]
    })
    if (typeof r !== 'string') return { ok: false, error: '已取消' }
    try {
      const meta = await invoke<WorldMeta>('world_import', { path: r })
      return { ok: true, meta }
    } catch (e) {
      return { ok: false, error: String(e) }
    }
  },
  onWorldUpdated: (listener) => on<string>('world://updated', listener),

  /* ----- v2.6：封面 ----- */
  imageApiGet: () => invoke<ImageApiConfig | null>('image_api_get'),
  imageApiSave: (config) => invoke<void>('image_api_save', { config: config ?? null }),
  coverGenerate: (bookId, prompt) =>
    invoke<CoverResult>('cover_generate', { bookId, prompt }).catch((e) => ({
      ok: false,
      error: String(e)
    })),
  coverImport: (bookId, sourcePath) =>
    invoke<CoverResult>('cover_import', { bookId, sourcePath }).catch((e) => ({
      ok: false,
      error: String(e)
    })),
  coverRemove: (bookId) => invoke<void>('cover_remove', { bookId }),
  coverGet: (bookId) => invoke<string | null>('cover_get', { bookId }),
  coverCancel: () => {
    void invoke('cover_cancel')
  },
  pickImageFile: async () => {
    const r = await open({
      title: '选择封面图片',
      multiple: false,
      filters: [{ name: '图片', extensions: ['png', 'jpg', 'jpeg', 'webp'] }]
    })
    return typeof r === 'string' ? r : null
  },

  /* ----- 书籍与章节 ----- */
  listBooks: () => invoke<BookMeta[]>('list_books'),
  createBook: (title) => invoke<Story>('create_book', { title }),
  loadBook: (bookId) => invoke<Story>('load_story', { bookId }),
  loadChapter: (bookId, chapterId) => invoke<string>('read_chapter', { bookId, chapterId }),
  saveChapter: (bookId, chapterId, content) =>
    invoke<{ wordCount: number; savedAt: string }>('save_chapter', { bookId, chapterId, content }),
  createChapter: (bookId, volumeId, title) => invoke<Story>('create_chapter', { bookId, volumeId, title }),
  createVolume: (bookId, title) => invoke<Story>('create_volume', { bookId, title }),
  deleteChapter: (bookId, chapterId) => invoke<Story>('delete_chapter', { bookId, chapterId }),
  listTrashChapters: (bookId) => invoke<TrashChapter[]>('list_trash_chapters', { bookId }),
  restoreTrashChapter: (bookId, trashId) => invoke<Story>('restore_trash_chapter', { bookId, trashId }),
  emptyTrash: (bookId) => invoke<void>('empty_trash', { bookId }),
  saveStory: (bookId, story) => invoke<void>('save_story', { bookId, story }),

  /* ----- LLM 配置与流式 AI ----- */
  loadConfig: () => invoke<LlmConfig | null>('load_config'),
  saveConfig: (config) => invoke<void>('save_config', { config }),
  aiStart: (req: AiRequest) => invoke<{ ok: boolean; error?: string }>('llm_run', { req }),
  aiAbort: (requestId) => {
    void invoke('llm_abort', { requestId })
  },
  onAiChunk: (listener: AiChunkListener) =>
    on<{ requestId: string; delta: string }>('llm://delta', (p) => listener(p.requestId, p.delta)),
  onAiDone: (listener: AiDoneListener) =>
    on<{ requestId: string; error: string | null; finishReason?: string | null }>('llm://done', (p) =>
      listener(p.requestId, p.error, p.finishReason ?? null)
    ),

  /* ----- 一次性结构化生成 ----- */
  aiGenerate: (req: GenRequest) =>
    invoke<{ ok: boolean; text?: string; error?: string }>('llm_generate', { req }),

  /* ----- 章级流水线与导出 ----- */
  genChapter: (bookId, itemId) =>
    invoke<{ ok: boolean; error?: string; story?: Story }>('run_pipeline', { bookId, itemId }),
  genStop: () => {
    void invoke('pipeline_abort')
  },
  exportBook: async (bookId, format) => {
    // 先弹保存对话框拿路径（Tauri dialog 插件），再由 Rust 写文件
    const filters =
      format === 'epub'
        ? [{ name: 'EPUB 电子书', extensions: ['epub'] }]
        : [{ name: format === 'md' ? 'Markdown' : '文本', extensions: [format] }]
    const path = await save({
      title: '导出作品',
      defaultPath: `作品.${format}`,
      filters
    })
    if (!path) return { ok: false, error: '已取消' }
    try {
      if (format === 'epub') {
        return await invoke<{ ok: boolean; path?: string; error?: string }>('export_epub', { bookId, path })
      }
      return await invoke<{ ok: boolean; path?: string; error?: string }>('export_book', {
        bookId,
        path,
        format
      })
    } catch (e) {
      return { ok: false, error: String(e) }
    }
  },

  exportOutline: async (bookId, bookTitle) => {
    const path = await save({
      title: '导出创作地图',
      defaultPath: `${bookTitle || '作品'}-创作地图.md`,
      filters: [{ name: 'Markdown', extensions: ['md'] }]
    })
    if (!path) return { ok: false, error: '已取消' }
    try {
      return await invoke<{ ok: boolean; path?: string; error?: string }>('export_outline', { bookId, path })
    } catch (e) {
      return { ok: false, error: String(e) }
    }
  },

  /* ----- 伏笔登记表 ----- */  // v2.3（R1）：Rust 命令参数为 order_no → Tauri 自动映射 camelCase 键是 orderNo；
  // 之前误传 chapterOrder 导致 invoke 必报 missing key orderNo
  aiRecognizeForeshadows: (bookId, chapterOrder, text) =>
    invoke<Story>('ai_recognize_foreshadows', { bookId, orderNo: chapterOrder, text }),
  foreshadowCrud: (bookId, args: ForeshadowCrudArgs) =>
    invoke<Story>('foreshadow_crud', {
      bookId,
      op: args.op,
      item: args.item ?? null,
      id: args.id ?? null,
      currentOrder: args.currentOrder ?? null
    }),

  /* ----- 分层记忆 ----- */
  memoryGet: (bookId, chapterId) => invoke<StoryMemory>('memory_get', { bookId, chapterId }),
  memoryUpdate: (bookId, chapterId, layer, text) =>
    invoke<Story>('memory_update', { bookId, chapterId, layer, text }),

  /* ----- 章末钩子挑选卡（v2.1） ----- */
  setChapterHook: (bookId, chapterIdx, hook) =>
    invoke<string>('set_chapter_hook', { bookId, chapterIdx, hook }),

  /* ----- 章节历史版本（v2.2） ----- */
  listChapterBackups: (bookId, chapterIdx) =>
    invoke<ChapterBackupInfo[]>('list_chapter_backups', { bookId, chapterIdx }),
  readChapterBackup: (bookId, chapterIdx, fileName) =>
    invoke<string>('read_chapter_backup', { bookId, chapterIdx, fileName }),
  restoreChapterBackup: (bookId, chapterIdx, fileName) =>
    invoke<string>('restore_chapter_backup', { bookId, chapterIdx, fileName }),

  /* ----- 全书一致性审计（v2.2） ----- */
  runBookAudit: (bookId, scope, volumeIdx) =>
    invoke<AuditReport>('run_book_audit', { bookId, scope, volumeIdx: volumeIdx ?? null }),
  auditAbort: () => {
    void invoke('audit_abort')
  },
  setAuditIssueStatus: (bookId, issueId, status) =>
    invoke<Story>('set_audit_issue_status', { bookId, issueId, status }),
  onAuditProgress: (listener) => on<AuditProgressEvent>('audit://progress', listener),
  onAuditDone: (listener) => on<AuditDoneEvent>('audit://done', listener),

  /* ----- 写作成本看板（v2.2） ----- */
  getUsage: (bookId) => invoke<UsageSummary>('get_usage', { bookId }),
  // v2.10：预算 / 自动归档 / 同步盘提示
  getBudgetOverview: () => invoke<BudgetOverview>('get_budget_overview'),
  setBudget: (budget, unit, block) => invoke<void>('set_budget', { budget, unit, block }),
  autoArchiveNow: () => invoke<string[]>('auto_archive_now'),
  setAutoArchive: (days, keep) => invoke<void>('set_auto_archive', { days, keep }),
  dismissSyncHint: () => invoke<void>('dismiss_sync_hint'),

  /* ----- 人物状态机（v2.1） ----- */
  listCharacterStates: (bookId) => invoke<CharacterState[]>('list_character_states', { bookId }),
  updateCharacterState: (bookId, character) =>
    invoke<CharacterState[]>('update_character_state', { bookId, character }),
  deleteCharacterState: (bookId, name) =>
    invoke<CharacterState[]>('delete_character_state', { bookId, name }),

  /* ----- v4.1：人物关系（故事地图） ----- */
  listCharacterRelations: (bookId) =>
    invoke<CharacterRelation[]>('list_character_relations', { bookId }),
  saveCharacterRelation: (bookId, relation) =>
    invoke<CharacterRelation[]>('save_character_relation', { bookId, relation }),
  deleteCharacterRelation: (bookId, id) =>
    invoke<CharacterRelation[]>('delete_character_relation', { bookId, id }),

  /* ----- 事件订阅 ----- */
  onPipelineStage: (listener) => on<PipelineStageEvent>('pipeline://stage', listener),
  onForeshadowUpdated: (listener) => on<ForeshadowUpdatedEvent>('foreshadow://updated', listener),
  onCharactersUpdated: (listener) => on<CharactersUpdatedEvent>('characters://updated', listener),

  /* ----- 数据目录 ----- */
  getDataDir: () => invoke<string>('get_data_dir'),
  setDataDir: (path) => invoke<void>('set_data_dir', { path }),

  /* ----- v2.3：写作目标统计 / 书籍分析 ----- */
  getWritingStats: (bookId) => invoke<WritingFile>('get_writing_stats', { bookId }),
  analyzeBook: (bookId, title, text) =>
    invoke<BookAnalysis>('analyze_book', { bookId, title, text }),
  getAnalysis: (bookId) => invoke<BookAnalysis | null>('get_analysis', { bookId }),
  analysisAbort: () => {
    void invoke('analysis_abort')
  },
  onAnalysisProgress: (listener) => on<AnalysisProgressEvent>('analysis://progress', listener),
  readTextFile: (path) => invoke<string>('analysis_read_txt', { path }),

  /* ----- v2.4：拆书风格卡 / 每日写作目标 ----- */
  listStylecards: (bookId) => invoke<StyleCard[]>('list_stylecards', { bookId }),
  saveStylecard: (bookId, card) => invoke<StyleCard>('save_stylecard', { bookId, card }),
  deleteStylecard: (bookId, cardId) => invoke<void>('delete_stylecard', { bookId, cardId }),
  styleAnalyze: (bookId, text) => invoke<void>('style_analyze', { bookId, text }),
  styleAnalyzeAbort: () => {
    void invoke('style_analyze_abort')
  },
  onStylecardProgress: (listener) => on<StylecardProgressEvent>('stylecard://progress', listener),
  onStylecardDone: (listener) => on<StylecardDoneEvent>('stylecard://done', listener),
  onStylecardError: (listener) => on<StylecardErrorEvent>('stylecard://error', listener),
  getDailyGoal: () => invoke<number>('get_daily_goal'),
  setDailyGoal: (goal) => invoke<void>('set_daily_goal', { goal: Math.max(0, Math.round(goal)) }),

  /* ----- v2.5：全书改稿指令 ----- */
  listRevisions: (bookId) => invoke<RevisionPlan[]>('list_revisions', { bookId }),
  loadRevision: (bookId, planId) => invoke<RevisionPlan | null>('load_revision', { bookId, planId }),
  saveRevision: (bookId, plan) => invoke<RevisionPlan>('save_revision', { bookId, plan }),
  deleteRevision: (bookId, planId) => invoke<void>('delete_revision', { bookId, planId }),
  analyzeRevision: (bookId, instruction) =>
    invoke<RevisionPlan>('analyze_revision', { bookId, instruction }),
  runRevision: (bookId, planId) => invoke<{ executed: number }>('run_revision', { bookId, planId }),
  revisionAbort: () => {
    void invoke('revision_abort')
  },
  onRevisionProgress: (listener) => on<RevisionProgressEvent>('revision://progress', listener),
  onRevisionDone: (listener) => on<RevisionDoneEvent>('revision://done', listener),
  onRevisionError: (listener) => on<RevisionErrorEvent>('revision://error', listener),

  /* ----- v2.5：一致性 lint 本地筛查 ----- */
  lintBook: (bookId) => invoke<LintFinding[]>('lint_book', { bookId }),
  lintAiReview: (bookId, finding) => invoke<string>('lint_ai_review', { bookId, finding }),

  /* ----- v2.7：备份管理 ----- */
  backupSettingsGet: () => invoke<BackupSettings>('backup_settings_get'),
  backupSettingsSave: (s) =>
    invoke<void>('backup_settings_save', {
      snapshotCleanupDays: s.snapshotCleanupDays ?? null,
      archiveReminderEnabled: s.archiveReminderEnabled,
      archiveReminderDays: s.archiveReminderDays,
      autoArchiveDays: s.autoArchiveDays,
      autoArchiveKeep: s.autoArchiveKeep
    }),
  backupSnapshotList: () => invoke<SnapshotInfo[]>('backup_snapshot_list'),
  backupSnapshotDelete: (name) => invoke<void>('backup_snapshot_delete', { name }),

  /* ----- v2.5：性能实测（仅 dev） ----- */
  generatePerfBook: () => invoke<Story>('generate_perf_book'),
  measurePerfOps: (bookId) => invoke<PerfResult>('measure_perf_ops', { bookId }),

  /* ----- v2.8：灵感模式（访谈/蓝图/成书） ----- */
  blueprintDraftGet: () => invoke<InspirationDraft | null>('blueprint_draft_get'),
  blueprintDraftSave: (draft) => invoke<InspirationDraft>('blueprint_draft_save', { draft }),
  // v2.9：多草稿 / 追问 / 分区重生成 / 跨书风格卡 / 资产挂接成书
  blueprintDraftList: () => invoke<InspirationDraft[]>('blueprint_draft_list'),
  blueprintDraftDelete: (draftId) => invoke<void>('blueprint_draft_delete', { draftId }),
  interviewGenerate: (idea) => invoke<InterviewResult>('interview_generate', { idea }),
  interviewFollowup: (draft) => invoke<FollowupResult>('interview_followup', { draft }),
  blueprintGenerate: (draft, planOnly = false) =>
    invoke<InspirationDraft>('blueprint_generate', { draft, planOnly }),
  blueprintRegenSection: (draft, region, volumeIdx) =>
    invoke<InspirationDraft>('blueprint_regen_section', { draft, region, volumeIdx: volumeIdx ?? null }),
  inspirationAbort: () => {
    void invoke('inspiration_abort')
  },
  blueprintCreateBook: (blueprint, volumes, previewChapter, styleCardRef, sharedWorldIds) =>
    invoke<Story>('blueprint_create_book', {
      blueprint,
      volumes: volumes ?? null,
      previewChapter: previewChapter ?? null,
      styleCardRef: styleCardRef ?? null,
      sharedWorldIds: sharedWorldIds ?? null
    }),
  blueprintPreviewChapter: (draft) => invoke<InspirationDraft>('blueprint_preview_chapter', { draft }),
  blueprintAddVolume: (draft) => invoke<InspirationDraft>('blueprint_add_volume', { draft }),
  blueprintRemoveLastVolume: (draft) => invoke<InspirationDraft>('blueprint_remove_last_volume', { draft }),
  blueprintMigrateNumbering: (draft) => invoke<InspirationDraft>('blueprint_migrate_numbering', { draft }),
  blueprintInsertVolume: (draft, afterIdx) => invoke<InspirationDraft>('blueprint_insert_volume', { draft, afterIdx }),
  blueprintMoveVolume: (draft, from, to) => invoke<InspirationDraft>('blueprint_move_volume', { draft, from, to }),
  blueprintMergeVolume: (draft, idx) => invoke<InspirationDraft>('blueprint_merge_volume', { draft, idx }),
  blueprintMoveChapter: (draft, fromVol, chapterIdx, direction) =>
    invoke<InspirationDraft>('blueprint_move_chapter', { draft, fromVol, chapterIdx, direction }),
  blueprintCostEstimate: (draft) => invoke<CostEstimate>('blueprint_cost_estimate', { draft }),
  styleListAll: () => invoke<StyleCardListItem[]>('style_list_all'),
  blueprintRead: (bookId) => invoke<Blueprint | null>('blueprint_read', { bookId }),
  onInspirationProgress: (listener) => on<InspirationProgressEvent>('inspiration://progress', listener),

  /* ----- 关窗前保存握手：Tauri 版由自动保存兜底，接口保留 ----- */
  onRequestSave: (listener: () => void) => {
    // v1 关闭握手在 Tauri 下不需要；保留签名，立即返回注销函数
    void listener
    return () => {}
  },
  confirmClose: () => {}
}

export default api
