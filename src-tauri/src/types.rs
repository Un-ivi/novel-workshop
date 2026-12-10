//! serde 数据模型（全部 camelCase 输出，与前端 shared/types.ts 一一对应）
//! 旧版 story.json 缺失字段由 #[serde(default)] 自动补默认 → v1→v2 向前兼容

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/* ---------- 书籍结构 ---------- */

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChapterMeta {
    pub id: String,
    pub title: String,
    pub word_count: u64,
    pub updated_at: String,
    /// 前情摘要（剧情档案）
    pub summary: Option<String>,
    /// 已采用的章末钩子
    pub hook: Option<String>,
    /// 章末钩子 3 版候选
    pub hooks: Vec<String>,
    /// 张力曲线期望强度（0-10）
    pub tension_target: Option<f64>,
    /// 流水线修订前的 AI 初稿（v2.3，用于「对比初稿」差异视图；旧 story.json 缺省 None）
    pub draft: Option<String>,
}

/// v4.2：章节回收站记录（正文单独存 trash/<id>.md，元数据存 trash/<id>.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrashChapter {
    pub trash_id: String,
    pub chapter: ChapterMeta,
    pub volume_id: String,
    pub volume_title: String,
    /// 删除时的全书序号（展示用）
    pub order: u32,
    /// 原卷内下标（恢复时尽量放回原位）
    pub index: usize,
    pub deleted_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Volume {
    pub id: String,
    pub title: String,
    pub chapters: Vec<ChapterMeta>,
    /// v3.2：本卷大纲（三级大纲的第二级；旧 story.json 缺省为空）
    pub outline: String,
}

/// v3.2：故事圣经——一本书的定海神针，写作时常驻参照（旧 story.json 缺省为空）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryBible {
    /// 一句话卖点 / 核心钩子
    pub logline: String,
    /// 主题内核
    pub theme: String,
    /// 基调与文风
    pub tone: String,
    /// 主角弧线（从哪来 → 到哪去）
    pub protagonist_arc: String,
    /// 世界规则（不可违背的硬设定）
    pub world_rules: String,
    /// 核心冲突
    pub main_conflict: String,
    /// 禁忌红线（AI 不可触碰的内容）
    pub taboo: String,
    /// 其他备注
    pub notes: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Story {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub volumes: Vec<Volume>,
    /// 故事宪法：常驻注入
    pub constitution: String,
    pub cards: Vec<SettingCard>,
    pub seed: Option<StorySeed>,
    pub outline: Vec<OutlineItem>,
    pub knowledge: Vec<KnowledgeItem>,
    /* ----- v2 新增 ----- */
    /// 章级流水线阶段开关（书级）
    pub pipeline: PipelineConfig,
    /// 伏笔登记表
    pub foreshadows: Vec<ForeshadowItem>,
    /// 分层记忆：卷摘要 / 场景摘要
    pub memory: StoryMemory,
    /// 章末钩子配置
    pub hooks: HooksConfig,
    /// 张力曲线/节拍器配置
    pub tension: TensionConfig,
    /// 灵感碎片箱
    pub inspiration: Vec<InspirationFragment>,
    /// 人物状态表（每章追踪，注入后续章 prompt）
    pub character_states: Vec<CharacterState>,
    /// 最近一次全书一致性审计报告（v2.2，旧 story.json 缺省为 None）
    pub audit: Option<AuditReport>,
    /// 已挂载风格卡的 id（v2.4，单一挂载；旧 story.json 缺省为 None）
    pub style_card_id: Option<String>,
    /// v2.6：挂载的共享世界观库列表（整库挂载 + 书侧排除单条；旧 story.json 缺省为空）
    pub shared_refs: Vec<WorldRef>,
    /// v2.6：封面文件名（约定 "cover.png"，存于书目录下；None = 无封面）
    pub cover: Option<String>,
    /// v3.2：故事圣经（旧 story.json 缺省为空）
    pub bible: StoryBible,
    /// v3.2：全书大纲（三级大纲的第一级；旧 story.json 缺省为空）
    pub book_outline: String,
    /// v4.1：人物关系边（故事地图；旧 story.json 缺省为空）
    pub character_relations: Vec<CharacterRelation>,
}

/* ---------- v2 新增结构 ---------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PipelineConfig {
    pub plan: bool,
    pub draft: bool,
    pub critique: bool,
    pub revise: bool,
    pub max_revise_rounds: u32,
    /// 每章流水线自动提取/更新人物状态（关闭则仅手动维护）
    #[serde(default = "default_true")]
    pub update_characters: bool,
    /// v4.4：手动写作保存后自动刷新本章剧情档案（默认关闭，避免悄悄消耗额度）
    #[serde(default)]
    pub auto_memory: bool,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            plan: true,
            draft: true,
            critique: true,
            revise: true,
            max_revise_rounds: 2,
            update_characters: true,
            auto_memory: false,
        }
    }
}

/// serde 字段缺省兜底（旧 story.json 的 pipeline 对象缺 updateCharacters 键时为 true）
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HooksConfig {
    pub enabled: bool,
    /// 大纲级默认钩子类型：悬念反转 / 危机 / 谜团 / 情绪爆点
    #[serde(rename = "type")]
    pub hook_type: Option<String>,
}

impl Default for HooksConfig {
    fn default() -> Self {
        // v1 旧稿迁移：默认开启章末钩子
        Self { enabled: true, hook_type: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TensionConfig {
    pub enabled: bool,
    /// 节拍模板（起承转合），空则用默认
    pub beat_profile: Vec<f64>,
}

impl Default for TensionConfig {
    fn default() -> Self {
        Self { enabled: true, beat_profile: vec![0.3, 0.5, 0.9, 0.6] }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MemoryEntry {
    /// key：卷 id（volSummaries）或章节 id（sceneSummaries）
    pub key: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryMemory {
    pub vol_summaries: Vec<MemoryEntry>,
    pub scene_summaries: Vec<MemoryEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InspirationFragment {
    pub id: String,
    pub text: String,
    pub created_at: String,
    pub used: bool,
}

/// 伏笔状态机：pendingConfirm → planted →（超期 due）→ resolved
pub const FS_PENDING: &str = "pendingConfirm";
pub const FS_PLANTED: &str = "planted";
pub const FS_DUE: &str = "due";
pub const FS_RESOLVED: &str = "resolved";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForeshadowItem {
    pub id: String,
    pub title: String,
    pub desc: String,
    pub keywords: Vec<String>,
    /// 埋设章（全书序号，从 1 起；v4.2 起为派生缓存，权威值是 plant_chapter_id）
    pub plant_chapter: u32,
    /// v4.2：埋设章 id（权威值；旧稿启动时按序号回填）
    pub plant_chapter_id: String,
    pub status: String,
    /// 期望回收章（全书序号；派生缓存）
    pub due_chapter: Option<u32>,
    /// v4.2：期望回收章 id（权威值）
    pub due_chapter_id: Option<String>,
    pub resolved_chapter: Option<u32>,
    /// v4.2：回收章 id（权威值）
    pub resolved_chapter_id: Option<String>,
    /// true = 全自动入账（跳过待确认）
    pub auto: bool,
}

/// 人物状态机：每章由流水线提取/更新，Plan 阶段压缩注入，
/// 治"长篇 AI 忘记人物当前状态"（位置/处境/携带/情绪漂移）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterState {
    pub name: String,
    pub aliases: Vec<String>,
    pub location: String,
    pub condition: String,
    pub possessions: Vec<String>,
    pub emotion: String,
    /// 最后更新的章（全书序号，从 1 起；0 = 手动录入未关联章节）
    pub updated_chapter: usize,
}

/// v4.1：人物关系边（故事地图）。手动维护，仅展示与参考，不参与 prompt 注入。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterRelation {
    pub id: String,
    /// 起点人物（CharacterState.name）
    pub from: String,
    /// 终点人物
    pub to: String,
    /// 关系类型：师徒 / 亲属 / 盟友 / 敌对 / 爱慕 / 其他
    pub kind: String,
    pub note: String,
    pub created_at: String,
}

/* ---------- 设定卡 / 知识库 / 大纲 / 种子（v1 沿用） ---------- */

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CardField {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingCard {
    pub id: String,
    /// character / world / plot
    pub kind: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub fields: Vec<CardField>,
    pub notes: Option<String>,
    pub always_inject: Option<bool>,
    pub updated_at: String,
    /// v2.6：派生副本来源（共享世界观条目 id；None = 本书自有设定）
    pub derived_from: Option<String>,
    /// v2.6：派生副本来源库名（仅展示用）
    pub world_source_name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnowledgeItem {
    pub id: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub content: String,
    pub pinned: Option<bool>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StorySeed {
    pub title: String,
    pub genre: String,
    pub premise: String,
    pub protagonist: String,
    pub world: String,
    pub conflict: String,
    pub tone: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OutlineItem {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub chapter_id: Option<String>,
    /// 章末钩子类型（大纲项指定）
    pub hook_type: Option<String>,
    /// 张力目标强度（大纲项指定，未指定由流水线按节拍器计算）
    pub tension_target: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookMeta {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub total_chapters: u64,
    pub total_words: u64,
}

/* ---------- v4.4：WebDAV 同步 ---------- */

/// WebDAV 同步配置（密码与其他 API Key 一样加密落盘）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebdavConfig {
    /// 同步根地址，如 https://dav.jianguoyun.com/dav/novel
    pub url: String,
    pub username: String,
    pub password: String,
    /// 启动时自动同步（默认关）
    pub enabled: bool,
    pub last_sync_at: Option<String>,
}

/// 一次同步的统计结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebdavSyncSummary {
    pub uploaded: u32,
    pub downloaded: u32,
    pub conflicts: u32,
    pub skipped: u32,
    /// 单本失败信息（不中断整体同步）
    pub errors: Vec<String>,
    pub last_sync_at: String,
}

/* ---------- LLM ---------- */

/// v4.4.2：单个服务商的独立凭据（key → baseUrl/model），切换服务商时各自记忆
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderProfile {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LlmConfig {
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// v4.4.2：每个服务商各自保存的凭据，切换时互不覆盖；旧配置缺省空表
    #[serde(default)]
    pub provider_profiles: BTreeMap<String, ProviderProfile>,
    /// 毒舌编辑预设（缺省回落主模型）
    pub editor: Option<Box<LlmConfig>>,
    /// v2.10：写作模型预设（初稿/摘要/伏笔/人物/续写/润色/扩写；缺省回落主模型）
    pub drafter: Option<Box<LlmConfig>>,
    /* ----- v2.10：预算 ----- */
    /// 输入单价（元 / 百万 token；0 = 未知，预算口径自动降级为 token）
    pub price_input: f64,
    /// 输出单价（元 / 百万 token；0 = 未知）
    pub price_output: f64,
    /// 模型输出上限（润色/扩写动态预算取 min；None = 不限）
    pub max_output_tokens: Option<u32>,
}

impl LlmConfig {
    /// 编辑模型：配置了 editor 用 editor，否则主模型。
    /// v2.3（R7）：editor 里 apiKey/baseUrl 为空字符串时回填主模型对应字段，
    /// 避免「留空沿用主模型」语义在 settings 保存了空串后产生 401。
    pub fn resolve_editor(&self) -> LlmConfig {
        resolve_preset(self, self.editor.as_deref())
    }

    /// v2.10：写作模型（与 resolve_editor 同构；留空字段回填主模型）
    pub fn resolve_drafter(&self) -> LlmConfig {
        resolve_preset(self, self.drafter.as_deref())
    }
}

/// 预设回落：preset 为 None 用主模型；preset 的 baseUrl/apiKey/model 留空则逐项回填
fn resolve_preset(main: &LlmConfig, preset: Option<&LlmConfig>) -> LlmConfig {
    let mut cfg = preset.cloned().unwrap_or_else(|| main.clone());
    if cfg.base_url.trim().is_empty() {
        cfg.base_url = main.base_url.clone();
    }
    if cfg.api_key.trim().is_empty() {
        cfg.api_key = main.api_key.clone();
    }
    if cfg.model.trim().is_empty() {
        cfg.model = main.model.clone();
    }
    cfg
}

/// 注入引擎挑选后的精简设定卡
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InjectCard {
    pub kind: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub fields: Vec<CardField>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnowledgeEntry {
    pub title: String,
    pub content: String,
}

/// 流式 AI 请求（前端 aiStart）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiRequest {
    pub request_id: String,
    /// continue / polish / expand / test
    pub mode: String,
    pub config: LlmConfig,
    pub title: String,
    pub text: String,
    pub sel_text: Option<String>,
    /// v4.3：选区指令的额外要求（如「更紧张一点」；仅润色/扩写使用）
    pub instruction: Option<String>,
    pub constitution: Option<String>,
    pub cards: Option<Vec<InjectCard>>,
    pub knowledge: Option<Vec<KnowledgeEntry>>,
    /// 用量归账：书籍 id（v2.2，缺省不记账）
    pub book_id: Option<String>,
    /// 用量归账：当前章全书序号
    pub chapter_idx: Option<u32>,
}

/// 一次性（非流式）生成请求
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GenRequest {
    pub config: LlmConfig,
    pub system: String,
    pub user: String,
    pub max_tokens: Option<u32>,
}

/* ---------- 命令返回 ---------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveChapterResult {
    pub word_count: u64,
    pub saved_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunResult {
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GenResult {
    pub ok: bool,
    pub text: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportResult {
    pub ok: bool,
    pub path: Option<String>,
    pub error: Option<String>,
}

/// v4.3：范围 / 平台化导出参数（全部可缺省 = 全书按通用模板导出）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    /// 只导出某一卷（卷 id；None = 全部卷）
    pub volume_id: Option<String>,
    /// 起始章（全书连续序号，1-based；None = 从第一章）
    pub chapter_from: Option<u32>,
    /// 结束章（含；None = 到最后一章）
    pub chapter_to: Option<u32>,
    /// 平台模板：plain / qidian / fanqie / jj（None = plain）
    pub platform: Option<String>,
}

/// 流水线结果：阻塞式返回最新 Story（与 v1 genChapter 兼容）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PipelineResult {
    pub ok: bool,
    pub error: Option<String>,
    pub story: Option<Story>,
}

/// 让流水线里 String/&str 错误可直接用 `?` 转换
impl From<String> for PipelineResult {
    fn from(e: String) -> Self {
        PipelineResult { ok: false, error: Some(e), story: None }
    }
}

impl From<&str> for PipelineResult {
    fn from(e: &str) -> Self {
        PipelineResult { ok: false, error: Some(e.to_string()), story: None }
    }
}

/// 毒舌编辑问题条目
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CritiqueIssue {
    /// 人设崩 / 时间线矛盾 / 注水 / 口头禅 / 逻辑 / 其他
    pub kind: String,
    pub severity: String,
    pub desc: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CritiqueReport {
    pub issues: Vec<CritiqueIssue>,
    /// pass / fix
    pub verdict: String,
}

/// 中文习惯字数统计：CJK 字符逐字计，其余按连续非空白词计（与 v1 一致）
pub fn count_words(text: &str) -> u64 {
    let mut cjk = 0u64;
    let mut other = String::new();
    for ch in text.chars() {
        let c = ch as u32;
        let is_cjk = (0x3400..=0x4DBF).contains(&c) || (0x4E00..=0x9FA5).contains(&c);
        if is_cjk {
            cjk += 1;
            other.push(' ');
        } else if ch.is_whitespace() {
            other.push(' ');
        } else if is_cjk_punct(ch) {
            // v2.9.7：中文标点不计词——此前每个标点被当作 1 个"词"，
            // 3000 字章节系统性虚高 8~12%，每日目标/全书字数随之偏高
            other.push(' ');
        } else {
            other.push(ch);
        }
    }
    let words = other.split_whitespace().count() as u64;
    cjk + words
}

/// CJK 标点：CJK 符号与标点区（、。「」等）、全角 ASCII 标点区（，！？；：等）
fn is_cjk_punct(ch: char) -> bool {
    let c = ch as u32;
    (0x3000..=0x303F).contains(&c) || (0xFF00..=0xFFEF).contains(&c)
}

/* ---------- v2.2：章节历史版本 / 全书一致性审计 / 写作成本 ---------- */

/// 章节备份列表条目（list_chapter_backups 返回）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterBackupInfo {
    pub file_name: String,
    /// 显示用时间戳（2026-12-05T10:30:00）
    pub timestamp: String,
    pub word_count: u64,
}

/// 一致性审计问题条目。LLM 输出约定键为 type（人设|时间线|伏笔|设定矛盾|文风）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuditIssue {
    /// v4.2：稳定标识（旧报告加载时补 uuid）
    pub id: String,
    /// v4.2：pending | ignored | resolved（旧报告补 pending）
    pub status: String,
    /// 涉及章节（全书序号，从 1 起；v4.2 起为派生缓存，权威值是 chapter_ids）
    pub chapter_refs: Vec<u32>,
    /// v4.2：涉及章节 id（权威值；旧报告读取时按序号回填）
    pub chapter_ids: Vec<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub description: String,
    pub suggestion: String,
}

/// 审计报告（story.audit；serde default → 旧 story.json 向前兼容）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuditReport {
    pub run_at: String,
    /// whole | volume
    pub scope: String,
    pub issues: Vec<AuditIssue>,
}

/// 单次 LLM 调用用量明细（usage.json entries）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsageEntry {
    pub ts: String,
    /// 流水线阶段名或编辑器模式名（plan/draft/.../write/polish/expand/audit）
    pub stage: String,
    pub chapter_idx: Option<u32>,
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// true = 无法拿到 provider usage，按字符粗估
    pub estimated: bool,
    /* ----- v2.9.2：截断诊断（旧 usage.json 缺这三键由 default 补齐，零迁移） ----- */
    /// 本次调用的输出上限；None = 旧记录
    pub max_tokens: Option<u32>,
    /// provider 返回的 finish_reason（"stop" / "length" / ...）
    pub finish_reason: Option<String>,
    /// 是否撞到输出上限（finish_reason=length 或 completion ≥ 上限 99%）
    pub truncated: bool,
}

/// usage.json 文件结构
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsageFile {
    pub entries: Vec<UsageEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStageStat {
    pub stage: String,
    pub calls: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageChapterStat {
    pub chapter_idx: u32,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDayStat {
    pub day: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// 用量汇总（get_usage 返回；不做价格换算，前端只展示 token 数）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsageSummary {
    pub total_calls: u64,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub stages: Vec<UsageStageStat>,
    pub chapters: Vec<UsageChapterStat>,
    pub days: Vec<UsageDayStat>,
    /// 最近 20 条明细（新→旧）
    pub recent: Vec<UsageEntry>,
}

/* ---------- v2.3：写作目标统计 / 书籍分析 ---------- */

/// 每日写作字数统计（novels/<书>/writing.json；save_chapter 记录增量）
/// 增量可为负（删字），用 i64 保留真实值
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WritingFile {
    /// 日期（YYYY-MM-DD，本地时区）→ 当日新增字数
    pub days: BTreeMap<String, i64>,
    /// 累计净增字数
    pub total: i64,
}

/// 书籍分析报告（novels/<书>/analysis.json；由分析视图逐块 LLM 生成后汇总）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookAnalysis {
    /// 生成时间（RFC3339）
    pub run_at: String,
    /// 参与分析的文本块数
    pub chunk_count: usize,
    /// 文风分析（段落文本）
    pub style: String,
    /// 结构分析（段落文本）
    pub structure: String,
    /// 对话占比（如「约 35%」）
    pub dialogue_ratio: String,
    /// 优点清单
    pub pros: Vec<String>,
    /// 不足清单
    pub cons: Vec<String>,
    /// 可借鉴的写作技巧清单
    pub techniques: Vec<String>,
}

/* ---------- v2.4 拆书分析：风格卡 ---------- */

/// 风格卡来源信息（拆书输入的元数据）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StyleCardSource {
    /// 参与拆书的总字数（截断后实际送入模型的字数）
    pub chars: usize,
    /// 参与拆书的批次数
    pub batches: usize,
}

/// 风格卡：拆书分析产出（结构 / 钩子 / 人物 / 文笔 / 样章）；
/// v4.6 起增强为「参考书」：额外包含剧情主线、人物档案、世界观与结构拆解。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StyleCard {
    /// Rust 生成，`sc_` 前缀 + 时间戳（防路径穿越）
    pub id: String,
    /// 用户可编辑的展示名（默认取书名 / 来源文件名）
    pub name: String,
    /// 创建时间 ISO8601
    pub created_at: String,
    /// v4.5：最后修改时间 ISO8601（保存时刷新；WebDAV 同步用它判定变更；旧卡缺省为空）
    pub updated_at: String,
    /// v4.6：资产类型——`style`（仅文风）/ `reference`（完整参考书）；旧卡空串按 style 处理
    pub kind: String,
    /// 来源元数据
    pub source: StyleCardSource,
    /// 情节结构规律（章节结构、节奏模板）
    pub structure: String,
    /// 钩子写法规律（开头钩子 / 章末悬念）
    pub hooks: String,
    /// 人物塑造手法
    pub characters: String,
    /// 文笔风格特征（句式、用词、修辞）
    pub prose: String,
    /// 范文片段（1-3 段最具代表性原文）
    pub samples: Vec<String>,
    /// v4.6：剧情主线与关键事件（参考书）
    pub plot: String,
    /// v4.6：主要人物档案（身份/目标/性格/弧光/关系）
    pub character_sheet: String,
    /// v4.6：世界观与关键设定
    pub world_setting: String,
    /// v4.6：全书结构拆解（卷/章骨架、关键节点）
    pub outline: String,
}

/* ---------- v4.7 长书拆解：章节索引 + 按需检索 ---------- */

/// 单章索引（chapters.jsonl 一行）：由便宜模型从该章正文压缩而来
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefChapterIndex {
    /// 全书扁平章节序号（0 起）
    pub idx: usize,
    /// 所属卷名
    pub volume: String,
    /// 章节标题
    pub title: String,
    /// 本章字数
    pub words: u64,
    /// 剧情摘要（150 字内）
    pub summary: String,
    /// 出场人物：名字 + 本章身份/关键动作
    pub characters: Vec<String>,
    /// 地点 / 势力
    pub places: Vec<String>,
    /// 关键事件（按发生顺序）
    pub events: Vec<String>,
    /// 章节类型标签（战斗/爽点/转折/日常/伏笔/感情线）
    pub tags: Vec<String>,
}

/// 长书索引元信息（data/reference-index/<id>/meta.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefIndexMeta {
    /// Rust 生成，`rx_` 前缀
    pub id: String,
    /// 书名（默认取文件名）
    pub title: String,
    /// 来源 txt/md 路径（续跑与去重依据）
    pub source_path: String,
    /// 全书总字数
    pub source_chars: u64,
    /// 识别到的总章数
    pub total_chapters: usize,
    /// 已完成索引的章数
    pub indexed_chapters: usize,
    /// indexing / ready / stopped
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

/// 建索引前的预检结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefIndexPreview {
    pub title: String,
    pub total_chapters: u64,
    pub total_words: u64,
}

/// 检索命中：命中的章节 + 回读的原文片段
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefSearchHit {
    pub idx: usize,
    pub volume: String,
    pub title: String,
    /// 本地打分（字二元组命中加权）
    pub score: f64,
    /// 原文片段（命中词前后截取）
    pub snippet: String,
}

/// 检索问答结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefAskResult {
    pub answer: String,
    /// 本轮引用的章节（前端展示，可回读原文）
    pub hits: Vec<RefSearchHit>,
}

/// 应用级配置（v2.4）：config.json 由「裸 LlmConfig」升级为
/// llm 字段展平 + dailyGoal 的超集结构。serde(flatten) + default
/// 保证旧 config.json（无 dailyGoal 键）与后续版本双向兼容，零迁移。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    /// LLM 配置（与旧 config.json 结构完全一致，展平存储）
    #[serde(flatten)]
    pub llm: LlmConfig,
    /// 全局每日写作目标字数（0 = 未设置）
    pub daily_goal: u32,
    /// v2.6：封面生成 API 配置（OpenAI-compatible images 端点；None = 未启用）
    pub image_api: Option<ImageApiConfig>,
    /* ----- v2.7：备份管理 / 归档提醒（serde default → 旧 config.json 零迁移） ----- */
    /// pre-import 快照自动清理天数（None = 永不清理；旧配置缺省 Some(7)）
    #[serde(default = "default_snapshot_cleanup_days")]
    pub snapshot_cleanup_days: Option<u32>,
    /// 最近一次成功导出/导入归档的时间（RFC3339；None = 从未备份）
    pub last_archive_at: Option<String>,
    /// 备份提醒开关（旧配置缺省开）
    #[serde(default = "default_true")]
    pub archive_reminder_enabled: bool,
    /// 备份提醒周期（天；旧配置缺省 7）
    #[serde(default = "default_archive_reminder_days")]
    pub archive_reminder_days: u32,
    /* ----- v2.10：预算 / 自动归档 / 同步盘提示（serde default → 旧 config.json 零迁移） ----- */
    /// v4.4：WebDAV 同步配置
    #[serde(default)]
    pub webdav: WebdavConfig,
    /// 月预算（0 = 不限）。单位由 budget_unit 决定
    pub budget_monthly: f64,
    /// 预算单位："cny" | "token"（单价为 0 时自动降级为 token 口径）
    #[serde(default = "default_budget_unit")]
    pub budget_unit: String,
    /// 达 100% 时是否拦截 LLM 任务（默认只提示）
    pub budget_block: bool,
    /// 自动归档周期（天；默认 7，0 = 关）
    #[serde(default = "default_auto_archive_days")]
    pub auto_archive_days: u32,
    /// 自动归档每本书保留份数（默认 8，0 = 不限）
    #[serde(default = "default_auto_archive_keep")]
    pub auto_archive_keep: u32,
    /// 最近一次自动归档时间（RFC3339；None = 从未）
    pub last_auto_archive_at: Option<String>,
    /// 同步盘提示已展示过
    pub sync_dir_hint_shown: bool,
}

/// v2.7：快照自动清理缺省 7 天（决策记录 3：默认开而非默认关）
fn default_snapshot_cleanup_days() -> Option<u32> {
    Some(7)
}

/// v2.7：备份提醒周期缺省 7 天
fn default_archive_reminder_days() -> u32 {
    7
}

fn default_auto_archive_days() -> u32 {
    7
}

fn default_auto_archive_keep() -> u32 {
    8
}

fn default_budget_unit() -> String {
    "cny".to_string()
}

/// v2.10：预算总览（get_budget_overview 返回；聚合所有书 usage.json 的本月条目）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BudgetOverview {
    /// 本月已用费用（元；单价为 0 时为 0）
    pub used_cny: f64,
    /// 本月已用 token（输入 + 输出）
    pub used_tokens: u64,
    /// 本月调用次数
    pub calls: u64,
    /// 本月撞顶（输出被截断）次数
    pub truncated: u64,
    /// 预算值（单位由 unit 决定）
    pub budget: f64,
    /// 实际口径："cny" | "token"（单价为 0 时即便配置 cny 也回落 token）
    pub unit: String,
    /// 已用比例（0~1+；预算为 0 时为 0）
    pub ratio: f64,
    /// 是否已开启拦截
    pub block_enabled: bool,
    /// 是否应拦截（block_enabled && ratio >= 1）
    pub blocked: bool,
    /// 月份标签（本地时区，如 "2026-12"）
    pub month_label: String,
}

/* ---------- v2.7：备份管理 / 世界观冲突保护 ---------- */

/// pre-import 快照信息（backup_snapshot_list 返回）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotInfo {
    /// 目录名（backup_snapshot_delete 以此定位）
    pub name: String,
    pub book_id: String,
    /// 目录名内时间戳的展示格式（YYYY-MM-DD HH:MM:SS UTC）
    pub created_at: String,
    /// 递归字节数
    pub size_bytes: u64,
}

/// 备份设置（config.json 同源投影；backup_settings_get 返回 / backup_settings_save 写回）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupSettings {
    pub last_archive_at: Option<String>,
    pub snapshot_cleanup_days: Option<u32>,
    #[serde(default = "default_true")]
    pub archive_reminder_enabled: bool,
    #[serde(default = "default_archive_reminder_days")]
    pub archive_reminder_days: u32,
    /* ----- v2.10：自动归档 ----- */
    #[serde(default = "default_auto_archive_days")]
    pub auto_archive_days: u32,
    #[serde(default = "default_auto_archive_keep")]
    pub auto_archive_keep: u32,
    pub last_auto_archive_at: Option<String>,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            last_archive_at: None,
            snapshot_cleanup_days: default_snapshot_cleanup_days(),
            archive_reminder_enabled: true,
            archive_reminder_days: default_archive_reminder_days(),
            auto_archive_days: default_auto_archive_days(),
            auto_archive_keep: default_auto_archive_keep(),
            last_auto_archive_at: None,
        }
    }
}

/// 世界观条目冲突查询结果（world_entry_conflict 返回）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldEntryConflict {
    /// 目标 id 已存在
    pub exists: bool,
    /// 现有条目标题（不存在为空串）
    pub existing_title: String,
    /// 新 title 与现有标题相同（视为编辑本条目，直接放行）
    pub name_matches: bool,
}

/* ---------- v2.6：整书备份/导出归档 ---------- */

/// .nwarc 包内条目清单（相对包根路径 + 字节数）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveEntry {
    /// 包内相对路径（如 "novel/story.json"、"novel/chapters/c1.md"）
    pub path: String,
    pub size: u64,
}

/// .nwarc 包清单（manifest.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveManifest {
    /// 固定 "nwarc"
    pub format: String,
    /// 当前为 1；导入时 >1 拒绝
    pub format_version: u32,
    pub app_version: String,
    pub created_at: String,
    pub book_name: String,
    pub book_id: String,
    pub include_versions: bool,
    pub entries: Vec<ArchiveEntry>,
    /// 预留校验和（当前留空）
    pub checksum: String,
}

/// 归档预检结果（archive_check 返回）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveCheckResult {
    pub ok: bool,
    pub error: Option<String>,
    pub manifest: Option<ArchiveManifest>,
    /// 包内 bookId 与本机某本现有书的 id 冲突（提示可覆盖）
    pub book_id_exists: bool,
    /// 包内书名与本机现有书重名（三选一：overwrite / rename / cancel）
    pub name_conflict: bool,
}

/// 导入归档结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveImportResult {
    pub ok: bool,
    pub error: Option<String>,
    /// 导入后（或冲突另存时新生成）的书籍 id
    pub book_id: Option<String>,
    /// true = 覆盖了原有书籍（导入前已强制快照到 versions/pre-import-<ts>/）
    pub overwrote: bool,
}

/* ---------- v4.3：存量书稿导入（txt/md → 自动分卷分章） ---------- */

/// 导入预览：单个章节（只回传标题与字数，不回传正文）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManuscriptChapterPreview {
    pub title: String,
    pub word_count: u64,
}

/// 导入预览：单卷
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManuscriptVolumePreview {
    pub title: String,
    pub chapters: Vec<ManuscriptChapterPreview>,
}

/// 导入预览（manuscript_preview 返回）：识别到的书名与分章结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManuscriptPreview {
    pub title: String,
    pub volumes: Vec<ManuscriptVolumePreview>,
    pub total_chapters: u64,
    pub total_words: u64,
}

/// 导入结果（import_manuscript 返回）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManuscriptImportResult {
    pub ok: bool,
    pub error: Option<String>,
    pub book_id: Option<String>,
    pub title: Option<String>,
    pub total_chapters: u64,
    pub total_words: u64,
}

/* ---------- v2.6：多书世界观共享 ---------- */

/// WorldEntry.type 枚举（对齐知识库）：character / faction / location / rule / misc
pub const WE_CHARACTER: &str = "character";
pub const WE_FACTION: &str = "faction";
pub const WE_LOCATION: &str = "location";
pub const WE_RULE: &str = "rule";
pub const WE_MISC: &str = "misc";

pub fn is_valid_world_entry_type(t: &str) -> bool {
    matches!(t, WE_CHARACTER | WE_FACTION | WE_LOCATION | WE_RULE | WE_MISC)
}

/// 共享世界观条目（shared-worlds/<worldId>/entries/<entryId>.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldEntry {
    /// Rust 生成，`we_` 前缀（防路径穿越）
    pub id: String,
    /// character / faction / location / rule / misc
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub fields: Vec<CardField>,
    pub notes: Option<String>,
    pub updated_at: String,
}

/// 共享世界观库元信息（shared-worlds/<worldId>/world.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldMeta {
    /// Rust 生成，`w_` 前缀（防路径穿越）
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    /// 条目缓存计数（展示用；以 entries 目录实际为准）
    pub entry_count: u32,
}

/// 书侧共享库引用（story.sharedRefs 元素）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldRef {
    pub world_id: String,
    /// 书侧排除的条目 id（这些条目不注入 prompt）
    pub excluded: Vec<String>,
    /// 上次同步检查时间（仅提示用，不自动改写本书设定）
    pub synced_at: Option<String>,
}

/// 共享库列表条目（world_list 返回：元信息 + 条目数）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldSummary {
    pub meta: WorldMeta,
    /// 条目简要清单（id/type/title），供挂载前预览
    pub entries: Vec<WorldEntry>,
}

/* ---------- v2.6：封面生成 ---------- */

/// 封面生成 API 配置（config.json imageApi 字段；OpenAI-compatible images 端点）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageApiConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// 请求尺寸（如 "1024x1024"，缺省由服务端决定）
    pub size: Option<String>,
}

/* ---------- v2.5 全书改稿指令 / 一致性 lint / 性能实测 ---------- */

/// 改稿计划条目状态机：planned → approved（用户显式批准闸门）→ executed
pub const RI_PLANNED: &str = "planned";
pub const RI_APPROVED: &str = "approved";
pub const RI_EXECUTED: &str = "executed";

/// 改稿计划整体状态：planned（分析完成待批准）/ paused（中断可续跑）/ completed（全部执行完）
pub const RP_PLANNED: &str = "planned";
pub const RP_PAUSED: &str = "paused";
pub const RP_COMPLETED: &str = "completed";

/// RevisionPlan.status 缺省值（旧文件/精简 JSON 缺该字段时回落 planned）
fn default_plan_status() -> String {
    RP_PLANNED.to_string()
}

/// 改稿计划受影响章节条目
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RevisionItem {
    pub chapter_id: String,
    /// 全书序号（从 1 起，Rust 校验存在性后写入）
    pub chapter_idx: u32,
    pub title: String,
    /// high | medium | low
    pub impact: String,
    /// 该章修改要点（来自分析侧单次 LLM 输出）
    pub notes: String,
    /// planned | approved | executed
    pub state: String,
}

/// 改稿计划（revisions/<planId>.json 独立存储，不进 story.json，零迁移）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RevisionPlan {
    /// Rust 生成，`rev_` 前缀 + 时间戳（防路径穿越）
    pub id: String,
    pub created_at: String,
    /// 用户输入的全书改稿指令
    pub instruction: String,
    /// planned | paused | completed
    #[serde(default = "default_plan_status")]
    pub status: String,
    /// 执行前已做全书快照（复用 backup_chapter_file force=true，只做一次）
    pub snapshot_taken: bool,
    pub items: Vec<RevisionItem>,
}

/// lint 可疑项（零 LLM 本地扫描产出；AI 复核为用户按项显式触发）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LintFinding {
    /// 规则 id：body_state / location_jump / dead_reappear / possession_shift / identity_drift / foreshadow_timeline
    pub rule: String,
    /// 关键人物名（有则填）
    pub character: Option<String>,
    /// 可疑章节（全书序号，从 1 起）
    pub chapter_idx: u32,
    /// 证据片段（原文摘录）
    pub evidence: Vec<String>,
    /// 置信度 0-100（关键词命中越多越高）
    pub confidence: u8,
}

/// lint 规则开关与关键词表（lint_rules.json 配置文件级，无 UI 编辑）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LintRules {
    /// 规则 id → 是否启用
    pub enabled: std::collections::HashMap<String, bool>,
    /// 规则 id → 自定义关键词表（覆盖内置默认）
    pub keywords: std::collections::HashMap<String, Vec<String>>,
}

/// 性能实测结果（generate_perf_book 后 measure_perf_ops 产出）
/// v4.0.1（R-06）：性能实测结果仅 dev/test 构建使用，release 不编译以免死代码告警
#[cfg(any(debug_assertions, test))]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PerfResult {
    /// 打开书籍（load_story_from + 全部章节元数据）耗时 ms
    pub open_ms: f64,
    /// 章节列表搜索（标题+正文关键词，进程内缓存）耗时 ms
    pub search_ms: f64,
    /// 搜索冷读（无缓存，直读磁盘）耗时 ms
    pub search_cold_ms: f64,
    /// 章节切换（读单章正文）耗时 ms
    pub switch_ms: f64,
    pub chapter_count: usize,
    pub ran_at: String,
}

/* ---------- v2.8：灵感模式（访谈 + 蓝图；与灵感碎片箱 InspirationFragment 零交集） ---------- */

/// InspirationDraft.stage 状态机：thinking（想法/访谈中）→ answered（已答完待生成蓝图）→ blueprinted（蓝图已生成）
pub const ID_STAGE_THINKING: &str = "thinking";
pub const ID_STAGE_ANSWERED: &str = "answered";
pub const ID_STAGE_BLUEPRINTED: &str = "blueprinted";

/// 访谈问题（kind：single 单选 / multi 多选 / text 自由文本；
/// dimension：genre|protagonist|goal|hook|world|length，字数题 dimension=length 必答）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InterviewQuestion {
    pub id: String,
    pub text: String,
    pub kind: String,
    pub options: Vec<String>,
    pub required: bool,
    pub dimension: String,
}

/// interview_generate 返回（fallbackUsed=true 表示已降级为固定保底六问）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InterviewResult {
    pub questions: Vec<InterviewQuestion>,
    pub fallback_used: bool,
    /// v4.7.11：降级原因（未配置/接口报错/解析失败），用于前端提示，不再让用户猜
    pub fallback_reason: Option<String>,
}

/// 蓝图设定卡草案（成书映射为 SettingCard；主角卡由 Rust 在映射时标记 alwaysInject）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlueprintCard {
    /// character / world / plot
    pub kind: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub fields: Vec<CardField>,
    pub notes: Option<String>,
}

/// 蓝图世界观条目草案（成书映射为 KnowledgeItem；kind 对齐 WE_* 枚举）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlueprintWorldEntry {
    /// character / faction / location / rule / misc
    pub kind: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub content: String,
}

/// 蓝图章节细纲条目（一条 = 一个 OutlineItem = 一章）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlueprintChapter {
    pub title: String,
    pub summary: String,
    /// 悬念反转 / 危机 / 谜团 / 情绪爆点（None = 未指定）
    pub hook_type: Option<String>,
    /// v4.0.1：true = 占位章纲（卷规划模式或生成失败），禁止直接成书；
    /// 旧草稿缺省 false（读入时按旧占位文案回填，见 inspiration::mark_legacy_placeholders）
    pub placeholder: bool,
}

/// 蓝图（访谈档案 → 四区草案；全部字段可编辑后确认成书）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Blueprint {
    pub title: String,
    pub genre: String,
    pub premise: String,
    pub protagonist: String,
    pub conflict: String,
    pub tone: String,
    /// 世界观摘要（seed.world 取此字段，非条目列表）
    pub world_brief: String,
    /// 字数预期（如 200000 = 20 万字）
    pub word_target: u32,
    /// 章节数 = words_to_chapters(wordTarget)，clamp 20..300
    pub chapter_count: u32,
    /// 故事宪法（Rust 已在生成时追加节奏行）
    pub constitution: String,
    pub cards: Vec<BlueprintCard>,
    /// 世界观条目（留空 = 成书不建条目）
    pub world_entries: Vec<BlueprintWorldEntry>,
    /// P0 固定单卷
    pub volume_title: String,
    pub volume_summary: String,
    pub chapters: Vec<BlueprintChapter>,
}

/// v3.0：一卷蓝图。每卷就是一份完整 Blueprint（核心设定/世界观为全书共享副本），
/// `gen_core/gen_world/gen_volume/gen_chapter_batches` 零改动复用。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlueprintVolume {
    /// 卷名（与 blueprint.volumeTitle 同步，供卷 Tab 展示）
    pub title: String,
    /// 卷梗概（与 blueprint.volumeSummary 同步）
    pub summary: String,
    /// 本卷目标字数
    pub word_target: u32,
    /// 本卷完整蓝图：core 字段为共享设定副本，chapters 为本卷细纲
    pub blueprint: Blueprint,
}

/// 灵感草稿（data/blueprints.json；v2.9 起多草稿 DraftStore 存储；serde default → 旧/缺字段零迁移）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InspirationDraft {
    pub id: String,
    /// thinking | answered | blueprinted
    pub stage: String,
    pub idea: String,
    pub questions: Vec<InterviewQuestion>,
    /// 与 questions 一一对应的答案（空串 = 跳过）
    pub answers: Vec<String>,
    pub fallback_used: bool,
    pub blueprint: Option<Blueprint>,
    /// v3.0：多卷规划（非空 = 多卷模式；空 = 旧单卷模式，读 blueprint）
    pub volumes: Vec<BlueprintVolume>,
    /// v3.0：试写开篇正文（None = 未试写；成书时写入第 1 章）
    pub preview_chapter: Option<String>,
    /// v3.0：蓝图页当前卷（前端状态；后端仅存续，缺省 0）
    pub active_volume: usize,
    /// v2.9：已追问轮次（0~2，后端强制拒绝第 3 轮；旧草稿缺省 0）
    pub followup_rounds: u32,
    /// v2.9：选用的风格卡来源（None = 不使用；成书时深拷贝进新书；旧草稿缺省 None）
    pub style_card_ref: Option<StyleCardRef>,
    /// v2.9：选用的共享世界观库 id 列表（成书时写 story.sharedRefs；旧草稿缺省空）
    pub shared_world_ids: Vec<String>,
    /// v4.7.7：选用的独立人设卡 id 列表（仅用于人物生成时参考；旧草稿缺省空）
    pub reference_persona_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// v2.9：风格卡引用（灵感阶段跨书选用；成书时深拷贝进新书并设 style_card_id）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StyleCardRef {
    pub book_id: String,
    pub card_id: String,
}

/// v2.9：interview_followup 返回（degraded=true 表示已降级，questions 为空、不产出任何问题，既有问答不受影响）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FollowupResult {
    pub questions: Vec<InterviewQuestion>,
    pub degraded: bool,
}

/// v2.9：跨书风格卡列表条目（style_list_all 返回；标注来源书名）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StyleCardListItem {
    pub book_id: String,
    pub book_title: String,
    pub card: StyleCard,
}

/// v2.9：blueprints.json 多草稿存储（上限 10；旧单对象文件由 load 层自动包装进 drafts[0]，零迁移）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftStore {
    pub drafts: Vec<InspirationDraft>,
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn main_config() -> LlmConfig {
        LlmConfig {
            provider: "deepseek".into(),
            base_url: "https://api.deepseek.com/v1".into(),
            api_key: "sk-main".into(),
            model: "deepseek-chat".into(),
            editor: None,
            drafter: None,
            price_input: 0.0,
            price_output: 0.0,
            max_output_tokens: None,
            provider_profiles: Default::default(),
        }
    }

    #[test]
    fn test_resolve_editor_no_editor_returns_main() {
        let cfg = main_config().resolve_editor();
        assert_eq!(cfg.api_key, "sk-main");
        assert_eq!(cfg.base_url, "https://api.deepseek.com/v1");
        assert_eq!(cfg.model, "deepseek-chat");
    }

    #[test]
    fn test_resolve_editor_backfills_empty_api_key_and_base_url() {
        // R7：settings 保存了 editor 但 apiKey/baseUrl 为空字符串（「留空沿用主模型」）
        let mut cfg = main_config();
        cfg.editor = Some(Box::new(LlmConfig {
            provider: "custom".into(),
            base_url: "".into(),
            api_key: "  ".into(),
            model: "glm-4-flash".into(),
            editor: None,
            drafter: None,
            price_input: 0.0,
            price_output: 0.0,
            max_output_tokens: None,
            provider_profiles: Default::default(),
        }));
        let ed = cfg.resolve_editor();
        assert_eq!(ed.api_key, "sk-main", "空 apiKey 应回填主模型 key");
        assert_eq!(ed.base_url, "https://api.deepseek.com/v1", "空 baseUrl 应回填主模型 baseUrl");
        assert_eq!(ed.model, "glm-4-flash", "editor 自己的 model 保留");
    }

    #[test]
    fn test_resolve_editor_keeps_non_empty_editor_fields() {
        let mut cfg = main_config();
        cfg.editor = Some(Box::new(LlmConfig {
            provider: "custom".into(),
            base_url: "https://api.moonshot.cn/v1".into(),
            api_key: "sk-editor".into(),
            model: "moonshot-v1-32k".into(),
            editor: None,
            drafter: None,
            price_input: 0.0,
            price_output: 0.0,
            max_output_tokens: None,
            provider_profiles: Default::default(),
        }));
        let ed = cfg.resolve_editor();
        assert_eq!(ed.api_key, "sk-editor");
        assert_eq!(ed.base_url, "https://api.moonshot.cn/v1");
        assert_eq!(ed.model, "moonshot-v1-32k");
    }

    #[test]
    fn test_chapter_meta_draft_serde_roundtrip_and_legacy_default() {
        // v2.2 story.json 无 draft 键 → serde default 补 None（向前兼容）
        let raw = r#"{"id":"c1","title":"章一","wordCount":10,"updatedAt":"2026-01-01T00:00:00Z"}"#;
        let meta: ChapterMeta = serde_json::from_str(raw).unwrap();
        assert!(meta.draft.is_none());
        // 带 draft 的 roundtrip 输出 camelCase
        let meta = ChapterMeta { draft: Some("初稿正文".into()), ..Default::default() };
        let v: serde_json::Value = serde_json::to_value(&meta).unwrap();
        assert_eq!(v["draft"], "初稿正文");
    }

    #[test]
    fn test_writing_file_roundtrip() {
        let mut wf = WritingFile::default();
        wf.days.insert("2026-01-05".into(), 1200);
        wf.days.insert("2026-01-06".into(), -100);
        wf.total = 1100;
        let json = serde_json::to_string(&wf).unwrap();
        let back: WritingFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.days.get("2026-01-05"), Some(&1200));
        assert_eq!(back.days.get("2026-01-06"), Some(&-100));
        assert_eq!(back.total, 1100);
        // camelCase 键
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(v.get("days").is_some() && v.get("total").is_some());
    }

    #[test]
    fn test_style_card_serde_roundtrip_and_legacy_default() {
        // 全字段 roundtrip（camelCase）
        let card = StyleCard {
            id: "sc_20260101".into(),
            name: "测试风格".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-02T00:00:00Z".into(),
            kind: "reference".into(),
            source: StyleCardSource { chars: 8000, batches: 1 },
            structure: "三幕结构".into(),
            hooks: "章末悬念".into(),
            characters: "以对话立人".into(),
            prose: "短句为主".into(),
            samples: vec!["样章一".into()],
            plot: "少年出山".into(),
            character_sheet: "主角：林川".into(),
            world_setting: "灵气复苏".into(),
            outline: "卷一立身".into(),
        };
        let v: serde_json::Value = serde_json::to_value(&card).unwrap();
        assert_eq!(v["id"], "sc_20260101");
        assert_eq!(v["source"]["chars"], 8000);
        assert_eq!(v["source"]["batches"], 1);
        let back: StyleCard = serde_json::from_value(v).unwrap();
        assert_eq!(back.name, "测试风格");
        assert_eq!(back.samples.len(), 1);
        // 旧版兼容：缺字段由 serde default 补齐
        let legacy: StyleCard = serde_json::from_str(r#"{"id":"sc_x","name":"n"}"#).unwrap();
        assert!(legacy.structure.is_empty());
        assert!(legacy.samples.is_empty());
        assert!(legacy.kind.is_empty());
        assert!(legacy.plot.is_empty());
        assert!(legacy.character_sheet.is_empty());
    }

    #[test]
    fn test_app_config_backward_compatible() {
        // 旧 config.json（裸 LlmConfig，无 dailyGoal 键）→ 读取不报错，dailyGoal=0
        let raw = r#"{"provider":"deepseek","baseUrl":"https://api.deepseek.com/v1","apiKey":"sk-main","model":"deepseek-chat"}"#;
        let cfg: AppConfig = serde_json::from_str(raw).unwrap();
        assert_eq!(cfg.llm.api_key, "sk-main");
        assert_eq!(cfg.daily_goal, 0);
        // 新结构 roundtrip：dailyGoal 展平为顶层键（不嵌套）
        let app = AppConfig { llm: main_config(), daily_goal: 2000, image_api: None, ..Default::default() };
        let v: serde_json::Value = serde_json::to_value(&app).unwrap();
        assert_eq!(v["dailyGoal"], 2000);
        assert!(v.get("provider").is_some(), "llm 字段应展平在顶层");
        let back: AppConfig = serde_json::from_value(v).unwrap();
        assert_eq!(back.daily_goal, 2000);
        assert_eq!(back.llm.model, "deepseek-chat");
    }

    /* ----- v2.5：改稿计划 / lint / perf ----- */

    #[test]
    fn test_revision_plan_serde_roundtrip_and_legacy_default() {
        let plan = RevisionPlan {
            id: "rev_1730000000".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            instruction: "主角弧光从冷峻转向温度".into(),
            status: RP_PAUSED.into(),
            snapshot_taken: true,
            items: vec![RevisionItem {
                chapter_id: "c1".into(),
                chapter_idx: 1,
                title: "开端".into(),
                impact: "high".into(),
                notes: "重写开场对话".into(),
                state: RI_APPROVED.into(),
            }],
        };
        let v: serde_json::Value = serde_json::to_value(&plan).unwrap();
        assert_eq!(v["id"], "rev_1730000000");
        assert_eq!(v["status"], "paused");
        assert_eq!(v["snapshotTaken"], true);
        assert_eq!(v["items"][0]["chapterIdx"], 1);
        assert_eq!(v["items"][0]["state"], "approved");
        let back: RevisionPlan = serde_json::from_value(v).unwrap();
        assert_eq!(back.items[0].impact, "high");
        // 旧/缺字段兼容：缺 items、缺 snapshotTaken 都由 default 补齐
        let legacy: RevisionPlan = serde_json::from_str(r#"{"id":"rev_x","instruction":"i"}"#).unwrap();
        assert!(legacy.items.is_empty());
        assert!(!legacy.snapshot_taken);
        assert_eq!(legacy.status, RP_PLANNED, "status 缺省 planned");
    }

    #[test]
    fn test_lint_finding_and_rules_roundtrip() {
        let f = LintFinding {
            rule: "dead_reappear".into(),
            character: Some("林惊尘".into()),
            chapter_idx: 42,
            evidence: vec!["林惊尘已死，此刻却开口说话".into()],
            confidence: 80,
        };
        let v: serde_json::Value = serde_json::to_value(&f).unwrap();
        assert_eq!(v["rule"], "dead_reappear");
        assert_eq!(v["character"], "林惊尘");
        assert_eq!(v["chapterIdx"], 42);
        assert_eq!(v["confidence"], 80);
        let back: LintFinding = serde_json::from_value(v).unwrap();
        assert_eq!(back.evidence.len(), 1);
        // LintRules 配置 roundtrip
        let mut rules = LintRules::default();
        rules.enabled.insert("dead_reappear".into(), false);
        rules.keywords.insert("location_jump".into(), vec!["瞬移".into()]);
        let rv = serde_json::to_value(&rules).unwrap();
        assert_eq!(rv["enabled"]["dead_reappear"], false);
        assert_eq!(rv["keywords"]["location_jump"][0], "瞬移", "HashMap 键名本身不做 rename，配置以规则 id 原样存取");
    }

    /* ----- v2.6：归档 / 共享世界观 / 封面 ----- */

    /* ----- v2.8：灵感模式（访谈/蓝图）serde 兼容 ----- */

    fn sample_blueprint() -> Blueprint {
        Blueprint {
            title: "末世大厨".into(),
            genre: "末世种田".into(),
            premise: "会厨艺的护士在末世开灶台".into(),
            protagonist: "林小满，急诊科护士".into(),
            conflict: "物资匮乏与人心的拉扯".into(),
            tone: "温暖治愈带爽感".into(),
            world_brief: "大灾变后的聚居地时代".into(),
            word_target: 200000,
            chapter_count: 80,
            constitution: "以烟火气对抗末世寒意".into(),
            cards: vec![BlueprintCard {
                kind: "character".into(),
                title: "林小满".into(),
                aliases: vec!["小满".into()],
                fields: vec![CardField { label: "身份".into(), value: "护士".into() }],
                notes: Some("主角".into()),
            }],
            world_entries: vec![BlueprintWorldEntry {
                kind: "location".into(),
                title: "东风聚居地".into(),
                aliases: vec![],
                content: "城区边缘的幸存者营地".into(),
            }],
            volume_title: "第一卷 灶火初燃".into(),
            volume_summary: "主角落脚聚居地，以厨艺立足".into(),
            chapters: vec![BlueprintChapter {
                title: "第一章 冷灶".into(),
                summary: "主角抵达聚居地，用一碗热汤换来住处".into(),
                hook_type: Some("悬念反转".into()),
                placeholder: false,
            }],
        }
    }

    #[test]
    fn test_inspiration_types_serde_roundtrip_camel_case() {
        let draft = InspirationDraft {
            id: "d1".into(),
            stage: ID_STAGE_BLUEPRINTED.into(),
            idea: "末世种田文".into(),
            questions: vec![InterviewQuestion {
                id: "q1".into(),
                text: "什么类型？".into(),
                kind: "single".into(),
                options: vec!["末世种田".into()],
                required: true,
                dimension: "genre".into(),
            }],
            answers: vec!["末世种田".into()],
            fallback_used: false,
            blueprint: Some(sample_blueprint()),
            followup_rounds: 1,
            style_card_ref: Some(StyleCardRef { book_id: "b-src".into(), card_id: "sc_x".into() }),
            shared_world_ids: vec!["w_abc".into()],
            reference_persona_ids: vec!["sc_persona".into()],
            volumes: vec![],
            preview_chapter: None,
            active_volume: 0,
            created_at: "2026-12-05T00:00:00Z".into(),
            updated_at: "2026-12-05T00:00:00Z".into(),
        };
        let v: serde_json::Value = serde_json::to_value(&draft).unwrap();
        assert_eq!(v["stage"], "blueprinted");
        assert_eq!(v["fallbackUsed"], false);
        assert_eq!(v["followupRounds"], 1);
        assert_eq!(v["styleCardRef"]["bookId"], "b-src");
        assert_eq!(v["styleCardRef"]["cardId"], "sc_x");
        assert_eq!(v["sharedWorldIds"][0], "w_abc");
        assert_eq!(v["referencePersonaIds"][0], "sc_persona");
        assert_eq!(v["questions"][0]["dimension"], "genre");
        let bp = &v["blueprint"];
        assert_eq!(bp["worldBrief"], "大灾变后的聚居地时代");
        assert_eq!(bp["wordTarget"], 200000);
        assert_eq!(bp["chapterCount"], 80);
        assert_eq!(bp["worldEntries"][0]["kind"], "location");
        assert_eq!(bp["chapters"][0]["hookType"], "悬念反转");
        let back: InspirationDraft = serde_json::from_value(v).unwrap();
        assert_eq!(back.blueprint.unwrap().chapters[0].title, "第一章 冷灶");
    }

    #[test]
    fn test_inspiration_types_legacy_missing_fields_default() {
        // 旧/缺字段兼容：blueprints.json 缺 v2.8 任意键 → serde default 补齐，零迁移
        let raw = r#"{"id":"d1","stage":"thinking","idea":"一个想法"}"#;
        let d: InspirationDraft = serde_json::from_str(raw).unwrap();
        assert!(d.questions.is_empty());
        assert!(d.answers.is_empty());
        assert!(!d.fallback_used);
        assert!(d.blueprint.is_none());
        // v2.9 新字段：旧草稿（无 v2.9 键）→ 默认值，零迁移
        assert_eq!(d.followup_rounds, 0, "追问轮次缺省 0");
        assert!(d.style_card_ref.is_none(), "风格卡引用缺省不使用");
        assert!(d.shared_world_ids.is_empty(), "共享世界观缺省不挂接");
        // 蓝图部分缺字段
        let b: Blueprint = serde_json::from_str(r#"{"title":"书名"}"#).unwrap();
        assert!(b.cards.is_empty());
        assert_eq!(b.word_target, 0);
        assert!(b.chapters.is_empty());
        // 空 JSON 也能回落为全默认（损坏文件兜底由命令层处理为 None）
        let d2: InspirationDraft = serde_json::from_str("{}").unwrap();
        assert!(d2.blueprint.is_none());
    }

    #[test]
    fn test_v29_types_serde_roundtrip_and_legacy_compat() {
        // FollowupResult roundtrip（camelCase）
        let fr = FollowupResult {
            questions: vec![InterviewQuestion {
                id: "fq1".into(),
                text: "追问一".into(),
                kind: "text".into(),
                options: vec![],
                required: false,
                dimension: "hook".into(),
            }],
            degraded: false,
        };
        let v: serde_json::Value = serde_json::to_value(&fr).unwrap();
        assert_eq!(v["questions"][0]["text"], "追问一");
        assert_eq!(v["degraded"], false);
        let back: FollowupResult = serde_json::from_value(v).unwrap();
        assert_eq!(back.questions.len(), 1);
        // 降级结构：空 questions + degraded
        let deg: FollowupResult = serde_json::from_str(r#"{"questions":[],"degraded":true}"#).unwrap();
        assert!(deg.degraded);
        assert!(deg.questions.is_empty());

        // StyleCardListItem roundtrip（含来源书名）
        let item = StyleCardListItem {
            book_id: "b1".into(),
            book_title: "旧书甲".into(),
            card: StyleCard { id: "sc_x".into(), name: "卡片一".into(), ..Default::default() },
        };
        let v: serde_json::Value = serde_json::to_value(&item).unwrap();
        assert_eq!(v["bookId"], "b1");
        assert_eq!(v["bookTitle"], "旧书甲");
        assert_eq!(v["card"]["id"], "sc_x");
        let back: StyleCardListItem = serde_json::from_value(v).unwrap();
        assert_eq!(back.card.id, "sc_x");

        // DraftStore roundtrip（camelCase drafts 键）
        let store = DraftStore { drafts: vec![InspirationDraft { id: "d1".into(), ..Default::default() }] };
        let v: serde_json::Value = serde_json::to_value(&store).unwrap();
        assert_eq!(v["drafts"][0]["id"], "d1");
        let back: DraftStore = serde_json::from_value(v).unwrap();
        assert_eq!(back.drafts.len(), 1);
        // 旧单对象 JSON（无 drafts 键）→ DraftStore 直接反序列化得空列表（字段全 default、未知键忽略）；
        // 单对象兼容包装由 inspiration.rs normalize_draft_store 负责
        let legacy: DraftStore = serde_json::from_str(r#"{"id":"d1","idea":"旧草稿"}"#).unwrap();
        assert!(legacy.drafts.is_empty());
    }

    #[test]
    fn test_inspiration_stage_constants() {
        assert_eq!(ID_STAGE_THINKING, "thinking");
        assert_eq!(ID_STAGE_ANSWERED, "answered");
        assert_eq!(ID_STAGE_BLUEPRINTED, "blueprinted");
    }

    #[test]
    fn test_archive_manifest_roundtrip_and_version_gate() {
        let m = ArchiveManifest {
            format: "nwarc".into(),
            format_version: 1,
            app_version: "2.6.0".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            book_name: "测试书".into(),
            book_id: "b1".into(),
            include_versions: false,
            entries: vec![ArchiveEntry { path: "novel/story.json".into(), size: 100 }],
            checksum: "".into(),
        };
        let v: serde_json::Value = serde_json::to_value(&m).unwrap();
        assert_eq!(v["format"], "nwarc");
        assert_eq!(v["formatVersion"], 1);
        assert_eq!(v["bookName"], "测试书");
        assert_eq!(v["entries"][0]["path"], "novel/story.json");
        let back: ArchiveManifest = serde_json::from_value(v).unwrap();
        assert_eq!(back.entries.len(), 1);
        assert_eq!(back.format_version, 1);
        // 旧/缺字段包容错：缺 entries、checksum 由 default 补齐
        let legacy: ArchiveManifest =
            serde_json::from_str(r#"{"format":"nwarc","formatVersion":1,"bookId":"b1"}"#).unwrap();
        assert!(legacy.entries.is_empty());
    }

    #[test]
    fn test_story_shared_refs_and_cover_serde_default() {
        // 旧 story.json 无 sharedRefs/cover 键 → serde default 补空，零迁移
        let raw = r#"{"id":"b1","title":"书"}"#;
        let s: Story = serde_json::from_str(raw).unwrap();
        assert!(s.shared_refs.is_empty());
        assert!(s.cover.is_none());
        // v3.2：旧 story.json 无 bible/bookOutline 键 → 默认空
        assert!(s.book_outline.is_empty());
        assert!(s.bible.logline.is_empty());
        assert!(s.bible.notes.is_empty());
        // 旧卷无 outline 键 → 默认空
        let vol: Volume = serde_json::from_str(r#"{"id":"v1","title":"第一卷"}"#).unwrap();
        assert!(vol.outline.is_empty());
        // roundtrip camelCase
        let mut s = Story::default();
        s.shared_refs.push(WorldRef {
            world_id: "w_1".into(),
            excluded: vec!["we_9".into()],
            synced_at: None,
        });
        s.cover = Some("cover.png".into());
        let v: serde_json::Value = serde_json::to_value(&s).unwrap();
        assert_eq!(v["sharedRefs"][0]["worldId"], "w_1");
        assert_eq!(v["sharedRefs"][0]["excluded"][0], "we_9");
        assert_eq!(v["cover"], "cover.png");
    }

    #[test]
    fn test_setting_card_derived_fields_and_world_entry_type() {
        // 旧设定卡无 derivedFrom/worldSourceName → default 补 None
        let raw = r#"{"id":"c1","kind":"character","title":"主角"}"#;
        let card: SettingCard = serde_json::from_str(raw).unwrap();
        assert!(card.derived_from.is_none());
        assert!(card.world_source_name.is_none());
        let card = SettingCard {
            derived_from: Some("we_1".into()),
            world_source_name: Some("东陆世界观".into()),
            ..Default::default()
        };
        let v: serde_json::Value = serde_json::to_value(&card).unwrap();
        assert_eq!(v["derivedFrom"], "we_1");
        assert_eq!(v["worldSourceName"], "东陆世界观");
        // WorldEntry type 枚举对齐
        assert!(is_valid_world_entry_type(WE_FACTION));
        assert!(!is_valid_world_entry_type("magic"));
        let e = WorldEntry { id: "we_1".into(), kind: WE_RULE.into(), title: "灵力规则".into(), ..Default::default() };
        let v: serde_json::Value = serde_json::to_value(&e).unwrap();
        assert_eq!(v["type"], "rule");
        let back: WorldEntry = serde_json::from_value(v).unwrap();
        assert_eq!(back.kind, WE_RULE);
    }

    #[test]
    fn test_app_config_image_api_optional_and_camel_case() {
        // 旧 config.json 无 imageApi → None
        let raw = r#"{"provider":"deepseek","baseUrl":"https://x/v1","apiKey":"k","model":"m"}"#;
        let cfg: AppConfig = serde_json::from_str(raw).unwrap();
        assert!(cfg.image_api.is_none());
        let cfg = AppConfig {
            llm: main_config(),
            daily_goal: 0,
            image_api: Some(ImageApiConfig {
                base_url: "https://api.x.com/v1".into(),
                api_key: "sk-img".into(),
                model: "dall-e-3".into(),
                size: Some("1024x1024".into()),
            }),
            ..Default::default()
        };
        let v: serde_json::Value = serde_json::to_value(&cfg).unwrap();
        assert_eq!(v["imageApi"]["model"], "dall-e-3");
        assert_eq!(v["imageApi"]["baseUrl"], "https://api.x.com/v1");
        let back: AppConfig = serde_json::from_value(v).unwrap();
        assert_eq!(back.image_api.unwrap().api_key, "sk-img");
    }

    /* ----- v2.7：备份管理 / 提醒配置 ----- */

    /// v2.10：写作模型预设的回落语义（与 editor 同构）
    #[test]
    fn test_resolve_drafter_falls_back_to_main() {
        let main = LlmConfig {
            provider: "deepseek".into(),
            base_url: "https://api.deepseek.com/v1".into(),
            api_key: "sk-main".into(),
            model: "deepseek-chat".into(),
            ..Default::default()
        };
        // 无预设 → 主模型
        assert_eq!(main.resolve_drafter().model, "deepseek-chat");
        // 预设只填 model → baseUrl/apiKey 回填主模型
        let with_drafter = LlmConfig {
            drafter: Some(Box::new(LlmConfig { model: "deepseek-lite".into(), ..Default::default() })),
            ..main.clone()
        };
        let d = with_drafter.resolve_drafter();
        assert_eq!(d.model, "deepseek-lite");
        assert_eq!(d.base_url, main.base_url, "baseUrl 回填");
        assert_eq!(d.api_key, "sk-main", "apiKey 回填");
        // 预设全填 → 原样
        let full = LlmConfig {
            drafter: Some(Box::new(LlmConfig {
                model: "qwen-turbo".into(),
                base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
                api_key: "sk-qwen".into(),
                ..Default::default()
            })),
            ..main.clone()
        };
        let f = full.resolve_drafter();
        assert_eq!(f.model, "qwen-turbo");
        assert_eq!(f.api_key, "sk-qwen");
        // editor 不受 drafter 影响
        assert_eq!(full.resolve_editor().model, "deepseek-chat");
    }

    #[test]
    fn test_app_config_v27_backup_fields_zero_migration() {
        // 旧 config.json（无 v2.7 新键）→ serde default 补齐：清理 7 天、提醒开 7 天、从未备份
        let raw = r#"{"provider":"deepseek","baseUrl":"https://api.deepseek.com/v1","apiKey":"sk-main","model":"deepseek-chat"}"#;
        let cfg: AppConfig = serde_json::from_str(raw).unwrap();
        assert_eq!(cfg.snapshot_cleanup_days, Some(7), "清理缺省 7 天");
        assert!(cfg.last_archive_at.is_none(), "从未备份");
        assert!(cfg.archive_reminder_enabled, "提醒缺省开");
        assert_eq!(cfg.archive_reminder_days, 7, "提醒周期缺省 7 天");
        // v2.10：预算/自动归档/同步盘提示全部取默认（零迁移）
        assert_eq!(cfg.budget_monthly, 0.0, "预算默认不限");
        assert_eq!(cfg.budget_unit, "cny");
        assert!(!cfg.budget_block, "拦截默认关");
        assert_eq!(cfg.auto_archive_days, 7, "自动归档默认 7 天");
        assert_eq!(cfg.auto_archive_keep, 8);
        assert!(cfg.last_auto_archive_at.is_none());
        assert!(!cfg.sync_dir_hint_shown);
        assert!(cfg.llm.drafter.is_none(), "旧配置无写作模型预设");
        assert_eq!(cfg.llm.price_input, 0.0, "单价默认未知");
        // roundtrip：camelCase 顶层键
        let cfg = AppConfig {
            snapshot_cleanup_days: None,
            last_archive_at: Some("2026-12-01T00:00:00Z".into()),
            archive_reminder_enabled: false,
            archive_reminder_days: 30,
            ..Default::default()
        };
        let v: serde_json::Value = serde_json::to_value(&cfg).unwrap();
        assert_eq!(v["snapshotCleanupDays"], serde_json::Value::Null, "None = 永不清理");
        assert_eq!(v["lastArchiveAt"], "2026-12-01T00:00:00Z");
        assert_eq!(v["archiveReminderEnabled"], false);
        assert_eq!(v["archiveReminderDays"], 30);
        let back: AppConfig = serde_json::from_value(v).unwrap();
        assert!(back.snapshot_cleanup_days.is_none());
        assert_eq!(back.archive_reminder_days, 30);
        // BackupSettings 投影 roundtrip
        let bs = BackupSettings {
            last_archive_at: Some("2026-12-01T00:00:00Z".into()),
            snapshot_cleanup_days: Some(30),
            archive_reminder_enabled: true,
            archive_reminder_days: 7,
            auto_archive_days: 7,
            auto_archive_keep: 8,
            last_auto_archive_at: None,
        };
        let v: serde_json::Value = serde_json::to_value(&bs).unwrap();
        assert_eq!(v["snapshotCleanupDays"], 30);
        let back: BackupSettings = serde_json::from_value(v).unwrap();
        assert_eq!(back.snapshot_cleanup_days, Some(30));
        // WorldEntryConflict camelCase
        let c = WorldEntryConflict { exists: true, existing_title: "旧名".into(), name_matches: false };
        let v: serde_json::Value = serde_json::to_value(&c).unwrap();
        assert_eq!(v["existingTitle"], "旧名");
        assert_eq!(v["nameMatches"], false);
    }
}
