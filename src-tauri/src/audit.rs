//! 全书一致性审计（v2.2）：
//! - 按批次（每批 ≤8 章）读正文 + 故事宪法 + 设定卡摘要 + 人物状态表 + 伏笔登记表喂给 LLM
//! - prompt.rs audit_stage 组装；parse_llm_json 四级容错；单批失败降级跳过、不中断
//! - 批间合并去重（同 type + 同描述视为同一问题，章节号并集）
//! - 报告写入 story.audit；事件 audit://progress {batch, totalBatches}、audit://done {bookId, issueCount}
//! - audit_abort() 沿用 CancellationToken 模式，中断即终止不落盘

use std::path::Path;

use serde_json::json;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

use crate::llm::{self, UsageCtx};
use crate::prompt;
use crate::state::AppState;
use crate::storage;
use crate::types::{AuditIssue, AuditReport, Story, FS_DUE, FS_PLANTED};

/// 每批章节数上限
pub const BATCH_SIZE: usize = 5;
/// 单章正文截断长度（控制 prompt 预算）
const CHAPTER_TEXT_LIMIT: usize = 3000;

/// 批内章节引用（order = 全书序号，从 1 起）
#[derive(Debug, Clone)]
pub struct ChapterRef {
    pub order: u32,
    pub id: String,
    pub title: String,
}

/* ---------- 纯函数（可单测） ---------- */

/// 批次切分（每批 ≤ size 章；size 最小为 1）
pub fn build_batches(refs: &[ChapterRef], size: usize) -> Vec<Vec<ChapterRef>> {
    let size = size.max(1);
    refs.chunks(size).map(|c| c.to_vec()).collect()
}

/// 解析 LLM 输出的问题清单：兼容包装对象 {"issues":[...]} 与裸数组 [...]；
/// type 键缺失回落 kind；空描述条目丢弃；kind 缺省「设定矛盾」
pub fn parse_audit_issues(raw: &serde_json::Value) -> Vec<AuditIssue> {
    let empty = vec![];
    let list: Vec<&serde_json::Value> = match raw {
        serde_json::Value::Array(items) => items.iter().collect(),
        v => v["issues"].as_array().unwrap_or(&empty).iter().collect(),
    };
    list.iter()
        .filter_map(|it| {
            let description = it["description"].as_str()?.trim().to_string();
            if description.is_empty() {
                return None;
            }
            let kind = it["type"]
                .as_str()
                .or_else(|| it["kind"].as_str())
                .unwrap_or("设定矛盾")
                .trim()
                .to_string();
            let kind = if kind.is_empty() { "设定矛盾".to_string() } else { kind };
            Some(AuditIssue {
                id: uuid::Uuid::new_v4().to_string(),
                status: "pending".into(),
                chapter_refs: it["chapterRefs"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect())
                    .unwrap_or_default(),
                chapter_ids: vec![],
                kind,
                description,
                suggestion: it["suggestion"].as_str().unwrap_or("").trim().to_string(),
            })
        })
        .collect()
}

/// 批间合并去重：同 type + 同描述（trim 后相同）视为同一问题，chapterRefs 并集排序
pub fn dedup_issues(issues: Vec<AuditIssue>) -> Vec<AuditIssue> {
    let mut out: Vec<AuditIssue> = Vec::new();
    for issue in issues {
        let desc = issue.description.trim().to_string();
        match out.iter_mut().find(|e| e.kind == issue.kind && e.description.trim() == desc) {
            Some(hit) => {
                for r in &issue.chapter_refs {
                    if !hit.chapter_refs.contains(r) {
                        hit.chapter_refs.push(*r);
                    }
                }
                hit.chapter_refs.sort_unstable();
                if !hit.suggestion.is_empty() {
                    hit.suggestion = issue.suggestion;
                }
            }
            None => out.push(issue),
        }
    }
    out
}

/// 审计范围章节解析：whole = 全书；volume = 指定卷（order 保持全书序号）
pub fn scope_chapters(story: &Story, scope: &str, volume_idx: Option<usize>) -> Result<Vec<ChapterRef>, String> {
    match scope {
        "whole" => Ok(story
            .volumes
            .iter()
            .flat_map(|v| v.chapters.iter())
            .enumerate()
            .map(|(i, c)| ChapterRef { order: (i + 1) as u32, id: c.id.clone(), title: c.title.clone() })
            .collect()),
        "volume" => {
            let idx = volume_idx.unwrap_or(0);
            let vol = story
                .volumes
                .get(idx)
                .ok_or_else(|| format!("卷序号超出范围：{idx}（共 {} 卷）", story.volumes.len()))?;
            let base: usize = story.volumes.iter().take(idx).map(|v| v.chapters.len()).sum();
            Ok(vol
                .chapters
                .iter()
                .enumerate()
                .map(|(i, c)| ChapterRef { order: (base + i + 1) as u32, id: c.id.clone(), title: c.title.clone() })
                .collect())
        }
        other => Err(format!("未知审计范围：{other}")),
    }
}

/// 批次正文文本：第N章《标题》+ 截断正文（每章 CHAPTER_TEXT_LIMIT 字）
pub fn build_batch_text(data_dir: &Path, book_id: &str, batch: &[ChapterRef]) -> String {
    batch
        .iter()
        .map(|r| {
            let content = std::fs::read_to_string(storage::chapter_file(data_dir, book_id, &r.id)).unwrap_or_default();
            let text: String = content.chars().take(CHAPTER_TEXT_LIMIT).collect();
            format!("第{}章《{}》\n{}", r.order, r.title, text)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// 设定卡摘要（每行【类型·标题】字段1：值1；字段2：值2）
pub fn cards_summary(story: &Story) -> String {
    story
        .cards
        .iter()
        .map(|c| {
            let kind = match c.kind.as_str() {
                "character" => "人物",
                "world" => "世界观",
                "plot" => "剧情",
                other => other,
            };
            let fields = c
                .fields
                .iter()
                .map(|f| format!("{}：{}", f.label, f.value))
                .collect::<Vec<_>>()
                .join("；");
            format!("【{kind}·{}】{fields}", c.title)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 伏笔登记表（planted/due 清单）
pub fn foreshadow_list_text(story: &Story) -> String {
    story
        .foreshadows
        .iter()
        .filter(|f| f.status == FS_PLANTED || f.status == FS_DUE)
        .map(|f| {
            let due = f.due_chapter.map(|d| d.to_string()).unwrap_or_else(|| "未定".into());
            format!("《{}》（第{}章埋设，期望第{}章回收，状态{}）：{}", f.title, f.plant_chapter, due, f.status, f.desc)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/* ---------- Tauri 命令 ---------- */

#[tauri::command]
pub async fn run_book_audit(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    scope: String,
    volume_idx: Option<usize>,
) -> Result<AuditReport, String> {
    // 同一时刻只允许一次审计（v2.9.5：RAII 守卫，panic/早退都会释放槽）
        crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = crate::state::TokenGuard::acquire(&state.audit_token, "已有审计在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    run_audit_inner(&app, &state, &book_id, &scope, volume_idx, &token).await
}

#[tauri::command]
pub fn audit_abort(state: State<'_, AppState>) {
    // v2.9.5：只取消不 take，令牌由持有者的 guard 释放
    crate::state::TokenGuard::cancel_slot(&state.audit_token);
}

async fn run_audit_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    book_id: &str,
    scope: &str,
    volume_idx: Option<usize>,
    token: &CancellationToken,
) -> Result<AuditReport, String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let story = storage::load_story_from(&dir, book_id)?;
    let refs = scope_chapters(&story, scope, volume_idx)?;
    if refs.is_empty() {
        return Err("没有可审计的章节".into());
    }
    let batches = build_batches(&refs, BATCH_SIZE);
    let cards_text = cards_summary(&story);
    // v3.2：故事圣经/全书大纲/本卷大纲作为跨卷一致性基准
    let canon = crate::prompt::canon_text(&story, None);
    let characters_text = crate::characters::character_states_injection(&story.character_states);
    let foreshadow_text = foreshadow_list_text(&story);

    let mut issues: Vec<AuditIssue> = Vec::new();
    let mut succeeded: usize = 0;
    let mut parse_failed: usize = 0;
    let mut last_err: Option<String> = None;
    for (i, batch) in batches.iter().enumerate() {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        let _ = app.emit("audit://progress", json!({ "batch": i + 1, "totalBatches": batches.len() }));
        // v2.10：单批解析失败（多半截断）自动按章二分（5→2~3→1），而不是整批计 parse_failed。
        // 区间为 batch 内的章下标 [lo, hi)；call 返回 Some(issues) 即成功
        let n = batch.len();
        let results = llm::call_json_bisect(
            (0usize, n),
            2,
            |(lo, hi)| {
                // 把要用到的环境量先借成引用，再 move 进 async（避免 async move 整体搬走 story/config）
                let (dir, book_id, batch, story, canon, cards, chars, fores, config, token) =
                    (&dir, book_id, batch, &story, &canon, &cards_text, &characters_text, &foreshadow_text, &config, token);
                async move {
                    let sub: Vec<ChapterRef> = batch[lo..hi].to_vec();
                    let text = build_batch_text(dir, book_id, &sub);
                    let (system, user, max_tokens) =
                        prompt::audit_stage(&story.title, &story.constitution, canon, cards, chars, fores, &text);
                    let ctx = UsageCtx::new(dir, book_id, "audit", None);
                    match llm::call_model(config, &system, &user, max_tokens, Some(token), Some(&ctx)).await {
                        Ok(out) => prompt::parse_llm_json(&out).map(|v| parse_audit_issues(&v)),
                        Err(_) => None,
                    }
                }
            },
            |(lo, hi)| {
                let mid = lo + (hi - lo) / 2;
                ((lo, mid), (mid, hi))
            },
        )
        .await;
        for (_, v) in results {
            match v {
                Some(sub_issues) => {
                    succeeded += 1;
                    issues.extend(sub_issues);
                }
                None => {
                    parse_failed += 1;
                    last_err = Some(format!("第 {} 批输出无法解析（二分后仍失败）", i + 1));
                }
            }
        }
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
    }
    if succeeded == 0 {
        return Err(format!("所有批次调用失败：{}", last_err.unwrap_or_else(|| "未知错误".into())));
    }
    if parse_failed > 0 {
        // 部分批次拿不到可解析结果：报告仍返回，但把缺口透出去（前端可提示「仅审了 X/Y 批」）
        let _ = app.emit(
            "audit://warn",
            json!({ "parseFailed": parse_failed, "totalBatches": batches.len(), "lastError": last_err }),
        );
    }

    let report = AuditReport {
        run_at: chrono::Utc::now().to_rfc3339(),
        scope: scope.to_string(),
        issues: dedup_issues(issues),
    };
    // 重新加载最新 story（审计期间用户可能改动），写入报告并落盘（v2.3 R3：读-改-写持锁）
    let report = {
        let _g = storage::write_lock();
        let mut story = storage::load_story_from(&dir, book_id)?;
        story.audit = Some(report);
        storage::save_story_to(&dir, &mut story)?;
        story.audit.ok_or("审计报告写入失败")?
    };
    let issue_count = report.issues.len();
    let _ = app.emit("audit://done", json!({ "bookId": book_id, "issueCount": issue_count }));
    Ok(report)
}

/* ---------- 单元测试（纯函数，无网络） ---------- */

/// v4.2：问题状态流转（pending / ignored / resolved），供「问题 → 行动」闭环使用
#[tauri::command]
pub fn set_audit_issue_status(
    state: State<'_, AppState>,
    book_id: String,
    issue_id: String,
    status: String,
) -> Result<Story, String> {
    let next = status.trim();
    if !matches!(next, "pending" | "ignored" | "resolved") {
        return Err(format!("未知问题状态：{status}"));
    }
    let dir = state.data_dir();
    let _g = storage::write_lock();
    let mut story = storage::load_story_from(&dir, &book_id)?;
    let audit = story.audit.as_mut().ok_or("当前没有审计报告")?;
    let issue = audit
        .issues
        .iter_mut()
        .find(|i| i.id == issue_id)
        .ok_or("审计问题不存在或已被新报告替换")?;
    issue.status = next.to_string();
    storage::save_story_to(&dir, &mut story)?;
    Ok(story)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ChapterMeta, ForeshadowItem, SettingCard, Volume};
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nw-audit-test-{tag}-{}-{}",
                std::process::id(),
                Uuid::new_v4().simple()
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

    fn chapter(id: &str, title: &str) -> ChapterMeta {
        ChapterMeta { id: id.into(), title: title.into(), ..Default::default() }
    }

    fn story_with_chapters(ids: &[(&str, &str)]) -> Story {
        Story {
            id: "b".into(),
            title: "审计测试之书".into(),
            volumes: vec![Volume {
                id: "v1".into(),
                title: "卷".into(),
                chapters: ids.iter().map(|(id, t)| chapter(id, t)).collect(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn issue(kind: &str, desc: &str, refs: &[u32]) -> AuditIssue {
        AuditIssue {
            chapter_refs: refs.to_vec(),
            chapter_ids: vec![],
            kind: kind.into(),
            description: desc.into(),
            suggestion: "建议".into(),
            ..Default::default()
        }
    }

    /* ----- build_batches ----- */

    #[test]
    fn test_build_batches_chunks_by_size() {
        let refs: Vec<ChapterRef> = (1..=19)
            .map(|i| ChapterRef { order: i, id: format!("c{i}"), title: format!("章{i}") })
            .collect();
        let batches = build_batches(&refs, BATCH_SIZE);
        assert_eq!(batches.len(), 4, "19 章 / 每批 5 → 4 批（5+5+5+4）");
        assert_eq!(batches[0].len(), 5);
        assert_eq!(batches[1].len(), 5);
        assert_eq!(batches[2].len(), 5);
        assert_eq!(batches[3].len(), 4);
        assert_eq!(batches[3][0].order, 16);
        // 空列表 → 空批次
        assert!(build_batches(&[], BATCH_SIZE).is_empty());
        // size=0 防御：不得死循环/除零
        let single = build_batches(&refs[..1], 0);
        assert_eq!(single.len(), 1);
    }

    /* ----- parse_audit_issues ----- */

    #[test]
    fn test_parse_audit_issues_full_and_fallbacks() {
        let raw: serde_json::Value = serde_json::from_str(
            r#"{"issues":[
                {"chapterRefs":[1,3],"type":"人设","description":"主角前后性格不一","suggestion":"统一冷峻"},
                {"type":"时间线","description":"第2章日期早于第1章"},
                {"chapterRefs":["x"],"description":"refs 非数字"},
                {"description":"  "},
                {"type":"","description":"空 type 落默认"},
                {"chapterRefs":[2],"kind":"文风","description":"kind 键兼容"}
            ]}"#,
        )
        .unwrap();
        let issues = parse_audit_issues(&raw);
        assert_eq!(issues.len(), 5, "空描述应被过滤");
        assert_eq!(issues[0].kind, "人设");
        assert_eq!(issues[0].chapter_refs, vec![1, 3]);
        assert_eq!(issues[1].kind, "时间线");
        assert!(issues[1].chapter_refs.is_empty(), "缺 refs 允许为空");
        assert_eq!(issues[1].suggestion, "");
        assert_eq!(issues[2].kind, "设定矛盾", "非法 refs 不致命，type 缺省");
        assert_eq!(issues[3].kind, "设定矛盾", "空 type 落默认");
        assert_eq!(issues[4].kind, "文风", "kind 键兼容");
    }

    #[test]
    fn test_parse_audit_issues_bare_array_and_garbage() {
        let raw: serde_json::Value =
            serde_json::from_str(r#"[{"chapterRefs":[1],"type":"伏笔","description":"钥匙没回收"}]"#).unwrap();
        let issues = parse_audit_issues(&raw);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, "伏笔");
        // 无 issues 键 / 完全无关 JSON → 空
        let raw2: serde_json::Value = serde_json::from_str(r#"{"beats":["起"]}"#).unwrap();
        assert!(parse_audit_issues(&raw2).is_empty());
        assert!(parse_audit_issues(&serde_json::Value::Null).is_empty());
    }

    /* ----- dedup_issues ----- */

    #[test]
    fn test_dedup_issues_merges_same_kind_desc_and_unions_refs() {
        let merged = dedup_issues(vec![
            issue("人设", "主角前后性格不一", &[1, 2]),
            issue("时间线", "日期对不上", &[3]),
            issue("人设", "主角前后性格不一 ", &[2, 5]), // trim 后同描述 → 合并
            issue("文风", "主角前后性格不一", &[4]),      // type 不同 → 不合并
        ]);
        assert_eq!(merged.len(), 3);
        let first = &merged[0];
        assert_eq!(first.kind, "人设");
        assert_eq!(first.chapter_refs, vec![1, 2, 5], "章节号应并集去重排序");
        assert_eq!(merged[1].kind, "时间线");
        assert_eq!(merged[2].kind, "文风");
    }

    #[test]
    fn test_dedup_issues_keeps_order_and_allows_empty_refs() {
        let merged = dedup_issues(vec![
            issue("伏笔", "钥匙没回收", &[]),
            issue("伏笔", "钥匙没回收", &[7]),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].chapter_refs, vec![7]);
    }

    /* ----- scope_chapters ----- */

    #[test]
    fn test_scope_chapters_whole_volume_and_errors() {
        let mut story = story_with_chapters(&[("c1", "一"), ("c2", "二")]);
        story.volumes.push(Volume {
            id: "v2".into(),
            title: "卷二".into(),
            chapters: vec![chapter("c3", "三"), chapter("c4", "四")],
            ..Default::default()
        });
        // whole：跨卷连续序号
        let whole = scope_chapters(&story, "whole", None).unwrap();
        assert_eq!(whole.len(), 4);
        assert_eq!(whole[2].order, 3);
        assert_eq!(whole[2].id, "c3");
        // volume：卷内章节保持全书序号
        let vol = scope_chapters(&story, "volume", Some(1)).unwrap();
        assert_eq!(vol.len(), 2);
        assert_eq!(vol[0].order, 3);
        assert_eq!(vol[1].order, 4);
        // volume 缺省第 0 卷
        assert_eq!(scope_chapters(&story, "volume", None).unwrap()[0].id, "c1");
        // 卷越界 / 未知 scope
        assert!(scope_chapters(&story, "volume", Some(9)).is_err());
        assert!(scope_chapters(&story, "chapter", None).is_err());
    }

    /* ----- build_batch_text ----- */

    #[test]
    fn test_build_batch_text_reads_and_truncates() {
        let tmp = TempDir::new("batch");
        let book = "bk";
        fs::create_dir_all(storage::books_dir(tmp.path()).join(book).join("chapters")).unwrap();
        let mut story = story_with_chapters(&[("c1", "开端"), ("c2", "发展")]);
        story.volumes[0].chapters.push(chapter("c3", "缺失章"));
        let refs = scope_chapters(&story, "whole", None).unwrap();
        fs::write(storage::chapter_file(tmp.path(), book, "c1"), "第一章正文").unwrap();
        fs::write(storage::chapter_file(tmp.path(), book, "c2"), "第".repeat(4000)).unwrap();
        let text = build_batch_text(tmp.path(), book, &refs);
        assert!(text.contains("第1章《开端》\n第一章正文"), "实际：{text}");
        let body2 = text.split("第2章《发展》\n").nth(1).unwrap();
        let c2_part = body2.split("\n\n").next().unwrap();
        assert_eq!(c2_part.chars().count(), 3000, "单章正文应截断到 3000 字");
        // 缺失文件降级为空正文，不报错
        assert!(text.contains("第3章《缺失章》\n"));
    }

    /* ----- cards_summary / foreshadow_list_text ----- */

    #[test]
    fn test_cards_summary_and_foreshadow_list() {
        let mut story = story_with_chapters(&[("c1", "一")]);
        story.cards.push(SettingCard {
            kind: "character".into(),
            title: "林惊尘".into(),
            fields: vec![crate::types::CardField { label: "身份".into(), value: "主角".into() }],
            ..Default::default()
        });
        story.cards.push(SettingCard { kind: "misc".into(), title: "杂项".into(), ..Default::default() });
        let cards = cards_summary(&story);
        assert!(cards.contains("【人物·林惊尘】身份：主角"));
        assert!(cards.contains("【misc·杂项】"), "未知类型原样输出");

        story.foreshadows.push(ForeshadowItem {
            id: "f1".into(),
            title: "生锈的钥匙".into(),
            desc: "阁楼发现".into(),
            keywords: vec![],
            plant_chapter: 1,
            status: FS_PLANTED.into(),
            due_chapter: Some(11),
            resolved_chapter: None,
            auto: false,
            ..Default::default()
        });
        story.foreshadows.push(ForeshadowItem {
            id: "f2".into(),
            title: "无期伏笔".into(),
            desc: "d".into(),
            keywords: vec![],
            plant_chapter: 2,
            status: crate::types::FS_PENDING.into(),
            due_chapter: None,
            resolved_chapter: None,
            auto: false,
            ..Default::default()
        });
        story.foreshadows.push(ForeshadowItem {
            id: "f3".into(),
            title: "已回收".into(),
            desc: "d".into(),
            keywords: vec![],
            plant_chapter: 1,
            status: crate::types::FS_RESOLVED.into(),
            due_chapter: Some(3),
            resolved_chapter: Some(5),
            auto: false,
            ..Default::default()
        });
        let list = foreshadow_list_text(&story);
        assert!(list.contains("生锈的钥匙") && list.contains("planted"), "planted 应在清单：{list}");
        assert!(!list.contains("无期伏笔"), "pending 不入清单");
        assert!(!list.contains("已回收"), "resolved 不入清单");
    }

    /* ----- story.json 向前兼容（audit 字段 serde default） ----- */

    #[test]
    fn test_story_without_audit_field_loads_fine() {
        let raw = r#"{"id":"x","title":"t","createdAt":"","updatedAt":"","volumes":[],"constitution":"","cards":[],"seed":null,"outline":[],"knowledge":[]}"#;
        let story: Story = serde_json::from_str(raw).unwrap();
        assert!(story.audit.is_none(), "旧 story.json 缺 audit 键应补 None");
        // 带报告的 JSON 也能读回
        let raw2 = r#"{"id":"x","audit":{"runAt":"2026-01-01T00:00:00Z","scope":"whole","issues":[{"chapterRefs":[1],"type":"人设","description":"d","suggestion":"s"}]}}"#;
        let story2: Story = serde_json::from_str(raw2).unwrap();
        let report = story2.audit.unwrap();
        assert_eq!(report.issues[0].kind, "人设");
    }

    /* ----- v2.2 边界补充（QA 第 1 轮） ----- */

    #[test]
    fn test_build_batches_single_batch_when_at_or_under_batch_size() {
        for n in [1usize, 4, BATCH_SIZE] {
            let refs: Vec<ChapterRef> = (1..=n)
                .map(|i| ChapterRef { order: i as u32, id: format!("c{i}"), title: String::new() })
                .collect();
            let batches = build_batches(&refs, BATCH_SIZE);
            assert_eq!(batches.len(), 1, "{n} 章（≤{BATCH_SIZE}）应只切 1 批");
            assert_eq!(batches[0].len(), n);
        }
        // 超过一批上限 → 切两批（v2.9.2 批大小 8 → 5）
        let refs: Vec<ChapterRef> = (1..=BATCH_SIZE + 1)
            .map(|i| ChapterRef { order: i as u32, id: format!("c{i}"), title: String::new() })
            .collect();
        assert_eq!(build_batches(&refs, BATCH_SIZE).len(), 2);
    }

    #[test]
    fn test_scope_chapters_volume_order_maps_to_whole_book_index() {
        let mut story = Story { id: "b".into(), ..Default::default() };
        story.volumes = vec![
            Volume { id: "v1".into(), title: "一".into(), chapters: vec![chapter("a1", ""), chapter("a2", "")], outline: String::new() },
            Volume { id: "v2".into(), title: "二".into(), chapters: vec![], outline: String::new() },
            Volume { id: "v3".into(), title: "三".into(), chapters: vec![chapter("c1", ""), chapter("c2", ""), chapter("c3", "")], outline: String::new() },
        ];
        // 卷三从全书第 3 章开始（空卷不占序号，base 为前面各卷章数之和）
        let vol3 = scope_chapters(&story, "volume", Some(2)).unwrap();
        assert_eq!(vol3.len(), 3);
        assert_eq!(vol3[0].order, 3);
        assert_eq!(vol3[0].id, "c1");
        assert_eq!(vol3[2].order, 5);
        // 卷 id 映射正确（build_batch_text 按 id 读正文）
        let vol1 = scope_chapters(&story, "volume", Some(0)).unwrap();
        assert_eq!(vol1.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["a1", "a2"]);
        // 空卷 → 空列表（上游 refs.is_empty() 会拒绝审计）
        assert!(scope_chapters(&story, "volume", Some(1)).unwrap().is_empty());
    }

    #[test]
    fn test_dedup_same_type_different_desc_not_merged_and_refs_sorted() {
        let merged = dedup_issues(vec![
            issue("人设", "配角性格突变", &[5]),
            issue("人设", "主角性格突变", &[2]),
            issue("人设", "配角性格突变", &[1, 5]), // 同 type 同描述 → 并集
            issue("人设", "主角性格突变", &[9, 2]),
        ]);
        assert_eq!(merged.len(), 2, "同 type 不同描述不合并");
        let by_desc = |d: &str| merged.iter().find(|i| i.description == d).unwrap();
        assert_eq!(by_desc("配角性格突变").chapter_refs, vec![1, 5], "并集应升序去重");
        assert_eq!(by_desc("主角性格突变").chapter_refs, vec![2, 9]);
    }

    #[test]
    fn test_story_audit_null_roundtrip_is_none() {
        // v2.2 书籍在 audit=None 时落盘形态为 "audit": null，读回应为 None
        let raw = r#"{"id":"x","title":"t","createdAt":"","updatedAt":"","volumes":[],"constitution":"","cards":[],"seed":null,"outline":[],"knowledge":[],"audit":null}"#;
        let story: Story = serde_json::from_str(raw).unwrap();
        assert!(story.audit.is_none(), "显式 audit:null 读回应为 None");
        // None 报告序列化输出 audit: null，roundtrip 后仍 None（读旧稿不受污染）
        let s = Story { id: "x".into(), ..Default::default() };
        let json = serde_json::to_string(&s).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(v.get("audit").map(|a| a.is_null()).unwrap_or(false), "audit=None 应序列化为 null：{json}");
        let back: Story = serde_json::from_str(&json).unwrap();
        assert!(back.audit.is_none());
    }
}
