//! LLM 通路：OpenAI 兼容协议
//! - 配置存储（data/config.json）
//! - SSE 流式（手动解析 data: 行）+ CancellationToken 可中断
//! - 非流式一次性调用（流水线/结构化生成共用）
//! - 用量记录（v2.2）：每次调用结束后写入 novels/<书>/usage.json，
//!   优先解析 provider usage 字段（流式 stream_options.include_usage 末尾 chunk），
//!   拿不到按「prompt 字符数/3 + completion 字符数/2」中文粗估并标注 estimated
//! 事件：llm://delta {requestId, delta}、llm://done {requestId, error}

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

use crate::prompt;
use crate::state::AppState;
use crate::types::{
    AiRequest, AppConfig, BudgetOverview, GenRequest, GenResult, LlmConfig, RunResult, UsageChapterStat,
    UsageDayStat, UsageEntry, UsageFile, UsageStageStat, UsageSummary,
};

/* ---------- 配置文件 ---------- */

pub fn config_path(state: &AppState) -> std::path::PathBuf {
    state.data_dir().join("config.json")
}

/// 由任意数据目录构造 config.json 路径（供无 AppState 场景使用，如导入流程）。
pub fn config_path_from(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join("config.json")
}

/* ---------- v4.0.1（R-02）：API Key 加密（Windows DPAPI） ----------
 * 存储格式：`dpapi:<base64>`；旧明文原样兼容，下次保存自动迁移为密文。
 * 解密失败（如换机导入归档）回落空串，不 panic、不打印密钥。
 */

use base64::Engine as _;
const DPAPI_PREFIX: &str = "dpapi:";
/// v4.3：Android Keystore 密文前缀（AES-256-GCM）
const KEYSTORE_PREFIX: &str = "ks:";

#[cfg(windows)]
fn dpapi_protect(plain: &str) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let data = plain.as_bytes();
    let in_blob = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 {
        return Err("DPAPI 加密失败".into());
    }
    let out = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as *mut core::ffi::c_void);
    }
    Ok(out)
}

#[cfg(windows)]
fn dpapi_unprotect(blob: &[u8]) -> Result<String, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let in_blob = CRYPT_INTEGER_BLOB { cbData: blob.len() as u32, pbData: blob.as_ptr() as *mut u8 };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 {
        return Err("DPAPI 解密失败".into());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as *mut core::ffi::c_void);
    }
    String::from_utf8(bytes).map_err(|_| "DPAPI 解密结果非法 UTF-8".into())
}

/// 加密单个 API Key：空串/已加密原样返回。
/// Windows 用 DPAPI；Android 用系统 Keystore；其他平台保持明文。
pub fn encrypt_secret(plain: &str) -> Result<String, String> {
    if plain.is_empty() || plain.starts_with(DPAPI_PREFIX) || plain.starts_with(KEYSTORE_PREFIX) {
        return Ok(plain.to_string());
    }
    #[cfg(windows)]
    {
        let blob = dpapi_protect(plain)?;
        Ok(format!("{DPAPI_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(blob)))
    }
    #[cfg(target_os = "android")]
    {
        // Keystore 不可用时降级为明文，绝不阻断配置保存
        match std::panic::catch_unwind(|| crate::keystore::encrypt(plain.as_bytes())) {
            Ok(Ok(blob)) => Ok(format!(
                "{KEYSTORE_PREFIX}{}",
                base64::engine::general_purpose::STANDARD.encode(blob)
            )),
            _ => Ok(plain.to_string()),
        }
    }
    #[cfg(all(not(windows), not(target_os = "android")))]
    {
        Ok(plain.to_string())
    }
}

/// 解密单个 API Key：非 dpapi/ks 前缀视为旧明文；解密失败回落空串。
pub fn decrypt_secret(stored: &str) -> String {
    if let Some(b64) = stored.strip_prefix(DPAPI_PREFIX) {
        #[cfg(windows)]
        {
            return match base64::engine::general_purpose::STANDARD.decode(b64) {
                Ok(blob) => dpapi_unprotect(&blob).unwrap_or_default(),
                Err(_) => String::new(),
            };
        }
        #[cfg(not(windows))]
        {
            let _ = b64;
            return String::new();
        }
    }
    #[cfg(target_os = "android")]
    if let Some(b64) = stored.strip_prefix(KEYSTORE_PREFIX) {
        let decoded = base64::engine::general_purpose::STANDARD.decode(b64).ok();
        let Some(blob) = decoded else {
            return String::new();
        };
        return match std::panic::catch_unwind(|| crate::keystore::decrypt(&blob)) {
            Ok(Ok(bytes)) => String::from_utf8(bytes).unwrap_or_default(),
            _ => String::new(),
        };
    }
    stored.to_string()
}

/// 对 config.json 的 apiKey 字段就地加/解密（主模型 / editor / drafter / imageApi）。
fn transform_config_keys(v: &mut Value, encrypt: bool) -> Result<(), String> {
    fn apply(slot: &mut Value, encrypt: bool) -> Result<(), String> {
        if let Some(s) = slot.as_str() {
            let out = if encrypt { encrypt_secret(s)? } else { decrypt_secret(s) };
            *slot = Value::String(out);
        }
        Ok(())
    }
    let Some(obj) = v.as_object_mut() else {
        return Ok(());
    };
    if let Some(x) = obj.get_mut("apiKey") {
        apply(x, encrypt)?;
    }
    if let Some(x) = obj.get_mut("imageApi").and_then(Value::as_object_mut).and_then(|o| o.get_mut("apiKey")) {
        apply(x, encrypt)?;
    }
    for k in ["editor", "drafter"] {
        if let Some(x) = obj.get_mut(k).and_then(Value::as_object_mut).and_then(|o| o.get_mut("apiKey")) {
            apply(x, encrypt)?;
        }
    }
    // v4.4.2：providerProfiles 下每个服务商的 apiKey 同样加密落盘
    if let Some(profiles) = obj.get_mut("providerProfiles").and_then(Value::as_object_mut) {
        for (_, entry) in profiles.iter_mut() {
            if let Some(x) = entry.as_object_mut().and_then(|o| o.get_mut("apiKey")) {
                apply(x, encrypt)?;
            }
        }
    }
    // v4.4：WebDAV 密码同样加密落盘
    if let Some(x) = obj
        .get_mut("webdav")
        .and_then(Value::as_object_mut)
        .and_then(|o| o.get_mut("password"))
    {
        apply(x, encrypt)?;
    }
    Ok(())
}

/// 读取并解密 config.json（损坏文件由 read_json_salvage 保留现场后回落 None）。
pub fn read_app_config_at(path: &std::path::Path) -> Option<AppConfig> {
    let mut v: Value = crate::storage::read_json_salvage(path)?;
    let _ = transform_config_keys(&mut v, false);
    serde_json::from_value(v).ok()
}

/// 序列化并加密写回 config.json（调用方必须已持 WRITE_LOCK；本函数不再加锁）。
pub fn write_app_config_at(path: &std::path::Path, config: &AppConfig) -> Result<(), String> {
    let mut v = serde_json::to_value(config).map_err(|e| format!("序列化失败：{e}"))?;
    transform_config_keys(&mut v, true)?;
    let json = serde_json::to_string_pretty(&v).map_err(|e| format!("序列化失败：{e}"))?;
    crate::storage::atomic_write(path, &json)
}

pub fn load_config_file(state: &AppState) -> Option<LlmConfig> {
    let raw = std::fs::read_to_string(config_path(state)).ok()?;
    // v4.0.1（R-02）：兼容 dpapi: 密文与旧明文
    let mut v: Value = serde_json::from_str(&raw).ok()?;
    let _ = transform_config_keys(&mut v, false);
    serde_json::from_value(v).ok()
}

pub fn save_config_file(state: &AppState, config: &LlmConfig) -> Result<(), String> {
    // v2.9.2：config.json 是 AppConfig（llm 展平 + dailyGoal/imageApi/lastArchiveAt/备份提醒）。
    // 直接写裸 LlmConfig 会把其它键全部抹掉（保存一次 API 配置 → 每日目标归零、封面 API 消失、
    // 备份提醒重新开始催）。改为只替换 llm 段，并在 WRITE_LOCK 内完成读-改-写。
    let mut cfg = load_app_config_file(state);
    cfg.llm = config.clone();
    save_app_config_file(state, &cfg)
}

/* ---------- v2.4 应用级配置（dailyGoal，与 LLM 配置共用 config.json） ---------- */

/// 读完整应用配置：config.json 现在是 AppConfig（llm 展平 + dailyGoal）。
/// 旧格式（裸 LlmConfig / 缺 dailyGoal）由 serde default 兼容；文件缺失返回默认值。
/// v2.9.8：**损坏文件先改名 `.corrupt-<ts>` 保留现场再回落**——此前解析失败当默认值，
/// 之后任意一次写回（设每日目标/刷新归档时间）会把 API Key、封面 API、每日目标全部抹掉
pub fn load_app_config_file(state: &AppState) -> AppConfig {
    read_app_config_at(&config_path(state)).unwrap_or_default()
}

/// 保存完整应用配置（读-改-写须在 WRITE_LOCK 内完成；apiKey 加密后落盘）
pub fn save_app_config_file(state: &AppState, config: &AppConfig) -> Result<(), String> {
    let _guard = crate::storage::write_lock();
    write_app_config_at(&config_path(state), config)
}

#[tauri::command]
pub fn get_daily_goal(state: State<'_, AppState>) -> Result<u32, String> {
    Ok(load_app_config_file(&state).daily_goal)
}

#[tauri::command]
pub fn set_daily_goal(state: State<'_, AppState>, goal: u32) -> Result<(), String> {
    let mut cfg = load_app_config_file(&state);
    cfg.daily_goal = goal;
    save_app_config_file(&state, &cfg)
}

#[tauri::command]
pub fn load_config(state: State<'_, AppState>) -> Result<Option<LlmConfig>, String> {
    Ok(load_config_file(&state))
}

#[tauri::command]
pub fn save_config(state: State<'_, AppState>, config: LlmConfig) -> Result<(), String> {
    save_config_file(&state, &config)
}

/// v4.4.2：拉取服务商的模型列表（OpenAI 兼容 GET /models），供设置页下拉选择
#[tauri::command]
pub async fn list_models(base_url: String, api_key: String) -> Result<Vec<String>, String> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("Base URL 为空".into());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| format!("HTTP 客户端创建失败：{e}"))?;
    let mut req = client.get(format!("{base}/models"));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("请求失败：{e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("读取响应失败：{e}"))?;
    if !status.is_success() {
        let snippet = text.chars().take(300).collect::<String>();
        return Err(format!("HTTP {}：{}", status.as_u16(), snippet));
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("解析模型列表失败：{e}"))?;
    let mut out: Vec<String> = v
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|id| id.as_str()).map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.dedup();
    if out.is_empty() {
        return Err("未返回任何模型，请检查地址与密钥".into());
    }
    Ok(out)
}

/* ---------- 用量记录（v2.2） ---------- */

/// usage.json 容量保护上限（超限丢最旧）
pub const USAGE_MAX_ENTRIES: usize = 5000;

/// 一次 LLM 调用的用量归账上下文（哪本书 / 哪个阶段 / 哪一章）
#[derive(Debug, Clone)]
pub struct UsageCtx {
    pub data_dir: PathBuf,
    pub book_id: String,
    pub stage: String,
    pub chapter_idx: Option<u32>,
    /// v4.7：显式指定记账文件（长书索引不落在 novels/ 下）；None 时按 data_dir + book_id 推导
    pub usage_file: Option<PathBuf>,
}

impl UsageCtx {
    pub fn new(data_dir: &Path, book_id: &str, stage: &str, chapter_idx: Option<u32>) -> Self {
        UsageCtx {
            data_dir: data_dir.to_path_buf(),
            book_id: book_id.to_string(),
            stage: stage.to_string(),
            chapter_idx,
            usage_file: None,
        }
    }

    /// v4.7：直接指定 usage.json 路径（用于不隶属于任何书籍的全局任务）
    pub fn at_file(file: PathBuf, stage: &str, chapter_idx: Option<u32>) -> Self {
        UsageCtx {
            data_dir: PathBuf::new(),
            book_id: String::new(),
            stage: stage.to_string(),
            chapter_idx,
            usage_file: Some(file),
        }
    }
}

/// 中文粗估：prompt 字符数/3 + completion 字符数/2（分开返回各自估算值）
pub fn estimate_tokens(prompt_chars: usize, completion_chars: usize) -> (u64, u64) {
    ((prompt_chars as u64) / 3, (completion_chars as u64) / 2)
}

pub fn usage_path(data_dir: &Path, book_id: &str) -> PathBuf {
    data_dir.join("novels").join(book_id).join("usage.json")
}

/// 容量保护：超过上限丢最旧（保留最新 max 条）
pub fn cap_usage_entries(mut entries: Vec<UsageEntry>, max: usize) -> Vec<UsageEntry> {
    if entries.len() > max {
        let drop = entries.len() - max;
        entries.drain(..drop);
    }
    entries
}

/// 追加一条用量记录：原子写 usage.json；超容量丢最旧；失败静默（统计不能打断写作）。
/// v2.3（R3）：读-改-写序列持有全局写锁，修复流水线与编辑器并发记账的丢失更新。
#[allow(dead_code)] // v2.10 起生产路径走 record_usage_ex；保留供单测与外部调用方
pub fn record_usage(ctx: &UsageCtx, model: &str, prompt_tokens: u64, completion_tokens: u64, estimated: bool) {
    record_usage_ex(ctx, model, prompt_tokens, completion_tokens, estimated, None, None)
}

/// v2.9.2：带诊断信息的记账（max_tokens / finish_reason / 撞顶标记）——
/// 有了这三个字段，事后一眼能看出「这次是不是被截断」，不必再拿 completion 去猜阶段常量
pub fn record_usage_ex(
    ctx: &UsageCtx,
    model: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    estimated: bool,
    max_tokens: Option<u32>,
    finish_reason: Option<&str>,
) {
    // 零值守卫：0/0 用量（如 provider 未返回 usage 且无可估算依据）不写脏行，避免污染 usage.json 统计
    if prompt_tokens == 0 && completion_tokens == 0 {
        return;
    }
    let _g = crate::storage::write_lock();
    let file = ctx
        .usage_file
        .clone()
        .unwrap_or_else(|| usage_path(&ctx.data_dir, &ctx.book_id));
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut data: UsageFile = crate::storage::read_json_salvage(&file).unwrap_or_default();
    data.entries.push(UsageEntry {
        ts: Utc::now().to_rfc3339(),
        stage: ctx.stage.clone(),
        chapter_idx: ctx.chapter_idx,
        model: model.to_string(),
        prompt_tokens,
        completion_tokens,
        estimated,
        max_tokens,
        finish_reason: finish_reason.map(|s| s.to_string()),
        truncated: finish_reason == Some("length")
            || max_tokens
                .map(|m| m > 0 && completion_tokens * 100 >= m as u64 * 99)
                .unwrap_or(false),
    });
    data.entries = cap_usage_entries(data.entries, USAGE_MAX_ENTRIES);
    if let Ok(json) = serde_json::to_string(&data) {
        let _ = crate::storage::atomic_write(&file, &json);
    }
}

/// 用量汇总：总量、按 stage、按 chapterIdx、按天 + 最近 20 条明细（不做价格换算）
pub fn aggregate_usage(entries: &[UsageEntry]) -> UsageSummary {
    let mut summary = UsageSummary::default();
    for e in entries {
        summary.total_calls += 1;
        summary.total_prompt_tokens += e.prompt_tokens;
        summary.total_completion_tokens += e.completion_tokens;
        match summary.stages.iter_mut().find(|s| s.stage == e.stage) {
            Some(s) => {
                s.calls += 1;
                s.prompt_tokens += e.prompt_tokens;
                s.completion_tokens += e.completion_tokens;
            }
            None => summary.stages.push(UsageStageStat {
                stage: e.stage.clone(),
                calls: 1,
                prompt_tokens: e.prompt_tokens,
                completion_tokens: e.completion_tokens,
            }),
        }
        if let Some(idx) = e.chapter_idx {
            match summary.chapters.iter_mut().find(|c| c.chapter_idx == idx) {
                Some(c) => {
                    c.prompt_tokens += e.prompt_tokens;
                    c.completion_tokens += e.completion_tokens;
                }
                None => summary.chapters.push(UsageChapterStat {
                    chapter_idx: idx,
                    prompt_tokens: e.prompt_tokens,
                    completion_tokens: e.completion_tokens,
                }),
            }
        }
        let day = e.ts.get(..10).unwrap_or("").to_string();
        match summary.days.iter_mut().find(|d| d.day == day) {
            Some(d) => {
                d.prompt_tokens += e.prompt_tokens;
                d.completion_tokens += e.completion_tokens;
            }
            None => summary.days.push(UsageDayStat {
                day,
                prompt_tokens: e.prompt_tokens,
                completion_tokens: e.completion_tokens,
            }),
        }
    }
    summary.stages.sort_by(|a, b| b.calls.cmp(&a.calls).then(a.stage.cmp(&b.stage)));
    summary.chapters.sort_by_key(|c| c.chapter_idx);
    summary.days.sort_by(|a, b| a.day.cmp(&b.day));
    summary.recent = entries.iter().rev().take(20).cloned().collect();
    summary
}

#[tauri::command]
pub fn get_usage(state: State<'_, AppState>, book_id: String) -> Result<UsageSummary, String> {
    let file = usage_path(&state.data_dir(), &book_id);
    let data: UsageFile = crate::storage::read_json_salvage(&file).unwrap_or_default();
    Ok(aggregate_usage(&data.entries))
}

/* ---------- v2.10：预算 ---------- */

/// 本月（本地时区自然月）用量聚合：遍历 novels/*/usage.json（含 `_inspiration` 伪书槽）。
/// 纯函数部分 `aggregate_month` 便于单测；本函数只负责 IO
pub fn month_usage(data_dir: &Path, prices: (f64, f64)) -> (f64, u64, u64, u64) {
    let now = chrono::Local::now();
    let month_prefix = now.format("%Y-%m").to_string();
    let mut entries: Vec<UsageEntry> = Vec::new();
    if let Ok(rd) = fs::read_dir(data_dir.join("novels")) {
        for item in rd.filter_map(|e| e.ok()) {
            let p = item.path().join("usage.json");
            if let Some(f) = crate::storage::read_json_salvage::<UsageFile>(&p) {
                entries.extend(f.entries);
            }
        }
    }
    aggregate_month(&entries, &month_prefix, prices)
}

/// 纯函数：按 ts 前缀（RFC3339 以 UTC 开头，本地月用 RFC3339 的 +08:00 偏移不可靠——
/// 因此对每条 ts 解析为 DateTime<Local> 再比对月份）过滤并聚合 (cny, tokens, calls, truncated)
pub fn aggregate_month(entries: &[UsageEntry], month_label: &str, prices: (f64, f64)) -> (f64, u64, u64, u64) {
    let (pin, pout) = prices;
    let mut cny = 0.0;
    let (mut tokens, mut calls, mut truncated) = (0u64, 0u64, 0u64);
    for e in entries {
        // ts 形如 2026-12-06T15:48:06.05+00:00；解析失败按 UTC 日期前 7 位兜底
        let local_month = chrono::DateTime::parse_from_rfc3339(&e.ts)
            .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m").to_string())
            .unwrap_or_else(|_| e.ts.chars().take(7).collect());
        if local_month != month_label {
            continue;
        }
        tokens += e.prompt_tokens + e.completion_tokens;
        calls += 1;
        if e.truncated {
            truncated += 1;
        }
        cny += (e.prompt_tokens as f64 * pin + e.completion_tokens as f64 * pout) / 1_000_000.0;
    }
    (cny, tokens, calls, truncated)
}

/// 预算总览（纯计算）：单价为 0 时即便配置 cny 也回落 token 口径
pub fn compute_budget_overview(cfg: &AppConfig, used_cny: f64, used_tokens: u64, calls: u64, truncated: u64) -> BudgetOverview {
    let prices_known = cfg.llm.price_input > 0.0 || cfg.llm.price_output > 0.0;
    let unit = if cfg.budget_unit == "cny" && prices_known { "cny" } else { "token" };
    let budget = if cfg.budget_monthly <= 0.0 { 0.0 } else { cfg.budget_monthly };
    let used = if unit == "cny" { used_cny } else { used_tokens as f64 / 10_000.0 };
    let ratio = if budget > 0.0 { used / budget } else { 0.0 };
    BudgetOverview {
        used_cny,
        used_tokens,
        calls,
        truncated,
        budget,
        unit: unit.to_string(),
        ratio,
        block_enabled: cfg.budget_block,
        blocked: cfg.budget_block && budget > 0.0 && ratio >= 1.0,
        month_label: chrono::Local::now().format("%Y-%m").to_string(),
    }
}

/// v2.10：二分自愈通用件。`call(range)` 返回 Some(T) 即成功；None → 若深度未到上限则 `split(range)`
/// 得左右两半各自递归（先左后右保证顺序），到顶仍失败放弃该区间。
/// 返回 `Vec<(Range, Option<T>)>` 按区间顺序排列，失败区间为 None，由调用方决定降级语义
/// （audit 计 parse_failed / revision 跳过该章 / world 回落空条目）。
/// 深度上限默认 2（10→5→2）；模型持续返回坏 JSON 时最坏 1 批 7 次调用而非 38 次。
pub async fn call_json_bisect<R: Copy, T, F, Fut>(range: R, depth_max: u8, call: F, split: impl Fn(R) -> (R, R)) -> Vec<(R, Option<T>)>
where
    F: Fn(R) -> Fut,
    Fut: std::future::Future<Output = Option<T>> + Send,
{
    // 栈：右半先入栈、左半后入栈 → 左半先处理，输出保持区间顺序
    let mut pending: Vec<(R, u8)> = vec![(range, 0)];
    let mut out: Vec<(R, Option<T>)> = Vec::new();
    while let Some((r, d)) = pending.pop() {
        let v = call(r).await;
        if v.is_none() && d < depth_max {
            let (a, b) = split(r);
            pending.push((b, d + 1));
            pending.push((a, d + 1));
            continue; // 父区间不进结果，由子区间代替
        }
        out.push((r, v));
    }
    out
}
pub fn budget_guard(state: &AppState) -> Result<(), String> {
    let cfg = load_app_config_file(state);
    if !cfg.budget_block || cfg.budget_monthly <= 0.0 {
        return Ok(());
    }
    let (cny, tokens, _, _) = month_usage(&state.data_dir(), (cfg.llm.price_input, cfg.llm.price_output));
    let ov = compute_budget_overview(&cfg, cny, tokens, 0, 0);
    if ov.blocked {
        Err("本月预算已用完，可在设置页调整预算或关闭拦截".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn get_budget_overview(state: State<'_, AppState>) -> Result<BudgetOverview, String> {
    let cfg = load_app_config_file(&state);
    let (cny, tokens, calls, truncated) = month_usage(&state.data_dir(), (cfg.llm.price_input, cfg.llm.price_output));
    Ok(compute_budget_overview(&cfg, cny, tokens, calls, truncated))
}

#[tauri::command]
pub fn set_budget(state: State<'_, AppState>, budget: f64, unit: String, block: bool) -> Result<(), String> {
    let unit = if unit == "token" { "token" } else { "cny" };
    let mut cfg = load_app_config_file(&state);
    cfg.budget_monthly = budget.max(0.0);
    cfg.budget_unit = unit.to_string();
    cfg.budget_block = block;
    save_app_config_file(&state, &cfg)
}

/* ---------- 请求体 ---------- */

fn chat_body(config: &LlmConfig, messages: Vec<(String, String)>, stream: bool, temperature: f64, max_tokens: u32) -> Value {
    let mut body = json!({
        "model": config.model,
        "messages": messages.into_iter().map(|(role, content)| json!({"role": role, "content": content})).collect::<Vec<_>>(),
        "stream": stream,
        "temperature": temperature,
        "max_tokens": max_tokens
    });
    // v4.7.12：GLM-4.7/5.x 默认开启思考，reasoning_content 会吃光 max_tokens，
    // 正文 content 为空 → 上层只能看到「模型返回了空内容」。这里显式关闭思考。
    if glm_thinking_model(config) {
        body["thinking"] = json!({"type": "disabled"});
    }
    body
}

/// 智谱 GLM-4.7 / 5.x 系列支持 thinking 开关（4.5-air 等旧模型不加，避免 400）
fn glm_thinking_model(config: &LlmConfig) -> bool {
    if !config.base_url.contains("bigmodel.cn") {
        return false;
    }
    let m = config.model.to_ascii_lowercase();
    m.starts_with("glm-4.7") || m.starts_with("glm-5")
}

fn http_error(status: u16, detail: &str) -> String {
    format!("HTTP {status}：{}", &detail.chars().take(300).collect::<String>())
}

/* ---------- 非流式调用（流水线/一次性生成共用） ---------- */

/// 非流式调用结果（v2.9.2：把 finish_reason 透出，截断才可辨识）
#[derive(Debug, Clone, Default)]
pub struct LlmOut {
    pub text: String,
    pub finish_reason: Option<String>,
    pub completion_tokens: u64,
    pub max_tokens: u32,
}

impl LlmOut {
    /// 输出是否被 max_tokens 截断：provider 明确 finish_reason=length，
    /// 或 completion 撞到上限 99%（部分兼容端点不回 finish_reason，只能靠用量判断）
    pub fn truncated(&self) -> bool {
        self.finish_reason.as_deref() == Some("length")
            || (self.max_tokens > 0 && self.completion_tokens * 100 >= self.max_tokens as u64 * 99)
    }
}

/// 兼容包装：绝大多数调用方只要文本（截断由各阶段按需用 call_model_meta 判断）
pub async fn call_model(
    config: &LlmConfig,
    system: &str,
    user: &str,
    max_tokens: u32,
    token: Option<&CancellationToken>,
    usage: Option<&UsageCtx>,
) -> Result<String, String> {
    call_model_meta(config, system, user, max_tokens, token, usage).await.map(|o| o.text)
}

pub async fn call_model_meta(
    config: &LlmConfig,
    system: &str,
    user: &str,
    max_tokens: u32,
    token: Option<&CancellationToken>,
    usage: Option<&UsageCtx>,
) -> Result<LlmOut, String> {
    if let Some(t) = token {
        if t.is_cancelled() {
            return Err("STOPPED".into());
        }
    }
    let base = config.base_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("HTTP 客户端创建失败：{e}"))?;
    let body = chat_body(
        config,
        vec![("system".into(), system.into()), ("user".into(), user.into())],
        false,
        0.85,
        max_tokens,
    );
    let prompt_chars = system.chars().count() + user.chars().count();
    let req = client
        .post(format!("{base}/chat/completions"))
        .bearer_auth(&config.api_key)
        .json(&body);
    // v2.9.8：取消贯穿网络调用。此前只在发请求前查一次令牌，`send().await` 期间点"停止"
    // 要等整次 HTTP 返回（最长 180s）才释放令牌槽——而 2.9.5 的 abort 改为"不 take"后，
    // 这段时间内重开会报"已有任务在运行中"。现在 send / 读响应体都和 cancelled() 竞争
    macro_rules! wait_cancel {
        () => {
            async {
                match token {
                    Some(t) => t.cancelled().await,
                    None => std::future::pending::<()>().await,
                }
            }
        };
    }
    let res = tokio::select! {
        r = req.send() => r.map_err(|e| format!("请求失败：{e}"))?,
        _ = wait_cancel!() => return Err("STOPPED".into()),
    };
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let detail = res.text().await.unwrap_or_default();
        return Err(http_error(status, &detail));
    }
    let json: Value = tokio::select! {
        r = res.json::<Value>() => r.map_err(|e| format!("响应解析失败：{e}"))?,
        _ = wait_cancel!() => return Err("STOPPED".into()),
    };
    let text = json["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string();
    if text.trim().is_empty() {
        let reasoning = json["choices"][0]["message"]["reasoning_content"].as_str().unwrap_or("");
        if !reasoning.is_empty() {
            return Err("模型思考占满了输出额度，正文为空（可在设置中换用非思考模型）".into());
        }
        return Err("模型返回了空内容".into());
    }
    let finish_reason = json["choices"][0]["finish_reason"].as_str().map(|s| s.to_string());
    // 用量归账：优先 provider usage 字段，缺省按字符粗估；一并记下 max_tokens / finish_reason / 是否截断
    let mut completion_tokens = 0u64;
    if let Some(ctx) = usage {
        let (pt, ct, estimated) = match (
            json["usage"]["prompt_tokens"].as_u64(),
            json["usage"]["completion_tokens"].as_u64(),
        ) {
            (Some(p), Some(c)) => (p, c, false),
            _ => {
                let (p, c) = estimate_tokens(prompt_chars, text.chars().count());
                (p, c, true)
            }
        };
        completion_tokens = ct;
        record_usage_ex(ctx, &config.model, pt, ct, estimated, Some(max_tokens), finish_reason.as_deref());
    }
    Ok(LlmOut {
        text,
        finish_reason,
        completion_tokens,
        max_tokens,
    })
}

/// 一次性结构化生成（非流式，返回完整文本）
#[tauri::command]
pub async fn llm_generate(_state: State<'_, AppState>, req: GenRequest) -> Result<GenResult, String> {
    if let Err(e) = budget_guard(&_state) {
        return Ok(GenResult { ok: false, text: None, error: Some(e) });
    }
    let max_tokens = req.max_tokens.unwrap_or(2000); // v2.9.2：默认 1200 对"20 章大纲"必然截断
    match call_model(&req.config, &req.system, &req.user, max_tokens, None, None).await {
        Ok(text) => Ok(GenResult { ok: true, text: Some(text), error: None }),
        Err(e) => Ok(GenResult { ok: false, text: None, error: Some(e) }),
    }
}

/* ---------- SSE 流式 ---------- */

/// 手动解析 SSE：逐行找 data: 前缀，[DONE] 结束，增量 emit llm://delta；
/// 末尾 chunk 的 usage 字段（stream_options.include_usage）用于精确用量，
/// 拿不到时按「prompt 字符/3 + completion 字符/2」粗估并标注 estimated
/// 返回 Ok(Some(finish_reason)) / Ok(None)（provider 未回 finish_reason）；v2.10 起带返回值供 done 事件透出
async fn stream_llm(app: &AppHandle, mut req: AiRequest, token: &CancellationToken, data_dir: &Path) -> Result<Option<String>, String> {
    // v2.10：编辑器四模式走写作模型预设（留空回落主模型）
    req.config = req.config.resolve_drafter();
    let (messages, mut max_tokens, temperature) = prompt::build_mode_messages(&req);
    // v2.10（P1-4）：润色/扩写动态预算对模型输出上限取 min（上限低于 10000 的模型否则会 400）
    if let Some(cap) = req.config.max_output_tokens {
        if cap > 0 && max_tokens > cap {
            max_tokens = cap;
        }
    }
    let base = req.config.base_url.trim_end_matches('/');
    // v2.10（P1-3）：流式客户端加读超时——此前无超时，provider 半死连接会永久挂住
    let client = reqwest::Client::builder()
        .read_timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP 客户端创建失败：{e}"))?;
    let mut body = chat_body(&req.config, messages.clone(), true, temperature, max_tokens);
    // 请求末尾 usage chunk（OpenAI 兼容；不支持此字段的 provider 会忽略）
    body["stream_options"] = json!({ "include_usage": true });
    let prompt_chars: usize = messages.iter().map(|(_, c)| c.chars().count()).sum();
    let mut completion_chars: usize = 0;
    let mut usage_tokens: Option<(u64, u64)> = None;
    // v2.10（P1-3）：解析末帧 finish_reason，经 done 事件透出截断标记
    let mut finish_reason: Option<String> = None;
    let res = client
        .post(format!("{base}/chat/completions"))
        .bearer_auth(&req.config.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求失败：{e}"))?;
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let detail = res.text().await.unwrap_or_default();
        return Err(http_error(status, &detail));
    }

    use futures_util::StreamExt;
    let mut stream = res.bytes_stream();
    let mut buf = String::new();
    while let Some(item) = stream.next().await {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        let bytes = item.map_err(|e| format!("流中断：{e}"))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        // 按 \n 切分处理完整行
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let s = line.trim();
            if !s.starts_with("data:") {
                continue;
            }
            let payload = s[5..].trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            if let Ok(json) = serde_json::from_str::<Value>(payload) {
                if let Some(delta) = json["choices"][0]["delta"]["content"].as_str() {
                    if !delta.is_empty() {
                        completion_chars += delta.chars().count();
                        let _ = app.emit("llm://delta", json!({ "requestId": req.request_id, "delta": delta }));
                    }
                }
                // 末尾 usage chunk（choices 可能为空数组）
                if let (Some(p), Some(c)) = (
                    json["usage"]["prompt_tokens"].as_u64(),
                    json["usage"]["completion_tokens"].as_u64(),
                ) {
                    usage_tokens = Some((p, c));
                }
                if let Some(fr) = json["choices"][0]["finish_reason"].as_str() {
                    finish_reason = Some(fr.to_string());
                }
            }
            // 无法解析的行忽略（provider 心跳注释等）
        }
    }
    // 用量归账（仅成功的完整流；test 连通性探测不记账）
    if req.mode != "test" {
        if let Some(book_id) = &req.book_id {
            let stage = match req.mode.as_str() {
                "continue" => "write",
                m => m,
            };
            let ctx = UsageCtx::new(data_dir, book_id, stage, req.chapter_idx);
            let (pt, ct, estimated) = match usage_tokens {
                Some((p, c)) => (p, c, false),
                None => {
                    let (p, c) = estimate_tokens(prompt_chars, completion_chars);
                    (p, c, true)
                }
            };
            // v2.10：流式也走带诊断字段的记账（truncated 可统计"撞顶次数"）
            record_usage_ex(&ctx, &req.config.model, pt, ct, estimated, Some(max_tokens), finish_reason.as_deref());
        }
    }
    // v2.10：返回 finish_reason 给 llm_run，随 done 事件透出（前端据此提示"续写被截断，可再点一次"）
    Ok(finish_reason)
}

#[tauri::command]
pub async fn llm_run(app: AppHandle, state: State<'_, AppState>, req: AiRequest) -> Result<RunResult, String> {
    crate::llm::budget_guard(&state)?; // v2.10：预算拦截（流式入口）
    let token = CancellationToken::new();
    let request_id = req.request_id.clone();
    state.llm_tasks.lock().unwrap().insert(request_id.clone(), token.clone());

    let app2 = app.clone();
    let token2 = token.clone();
    let rid = request_id.clone();
    let data_dir = state.data_dir();
    tauri::async_runtime::spawn(async move {
        let result = stream_llm(&app2, req, &token2, &data_dir).await;
        let (error, finish_reason) = match result {
            Ok(fr) => (None, fr),
            Err(e) => (Some(e), None),
        };
        if token2.is_cancelled() {
            let _ = app2.emit("llm://done", json!({ "requestId": rid, "error": "STOPPED" }));
        } else {
            // v2.10：done 载荷带 finishReason（"length" = 输出被截断），协议向后兼容
            let _ = app2.emit("llm://done", json!({ "requestId": rid, "error": error, "finishReason": finish_reason }));
        }
        // 清理任务表
        let app_state = app2.state::<AppState>();
        app_state.llm_tasks.lock().unwrap().remove(&rid);
    });
    Ok(RunResult { ok: true, error: None })
}

#[tauri::command]
pub fn llm_abort(state: State<'_, AppState>, request_id: String) {
    if let Some(token) = state.llm_tasks.lock().unwrap().remove(&request_id) {
        token.cancel();
    }
}

/* ---------- 单元测试：用量估算 / 容量淘汰 / 汇总（纯函数，无网络） ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// v4.7.12：只对智谱 GLM-4.7/5.x 关闭思考，旧模型与第三方端点不加该字段
    #[test]
    fn test_glm_thinking_model_scope() {
        let mut c = LlmConfig::default();
        c.base_url = "https://open.bigmodel.cn/api/paas/v4".into();
        c.model = "glm-4.7-flash".into();
        assert!(glm_thinking_model(&c));
        c.model = "glm-5.3-flash".into();
        assert!(glm_thinking_model(&c));
        c.model = "glm-4-flash".into();
        assert!(!glm_thinking_model(&c));
        c.model = "glm-4.7-flash".into();
        c.base_url = "https://api.example.com/v1".into();
        assert!(!glm_thinking_model(&c));
    }

    /// v2.9.2：截断判定——finish_reason=length，或 completion 撞到上限 99%
    #[test]
    fn test_llm_out_truncated_detection() {
        let stopped = LlmOut {
            text: "正文".into(),
            finish_reason: Some("stop".into()),
            completion_tokens: 1200,
            max_tokens: 4000,
        };
        assert!(!stopped.truncated(), "正常结束不算截断");
        let length = LlmOut {
            finish_reason: Some("length".into()),
            completion_tokens: 2600,
            max_tokens: 4000,
            ..Default::default()
        };
        assert!(length.truncated(), "finish_reason=length 必须判截断");
        // 兼容端点不回 finish_reason 时靠用量兜底
        let at_cap = LlmOut {
            finish_reason: None,
            completion_tokens: 3960,
            max_tokens: 4000,
            ..Default::default()
        };
        assert!(at_cap.truncated(), "completion ≥ 上限 99% 判截断");
        let below_cap = LlmOut {
            finish_reason: None,
            completion_tokens: 2000,
            max_tokens: 4000,
            ..Default::default()
        };
        assert!(!below_cap.truncated());
        assert!(!LlmOut::default().truncated(), "max_tokens=0 不应误判");
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nw-llm-test-{tag}-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4().simple()
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// v4.0.1（R-02）：DPAPI 加解密往返 + 旧明文兼容
    #[cfg(windows)]
    #[test]
    fn test_api_key_dpapi_roundtrip_and_plaintext_compat() {
        let plain = "sk-test-abcd";
        let enc = encrypt_secret(plain).unwrap();
        assert!(enc.starts_with(DPAPI_PREFIX), "应带 dpapi: 前缀");
        assert!(!enc.contains(plain), "密文不应包含明文");
        assert_eq!(decrypt_secret(&enc), plain, "可解回明文");
        assert_eq!(decrypt_secret(plain), plain, "旧明文原样兼容");
        assert_eq!(encrypt_secret(&enc).unwrap(), enc, "已加密不重复加密");
        assert_eq!(encrypt_secret("").unwrap(), "", "空串保持空");
    }

    /// v4.0.1（R-02）：config.json 落盘时四个 apiKey 全部加密，读回自动解密
    #[cfg(windows)]
    #[test]
    fn test_app_config_encrypts_keys_on_disk() {
        let tmp = TempDir::new("cfg");
        let path = tmp.path().join("config.json");
        let mut cfg = AppConfig::default();
        cfg.llm.api_key = "sk-main-secret".into();
        cfg.llm.editor = Some(Box::new(LlmConfig { api_key: "sk-editor-secret".into(), ..Default::default() }));
        cfg.llm.drafter = Some(Box::new(LlmConfig { api_key: "sk-drafter-secret".into(), ..Default::default() }));
        cfg.image_api = Some(crate::types::ImageApiConfig { api_key: "sk-img-secret".into(), ..Default::default() });
        write_app_config_at(&path, &cfg).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        for k in ["sk-main-secret", "sk-editor-secret", "sk-drafter-secret", "sk-img-secret"] {
            assert!(!raw.contains(k), "磁盘不应出现明文 Key：{k}");
        }
        assert!(raw.contains(DPAPI_PREFIX), "应写入 DPAPI 密文");
        let back = read_app_config_at(&path).unwrap();
        assert_eq!(back.llm.api_key, "sk-main-secret");
        assert_eq!(back.llm.editor.unwrap().api_key, "sk-editor-secret");
        assert_eq!(back.llm.drafter.unwrap().api_key, "sk-drafter-secret");
        assert_eq!(back.image_api.unwrap().api_key, "sk-img-secret");
    }

    fn entry(stage: &str, chapter: Option<u32>, ts: &str, pt: u64, ct: u64) -> UsageEntry {
        UsageEntry {
            ts: ts.into(),
            stage: stage.into(),
            chapter_idx: chapter,
            model: "test-model".into(),
            prompt_tokens: pt,
            completion_tokens: ct,
            estimated: false,
            max_tokens: None,
            finish_reason: None,
            truncated: false,
        }
    }

    /* ----- estimate_tokens：中文粗估 ----- */

    #[test]
    fn test_estimate_tokens_cjk_ratio() {
        assert_eq!(estimate_tokens(300, 100), (100, 50), "prompt/3、completion/2");
        assert_eq!(estimate_tokens(0, 0), (0, 0), "空输入为零");
        assert_eq!(estimate_tokens(2, 1), (0, 0), "不足整除向下取整");
        assert_eq!(estimate_tokens(100_000, 40_000).0, 33_333);
    }

    /* ----- cap_usage_entries：容量保护丢最旧 ----- */

    #[test]
    fn test_cap_usage_entries_drops_oldest() {
        let entries: Vec<UsageEntry> =
            (0..10).map(|i| entry("plan", None, &format!("2026-01-0{i}T00:00:00Z"), 10, 5)).collect();
        let capped = cap_usage_entries(entries, 5);
        assert_eq!(capped.len(), 5);
        assert_eq!(capped[0].ts, "2026-01-05T00:00:00Z", "应保留最新的 5 条");
        assert_eq!(capped[4].ts, "2026-01-09T00:00:00Z");
        // 未超限不动
        let entries2: Vec<UsageEntry> =
            (0..5).map(|i| entry("plan", None, &format!("2026-01-0{i}T00:00:00Z"), 10, 5)).collect();
        let capped2 = cap_usage_entries(entries2, USAGE_MAX_ENTRIES);
        assert_eq!(capped2.len(), 5);
    }

    /* ----- record_usage + usage_path：落盘 roundtrip ----- */

    #[test]
    fn test_record_usage_writes_and_appends() {
        let tmp = TempDir::new("usage");
        let ctx = UsageCtx::new(tmp.path(), "bk-usage", "draft", Some(3));
        record_usage(&ctx, "m1", 100, 50, false);
        record_usage(&ctx, "m1", 200, 80, true);
        let data: UsageFile =
            serde_json::from_str(&fs::read_to_string(usage_path(tmp.path(), "bk-usage")).unwrap()).unwrap();
        assert_eq!(data.entries.len(), 2);
        assert_eq!(data.entries[0].stage, "draft");
        assert_eq!(data.entries[0].chapter_idx, Some(3));
        assert!(data.entries[1].estimated, "estimated 标记应保留");
        // camelCase 键
        let raw = fs::read_to_string(usage_path(tmp.path(), "bk-usage")).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert!(v["entries"][0].get("promptTokens").is_some());
        assert!(v["entries"][0].get("chapterIdx").is_some());
    }

    /* ----- aggregate_usage：总量 / 按 stage / 按章 / 按天 / recent ----- */

    #[test]
    fn test_aggregate_usage_totals_stages_chapters_days() {
        let entries = vec![
            entry("plan", Some(1), "2026-01-01T08:00:00Z", 100, 50),
            entry("plan", Some(2), "2026-01-01T09:00:00Z", 80, 40),
            entry("draft", Some(1), "2026-01-02T10:00:00Z", 500, 900),
            entry("write", Some(3), "2026-01-02T23:00:00Z", 200, 100),
        ];
        let s = aggregate_usage(&entries);
        assert_eq!(s.total_calls, 4);
        assert_eq!(s.total_prompt_tokens, 880);
        assert_eq!(s.total_completion_tokens, 1090);
        // 按 stage（calls 降序）
        assert_eq!(s.stages.len(), 3);
        assert_eq!(s.stages[0].stage, "plan");
        assert_eq!(s.stages[0].calls, 2);
        assert_eq!(s.stages[0].prompt_tokens, 180);
        // 按章（序号升序）
        assert_eq!(s.chapters.len(), 3);
        assert_eq!(s.chapters[0].chapter_idx, 1);
        assert_eq!(s.chapters[0].prompt_tokens, 600);
        assert_eq!(s.chapters[2].chapter_idx, 3);
        // 按天
        assert_eq!(s.days.len(), 2);
        assert_eq!(s.days[0].day, "2026-01-01");
        assert_eq!(s.days[0].prompt_tokens, 180);
        assert_eq!(s.days[1].day, "2026-01-02");
        assert_eq!(s.days[1].completion_tokens, 1000);
        // recent：最近 20 条，新→旧
        assert_eq!(s.recent.len(), 4);
        assert_eq!(s.recent[0].ts, "2026-01-02T23:00:00Z");
    }

    #[test]
    fn test_aggregate_usage_empty_and_no_chapter_idx() {
        let s = aggregate_usage(&[]);
        assert_eq!(s.total_calls, 0);
        assert!(s.stages.is_empty() && s.chapters.is_empty() && s.days.is_empty() && s.recent.is_empty());
        let s2 = aggregate_usage(&[entry("audit", None, "2026-03-05T00:00:00Z", 10, 10)]);
        assert!(s2.chapters.is_empty(), "无 chapterIdx 不应进按章汇总");
        assert_eq!(s2.days[0].day, "2026-03-05");
        assert_eq!(s2.stages[0].stage, "audit");
    }

    #[test]
    fn test_usage_ctx_stage_mapping() {
        let ctx = UsageCtx::new(Path::new("/tmp"), "bk", "write", Some(7));
        assert_eq!(ctx.stage, "write");
        assert_eq!(ctx.chapter_idx, Some(7));
        assert_eq!(ctx.book_id, "bk");
    }

    /* ----- v2.2 边界补充（QA 第 1 轮） ----- */

    #[test]
    fn test_record_usage_zero_tokens_writes_no_dirty_row() {
        // provider 返回 usage 为 0（如错误响应末尾 chunk）时不应写 0/0 脏行污染统计
        let tmp = TempDir::new("usagezero");
        let ctx = UsageCtx::new(tmp.path(), "bk-zero", "audit", None);
        record_usage(&ctx, "m", 0, 0, false);
        let data: UsageFile = fs::read_to_string(usage_path(tmp.path(), "bk-zero"))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        assert!(data.entries.is_empty(), "0/0 用量不应写脏行，实际 {} 条", data.entries.len());
    }

    #[test]
    fn test_record_usage_estimated_flag_roundtrip() {
        let tmp = TempDir::new("usageest");
        let ctx = UsageCtx::new(tmp.path(), "bk-est", "write", Some(1));
        record_usage(&ctx, "m", 10, 5, true);
        record_usage(&ctx, "m", 10, 5, false);
        let data: UsageFile =
            serde_json::from_str(&fs::read_to_string(usage_path(tmp.path(), "bk-est")).unwrap()).unwrap();
        assert_eq!(data.entries.len(), 2);
        assert!(data.entries[0].estimated, "粗估行应带 estimated=true");
        assert!(!data.entries[1].estimated, "精确行 estimated=false");
    }

    /* ----- v2.10：预算聚合 / 口径回落 / 拦截判定 ----- */

    /// 复用模块内既有 5 参 `entry`（truncated=false）；截断条目单独构造
    fn trunc_entry(ts: &str, pt: u64, ct: u64) -> UsageEntry {
        UsageEntry { truncated: true, ..entry("draft", None, ts, pt, ct) }
    }

    #[test]
    fn test_aggregate_month_filters_by_local_month_and_prices() {
        // 用本地时区构造本月/上月时间戳，避免 CI 时区差异
        let now = chrono::Local::now();
        let this_month = now.format("%Y-%m").to_string();
        let last_month = (now - chrono::Duration::days(40)).format("%Y-%m").to_string();
        let ts_this = now.to_rfc3339();
        let ts_last = (now - chrono::Duration::days(40)).to_rfc3339();
        let entries = vec![
            entry("draft", None, &ts_this, 1_000_000, 500_000),
            trunc_entry(&ts_this, 200_000, 100_000),
            entry("draft", None, &ts_last, 9_000_000, 9_000_000), // 上月不计
        ];
        // 单价：输入 2 元/百万、输出 8 元/百万
        let (cny, tokens, calls, truncated) = aggregate_month(&entries, &this_month, (2.0, 8.0));
        assert_eq!(tokens, 1_800_000);
        assert_eq!(calls, 2);
        assert_eq!(truncated, 1);
        assert!((cny - (1.2 * 2.0 + 0.6 * 8.0)).abs() < 1e-9, "费用 = Σ(prompt×in + completion×out)/1e6：{cny}");
        let (_, t2, c2, _) = aggregate_month(&entries, &last_month, (2.0, 8.0));
        assert_eq!((t2, c2), (18_000_000, 1));
    }

    #[test]
    fn test_budget_overview_unit_fallback_and_block() {
        let mut cfg = AppConfig::default();
        cfg.budget_monthly = 50.0;
        cfg.budget_unit = "cny".into();
        // 单价未知 → 即便配置 cny 也回落 token 口径（按"万 token"计）
        let ov = compute_budget_overview(&cfg, 0.0, 380_000, 10, 2);
        assert_eq!(ov.unit, "token");
        assert!((ov.ratio - 38.0 / 50.0).abs() < 1e-9, "38 万 token / 50：{}", ov.ratio);
        assert!(!ov.blocked, "未开拦截");
        // 单价已知 + 开拦截 + 达 100%
        cfg.llm.price_input = 2.0;
        cfg.llm.price_output = 8.0;
        cfg.budget_block = true;
        let ov2 = compute_budget_overview(&cfg, 60.0, 1_000, 1, 0);
        assert_eq!(ov2.unit, "cny");
        assert!(ov2.blocked, "60 / 50 ≥ 100% 且开拦截 → 拦");
        // 预算 0 = 不限
        cfg.budget_monthly = 0.0;
        let ov3 = compute_budget_overview(&cfg, 999.0, 1, 1, 0);
        assert!(!ov3.blocked);
        assert_eq!(ov3.ratio, 0.0);
    }

    /* ----- v2.10：二分器 ----- */

    /// 用 "偶数区间成功、奇数失败" 的假调用验证二分行为（区间用 usize 对 (lo,hi)）
    fn fake_call(fail_pred: impl Fn(usize, usize) -> bool + Copy) -> impl Fn((usize, usize)) -> std::future::Ready<Option<usize>> {
        move |(lo, hi)| {
            let ok = !fail_pred(lo, hi);
            std::future::ready(if ok { Some(hi - lo) } else { None })
        }
    }

    #[tokio::test]
    async fn test_call_json_bisect_all_success() {
        let r = call_json_bisect((0usize, 5usize), 2, |(lo, hi)| std::future::ready(Some(hi - lo)), |(lo, hi)| { let m = lo + (hi - lo) / 2; ((lo, m), (m, hi)) }).await;
        assert_eq!(r, vec![((0, 5), Some(5))], "一次成功不二分");
    }

    #[tokio::test]
    async fn test_call_json_bisect_splits_on_failure() {
        // 整体 (0,5) 失败 → 二分 (0,2) 成功、(2,5) 失败 → (2,5) 在第 1 层再二分：(2,3) 成功、(3,5) 成功（第 2 层到顶）
        let fail = |lo: usize, hi: usize| matches!((lo, hi), (0, 5) | (2, 5));
        let r = call_json_bisect((0usize, 5usize), 2, fake_call(fail), |(lo, hi)| { let m = lo + (hi - lo) / 2; ((lo, m), (m, hi)) }).await;
        let ranges: Vec<_> = r.iter().map(|(x, _)| *x).collect();
        assert_eq!(ranges, vec![(0, 2), (2, 3), (3, 5)], "父区间不出现、子区间按序：{ranges:?}");
        assert!(r.iter().all(|(_, v)| v.is_some()), "全部子区间成功");
    }

    #[tokio::test]
    async fn test_call_json_bisect_depth_cap_yields_none() {
        // 全部失败：深度 2 → 4 个叶子区间均为 None，调用次数 = 1+2+4 = 7（而非无限）
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c2 = calls.clone();
        let r = call_json_bisect((0usize, 4usize), 2, move |_| { c2.fetch_add(1, std::sync::atomic::Ordering::Relaxed); std::future::ready::<Option<usize>>(None) }, |(lo, hi)| { let m = lo + (hi - lo) / 2; ((lo, m), (m, hi)) }).await;
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 7, "深度上限 2 → 最多 7 次调用");
        assert_eq!(r.len(), 4);
        assert!(r.iter().all(|(_, v)| v.is_none()), "全部失败");
        let _ = lo_guard();
    }
    fn lo_guard() {}
}