//! 章级流水线状态机：
//! Idle → Plan(章纲+张力+伏笔债务注入) → Draft(初稿+记忆链) → Critique(毒舌编辑)
//! → Revise(≤N轮) → Finalize(落盘+钩子3版) → Summarize(摘要入链+记忆分层) → Idle
//! 每阶段可开关（story.pipeline），关闭则直连下一阶段；CancellationToken 全程可中断；
//! 每阶段产物先 emit pipeline://stage 再落盘。

use serde_json::json;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

use crate::foreshadow;
use crate::llm;
use crate::memory;
use crate::prompt;
use crate::state::AppState;
use crate::storage;
use crate::types::{
    ChapterMeta, CritiqueIssue, CritiqueReport, OutlineItem, PipelineResult, FS_PENDING,
};

const STAGE_PLAN: &str = "plan";
const STAGE_DRAFT: &str = "draft";
const STAGE_CRITIQUE: &str = "critique";
const STAGE_REVISE: &str = "revise";
const STAGE_FINALIZE: &str = "finalize";
const STAGE_FORESHADOW: &str = "foreshadow";
const STAGE_SUMMARIZE: &str = "summarize";
const STAGE_CHARACTERS: &str = "characters";
const STAGE_DONE: &str = "done";

/// v4.3：章节质量兜底——低于最低字数自动补写（目标 1500 字，最低可接受 1200 字）
const MIN_CHAPTER_WORDS: u64 = 1200;
const TARGET_CHAPTER_WORDS: u64 = 1500;

/// emit 阶段事件：pipeline://stage {bookId, itemId, stage, message, round, payload}
fn emit_stage(
    app: &AppHandle,
    book_id: &str,
    item_id: &str,
    stage: &str,
    message: &str,
    round: Option<u32>,
    payload: serde_json::Value,
) {
    let _ = app.emit(
        "pipeline://stage",
        json!({
            "bookId": book_id,
            "itemId": item_id,
            "stage": stage,
            "message": message,
            "round": round,
            "payload": payload
        }),
    );
}

#[tauri::command]
pub async fn run_pipeline(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    item_id: String,
) -> Result<PipelineResult, String> {
    // 同一时刻只允许一条流水线（v2.9.5：RAII 守卫，panic/早退都会释放槽）
    crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = match crate::state::TokenGuard::acquire(&state.pipeline_token, "已有流水线在运行中，请先停止或等待完成") {
        Ok(g) => g,
        Err(e) => {
            return Ok(PipelineResult {
                ok: false,
                error: Some(e),
                story: None,
            })
        }
    };
    let token = guard.token().clone();
    Ok(run_inner(&app, &state, &book_id, &item_id, &token).await)
}

#[tauri::command]
pub fn pipeline_abort(state: State<'_, AppState>) {
    // v2.9.5：只取消，不从槽里 take——令牌由持有者的 guard 释放，避免互斥被提前打破
    crate::state::TokenGuard::cancel_slot(&state.pipeline_token);
}

/// 中途取消检查：已取消则返回 STOPPED
fn check_abort(token: &CancellationToken) -> Result<(), PipelineResult> {
    if token.is_cancelled() {
        Err(PipelineResult { ok: false, error: Some("STOPPED".into()), story: None })
    } else {
        Ok(())
    }
}

async fn run_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    book_id: &str,
    item_id: &str,
    token: &CancellationToken,
) -> PipelineResult {
    let dir = state.data_dir();

    let inner = async {
        let config = llm::load_config_file(state)
            .filter(|c| !c.api_key.is_empty())
            .ok_or("未配置 API Key，请先到设置页配置")?;
        let editor_config = config.resolve_editor();
        let drafter_config = config.resolve_drafter(); // v2.10：初稿/摘要/伏笔/钩子用写作模型
        let mut story = storage::load_story_from(&dir, book_id)?;

        let item: OutlineItem = story
            .outline
            .iter()
            .find(|o| o.id == item_id)
            .cloned()
            .ok_or("大纲条目不存在")?;

        // 关联章节：已有则重写（先备份），没有则新建到第一卷
        let chapter_id = match &item.chapter_id {
            Some(id) => {
                let file = storage::chapter_file(&dir, book_id, id);
                if file.exists() {
                    let old = std::fs::read_to_string(&file).unwrap_or_default();
                    storage::backup_chapter_file(&dir, book_id, id, &old, true);
                }
                id.clone()
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                let volume = story.volumes.first_mut().ok_or("该书没有卷")?;
                volume.chapters.push(ChapterMeta {
                    id: id.clone(),
                    title: item.title.clone(),
                    word_count: 0,
                    updated_at: chrono::Utc::now().to_rfc3339(),
                    summary: None,
                    hook: None,
                    hooks: vec![],
                    tension_target: None,
                    draft: None,
                });
                storage::atomic_write(&storage::chapter_file(&dir, book_id, &id), "")?;
                id
            }
        };
        // 章纲回填 chapterId
        if let Some(o) = story.outline.iter_mut().find(|o| o.id == item_id) {
            o.chapter_id = Some(chapter_id.clone());
        }
        // 标题同步
        if let Some(c) = story
            .volumes
            .iter_mut()
            .flat_map(|v| v.chapters.iter_mut())
            .find(|c| c.id == chapter_id)
        {
            c.title = item.title.clone();
        }

        let order = foreshadow::chapter_order(&story, &chapter_id); // 从 1 起
        // 前情摘要链：本章之前的章节中，最近 3 章有摘要的
        let all_chapters: Vec<ChapterMeta> =
            story.volumes.iter().flat_map(|v| v.chapters.iter()).cloned().collect();
        // 全书进度与张力目标（节拍器：确定性计算）
        let total = all_chapters.len().max(1);
        let prev_strength = all_chapters
            .iter()
            .take(order.saturating_sub(1))
            .rev()
            .find_map(|c| c.tension_target)
            .unwrap_or(0.0);
        let beat_profile = story.tension.beat_profile.clone();
        let tension_target = item
            .tension_target
            .unwrap_or_else(|| prompt::expected_tension(order as f64 / total as f64, prev_strength, &beat_profile));

        let chain: Vec<&ChapterMeta> = all_chapters
            .iter()
            .enumerate()
            .filter(|(i, c)| i + 1 < order && c.summary.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false))
            .map(|(_, c)| c)
            .collect();
        let chain: Vec<&ChapterMeta> = chain.iter().rev().take(3).rev().copied().collect();
        let summaries = chain
            .iter()
            .map(|c| format!("《{}》：{}", c.title, c.summary.as_deref().unwrap_or("").trim()))
            .collect::<Vec<_>>()
            .join("\n");

        // 设定 + 知识注入：用章纲 + 摘要链做关键词匹配
        let match_text = [item.title.as_str(), item.summary.as_str(), summaries.as_str()].join("\n");
        let injection = crate::inject::build_injection(
            &story.constitution,
            &crate::inject::match_cards(&match_text, &story.cards),
            &crate::inject::match_knowledge(&match_text, &story.knowledge),
            2000,
        );
        // 分层记忆链
        let memory_text = memory::memory_chain(&story, &chapter_id);
        // 伏笔债务告警
        let debt = foreshadow::overdue_debt_text(&story, order as u32);
        let debt_was_due = story
            .foreshadows
            .iter()
            .any(|f| f.status == "due");
        // 人物状态注入（开关与自动提取共用 story.pipeline.updateCharacters）
        let characters_text = if story.pipeline.update_characters {
            crate::characters::character_states_injection(&story.character_states)
        } else {
            String::new()
        };
        // v2.4：挂载风格卡 → Draft 注入块（结构/文笔/样章）+ 钩子阶段注入文案
        let (style_block, style_hooks) = match story.style_card_id.as_deref() {
            Some(cid) => match crate::storage::load_stylecard_core(&dir, book_id, cid) {
                Some(card) => (
                    crate::prompt::stylecard_inject_block(&card),
                    card.hooks,
                ),
                None => (String::new(), String::new()),
            },
            None => (String::new(), String::new()),
        };
        let injection = if style_block.is_empty() {
            injection
        } else {
            format!("{injection}\n\n{style_block}")
        };
        // v2.6：共享世界观注入（拼接于本书设定/风格卡之后；同名本书覆盖）
        let world_block = crate::worlds::collect_shared_injection(&dir, &story);
        let injection = if world_block.is_empty() {
            injection
        } else {
            format!("{injection}\n\n{world_block}")
        };

        // v3.2：创作地图（故事圣经 + 全书大纲 + 本卷大纲），供 Critic 对照跨卷一致性
        let canon = crate::prompt::canon_text(&story, item.chapter_id.as_deref());

        /* ---------- Stage 1: Plan ---------- */
        let mut beats_text = String::new();
        let mut hook_type = item.hook_type.clone().or_else(|| story.hooks.hook_type.clone())
            .unwrap_or_else(|| "悬念反转".to_string());
        if story.pipeline.plan {
            check_abort(token)?;
            emit_stage(app, book_id, item_id, STAGE_PLAN, "规划章纲节拍…", None,
                json!({ "tensionTarget": tension_target, "debt": !debt.is_empty() }));
            let (system, user, max_tokens) = prompt::plan_stage(&story, &item, order - 1, &summaries, &injection, &debt, &characters_text, tension_target);
            let usage = llm::UsageCtx::new(&dir, book_id, STAGE_PLAN, Some(order as u32));
            let out = llm::call_model(&config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
            if let Some(v) = prompt::parse_llm_json(&out) {
                let beats: Vec<String> = v["beats"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|b| b.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                if !beats.is_empty() {
                    beats_text = beats.iter().enumerate().map(|(i, b)| format!("{}. {}", i + 1, b)).collect::<Vec<_>>().join("\n");
                }
                if let Some(h) = v["hookType"].as_str() {
                    if ["悬念反转", "危机", "谜团", "情绪爆点"].contains(&h) {
                        hook_type = h.to_string();
                    }
                }
            } else {
                // JSON 解析失败 → 降级：纯文本细纲
                beats_text = out.trim().chars().take(1200).collect();
            }
            emit_stage(app, book_id, item_id, STAGE_PLAN, "章纲已就绪", None,
                json!({ "beats": beats_text, "hookType": hook_type, "tensionTarget": tension_target }));
        }

        /* ---------- Stage 2: Draft ---------- */
        let mut content = String::new();
        if story.pipeline.draft {
            check_abort(token)?;
            emit_stage(app, book_id, item_id, STAGE_DRAFT, "撰写初稿…", None, json!({}));
            let (system, user, max_tokens) = prompt::draft_stage(
                &story, &item, order - 1, &beats_text, &summaries, &injection, &memory_text, tension_target,
            );
            let usage = llm::UsageCtx::new(&dir, book_id, STAGE_DRAFT, Some(order as u32));
            let mut out = llm::call_model_meta(&drafter_config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
            // v2.10：截断护栏升级为"续写拼接"——此前直接放大预算整篇重跑，一次截断等于白花一次的钱。
            // 现在先以已完成部分尾部为上文续写一次（去重叠拼接）；续写仍截断才走 2.9.2 的放大重跑兜底
            let mut draft_truncated = out.truncated();
            if draft_truncated {
                emit_stage(app, book_id, item_id, STAGE_DRAFT, "初稿达到长度上限，正在续写补齐…", None, json!({ "truncated": true }));
                let head_tail: String = out.text.chars().rev().take(3000).collect::<String>().chars().rev().collect();
                let (s2, u2, mt2) = prompt::draft_continue_stage(&story, &item, order - 1, &head_tail, &injection);
                let usage2 = llm::UsageCtx::new(&dir, book_id, "draft_continue", Some(order as u32));
                match llm::call_model_meta(&drafter_config, &s2, &u2, mt2, Some(token), Some(&usage2)).await {
                    Ok(cont) if !token.is_cancelled() => {
                        let merged = prompt::join_tail(&out.text, &cont.text);
                        // 续写成功且未再截断 → 采用拼接结果；再截断 → 标记并由下方放大重跑兜底
                        if cont.truncated() && merged.chars().count() < max_tokens as usize / 2 {
                            draft_truncated = true;
                        } else {
                            out.text = merged;
                            out.finish_reason = cont.finish_reason.clone();
                            draft_truncated = cont.truncated();
                        }
                    }
                    _ => {}
                }
                // 续写后仍截断：放大预算整篇重跑一次（2.9.2 兜底），取较长者
                if draft_truncated {
                    let retry_tokens = ((max_tokens as f64) * 1.6) as u32;
                    if let Ok(retry) = llm::call_model_meta(&drafter_config, &system, &user, retry_tokens, Some(token), Some(&usage)).await {
                        if retry.text.chars().count() >= out.text.chars().count() {
                            draft_truncated = retry.truncated();
                            out = retry;
                        }
                    }
                }
            }
            content = out.text;
            emit_stage(app, book_id, item_id, STAGE_DRAFT, "初稿完成",
                None, json!({
                    "length": content.chars().count(),
                    "truncated": draft_truncated,
                    "preview": content.chars().take(200).collect::<String>()
                }));
            if draft_truncated {
                emit_stage(app, book_id, item_id, STAGE_DRAFT,
                    "初稿可能不完整（输出达到上限被截断），建议本章重跑", None, json!({ "truncated": true }));
            }
        }
        if content.trim().is_empty() {
            return Err("初稿为空（可能已中断或模型返回空内容）".into());
        }
        // v4.3：字数兜底——模型有时不截断，但只写几百字就收尾。
        // 以已写内容为上文继续补写，最多两轮；补写失败不阻断本章，只保留现有内容并提示。
        let mut extend_round = 0u32;
        while crate::types::count_words(&content) < MIN_CHAPTER_WORDS && extend_round < 2 {
            check_abort(token)?;
            let words = crate::types::count_words(&content);
            extend_round += 1;
            emit_stage(app, book_id, item_id, STAGE_DRAFT,
                &format!("初稿偏短（约 {words} 字），正在补写（第 {extend_round} 轮）…"), None,
                json!({ "short": true, "words": words }));
            let tail: String = content.chars().rev().take(3000).collect::<String>().chars().rev().collect();
            let (s2, u2, mt2) = prompt::draft_extend_stage(
                &story, &item, order - 1, &tail, &injection, words, TARGET_CHAPTER_WORDS);
            let usage2 = llm::UsageCtx::new(&dir, book_id, "draft_extend", Some(order as u32));
            match llm::call_model_meta(&drafter_config, &s2, &u2, mt2, Some(token), Some(&usage2)).await {
                Ok(cont) if !token.is_cancelled() && !cont.text.trim().is_empty() => {
                    content = prompt::join_tail(&content, &cont.text);
                    let after = crate::types::count_words(&content);
                    emit_stage(app, book_id, item_id, STAGE_DRAFT,
                        &format!("已补写到约 {after} 字"), None,
                        json!({ "words": after, "added": after.saturating_sub(words) }));
                }
                _ => break,
            }
        }
        let final_draft_words = crate::types::count_words(&content);
        if final_draft_words < MIN_CHAPTER_WORDS {
            emit_stage(app, book_id, item_id, STAGE_DRAFT,
                &format!("本章字数仍偏少（约 {final_draft_words} 字），已保留现有内容，建议复查或重跑"), None,
                json!({ "short": true, "words": final_draft_words }));
        }
        // v2.3（N2）：记录修订前的 AI 初稿快照（写入章元数据 draft，供「对比初稿」差异视图）
        let draft_snapshot = content.clone();

        /* ---------- Stage 3: Critique ---------- */
        let mut report = CritiqueReport { issues: vec![], verdict: "pass".into() };
        if story.pipeline.critique {
            check_abort(token)?;
            emit_stage(app, book_id, item_id, STAGE_CRITIQUE, "毒舌编辑审稿中…", None, json!({}));
            let (system, user, max_tokens) = prompt::critique_stage(&injection, &summaries, &content, &canon);
            let usage = llm::UsageCtx::new(&dir, book_id, STAGE_CRITIQUE, Some(order as u32));
            let out = llm::call_model(&editor_config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
            match prompt::parse_llm_json(&out) {
                Some(v) => {
                    report.verdict = v["verdict"].as_str().unwrap_or("fix").to_string();
                    report.issues = v["issues"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|it| {
                                    let desc = it["desc"].as_str()?.trim().to_string();
                                    if desc.is_empty() {
                                        return None;
                                    }
                                    Some(CritiqueIssue {
                                        kind: it["kind"].as_str().unwrap_or("其他").to_string(),
                                        severity: it["severity"].as_str().unwrap_or("mid").to_string(),
                                        desc,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                }
                // v2.9.8：审稿输出解析失败（多半被截断）不能再当"pass"——那等于把"审不了"当成"没问题"，
                // 整轮修订被跳过。保留初稿并明确告知
                None => {
                    emit_stage(app, book_id, item_id, STAGE_CRITIQUE,
                        "毒舌编辑输出无法解析（可能被截断），本章跳过修订，保留初稿", None, json!({ "parseFailed": true }));
                }
            }
            emit_stage(app, book_id, item_id, STAGE_CRITIQUE,
                &format!("毒舌编辑提出 {} 个问题（verdict: {}）", report.issues.len(), report.verdict),
                None, json!({ "issues": report.issues, "verdict": report.verdict }));
        }

        /* ---------- Stage 4: Revise（≤ maxReviseRounds 轮） ---------- */
        if story.pipeline.revise && !report.issues.is_empty() && report.verdict != "pass" {
            let rounds = story.pipeline.max_revise_rounds.clamp(0, 5);
            for round in 1..=rounds {
                check_abort(token)?;
                emit_stage(app, book_id, item_id, STAGE_REVISE, &format!("第 {round}/{rounds} 轮修订…"),
                    Some(round), json!({ "issues": report.issues }));
                let (system, user, max_tokens) = prompt::revise_stage(&content, &report, round, &canon);
                let usage = llm::UsageCtx::new(&dir, book_id, STAGE_REVISE, Some(order as u32));
                let revised = llm::call_model_meta(&editor_config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
                // v2.9.2：修订稿被截断时不能覆盖原稿（半截修订会把整章越改越少），保留上一版并提示
                if revised.truncated() {
                    emit_stage(app, book_id, item_id, STAGE_REVISE,
                        &format!("第 {round} 轮修订输出被截断，已保留上一版正文"),
                        Some(round), json!({ "truncated": true, "keptLength": content.chars().count() }));
                    break;
                }
                content = revised.text;
                emit_stage(app, book_id, item_id, STAGE_REVISE, &format!("第 {round} 轮修订完成"),
                    Some(round), json!({ "length": content.chars().count() }));
                // 修订后再审一轮；pass 则提前结束
                if story.pipeline.critique {
                    check_abort(token)?;
                    let (system, user, max_tokens) = prompt::critique_stage(&injection, &summaries, &content, &canon);
                    let usage = llm::UsageCtx::new(&dir, book_id, STAGE_CRITIQUE, Some(order as u32));
                    let out = llm::call_model(&editor_config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
                    if let Some(v) = prompt::parse_llm_json(&out) {
                        report.verdict = v["verdict"].as_str().unwrap_or("pass").to_string();
                        report.issues = v["issues"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|it| {
                                        let desc = it["desc"].as_str()?.trim().to_string();
                                        (!desc.is_empty()).then(|| CritiqueIssue {
                                            kind: it["kind"].as_str().unwrap_or("其他").to_string(),
                                            severity: it["severity"].as_str().unwrap_or("mid").to_string(),
                                            desc,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if report.verdict == "pass" || report.issues.is_empty() {
                            break;
                        }
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
        }

        /* ---------- Stage 5: Finalize（落盘 + 钩子 3 版） ---------- */
        let mut hooks: Vec<String> = vec![];
        if story.hooks.enabled {
            check_abort(token)?;
            emit_stage(app, book_id, item_id, STAGE_FINALIZE, "设计章末钩子（3 版）…", None, json!({}));
            let (system, user, max_tokens) = prompt::hook_stage(&item, &hook_type, &content, &style_hooks);
            // 用量归账阶段名沿用流水线约定「hook」（STAGE_FINALIZE 是流水线内部状态名）
            let usage = llm::UsageCtx::new(&dir, book_id, "hook", Some(order as u32));
            if let Ok(out) = llm::call_model(&drafter_config, &system, &user, max_tokens, Some(token), Some(&usage)).await {
                if let Some(v) = prompt::parse_llm_json(&out) {
                    hooks = v["hooks"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|h| h.as_str().map(|s| s.trim().to_string()))
                                .filter(|s| !s.is_empty())
                                .take(3)
                                .collect()
                        })
                        .unwrap_or_default();
                }
            }
            if !hooks.is_empty() {
                content = format!("{}\n\n{}", content.trim_end(), hooks[0]);
            }
            emit_stage(app, book_id, item_id, STAGE_FINALIZE, "钩子已就绪（可挑选用哪一版）",
                None, json!({ "hooks": hooks, "chosen": hooks.first().cloned().unwrap_or_default() }));
        }

        // 正文落盘（保住成果）
        // v2.9.8：落盘前最后一次取消检查——关掉审稿/修订/钩子时，用户在初稿阶段点"停止"
        // 此前仍会用 AI 初稿覆盖旧正文；已取消则不落盘，旧正文原样保留
        check_abort(token)?;
        let file = storage::chapter_file(&dir, book_id, &chapter_id);
        storage::atomic_write(&file, &content)?;
        let word_count = crate::types::count_words(&content);
        // v2.3（R5）：重读磁盘最新 story，只写回流水线负责的章节元数据，
        // 防止开局旧快照覆盖用户在生成期间对其他章节/设定/伏笔的改动（读-改-写持锁）
        {
            let _g = storage::write_lock();
            let mut fresh = storage::load_story_from(&dir, book_id)?;
            // 章纲回填 chapterId（新建章场景 fresh 还没有该绑定）
            if let Some(o) = fresh.outline.iter_mut().find(|o| o.id == item_id) {
                o.chapter_id = Some(chapter_id.clone());
            }
            // 章元数据：已有则刷新；没有则补建（新建章尚未落盘 story.json 的兜底）
            match fresh
                .volumes
                .iter_mut()
                .flat_map(|v| v.chapters.iter_mut())
                .find(|c| c.id == chapter_id)
            {
                Some(c) => {
                    c.title = item.title.clone();
                    c.word_count = word_count;
                    c.updated_at = chrono::Utc::now().to_rfc3339();
                    c.hooks = hooks.clone();
                    c.hook = hooks.first().cloned();
                    c.tension_target = Some(tension_target);
                    c.draft = Some(draft_snapshot.clone());
                }
                None => {
                    let volume = fresh.volumes.first_mut().ok_or("该书没有卷")?;
                    volume.chapters.push(ChapterMeta {
                        id: chapter_id.clone(),
                        title: item.title.clone(),
                        word_count,
                        updated_at: chrono::Utc::now().to_rfc3339(),
                        summary: None,
                        hook: hooks.first().cloned(),
                        hooks: hooks.clone(),
                        tension_target: Some(tension_target),
                        draft: Some(draft_snapshot.clone()),
                    });
                }
            }
            storage::save_story_to(&dir, &mut fresh)?;
        }
        // Stage 6/7 不依赖开局快照；Stage 8 前重读最新 story（开关配置与状态表）

        /* ---------- Stage 6: 伏笔识别入账 ---------- */
        check_abort(token)?;
        emit_stage(app, book_id, item_id, STAGE_FORESHADOW, "扫描新伏笔…", None, json!({}));
        let (system, user, max_tokens) = prompt::foreshadow_recognize_stage(&item.title, &content);
        let usage = llm::UsageCtx::new(&dir, book_id, STAGE_FORESHADOW, Some(order as u32));
        if let Ok(out) = llm::call_model(&drafter_config, &system, &user, max_tokens, Some(token), Some(&usage)).await {
            if let Some(v) = prompt::parse_llm_json(&out) {
                let items = build_foreshadow_items(&v, order as u32);
                if !items.is_empty() {
                    let n = items.len();
                    // v2.3（R5）：重读最新 story 只追加流水线识别的伏笔（不覆盖用户改动）
                    {
                        let _g = storage::write_lock();
                        let mut fresh = storage::load_story_from(&dir, book_id)?;
                        fresh.foreshadows.extend(items);
                        foreshadow::mark_overdue(&mut fresh, order as u32);
                        storage::save_story_to(&dir, &mut fresh)?;
                    }
                    let _ = app.emit("foreshadow://updated", json!({ "bookId": book_id, "added": n }));
                    emit_stage(app, book_id, item_id, STAGE_FORESHADOW, &format!("登记 {n} 条新伏笔（待确认）"), None, json!({}));
                }
            }
        }

        /* ---------- Stage 7: Summarize（摘要入链 + 记忆分层） ---------- */
        check_abort(token)?;
        emit_stage(app, book_id, item_id, STAGE_SUMMARIZE, "生成剧情档案并更新记忆…", None, json!({}));
        let (system, user, max_tokens) = prompt::summary_stage(&item.title, &content);
        let usage = llm::UsageCtx::new(&dir, book_id, STAGE_SUMMARIZE, Some(order as u32));
        let summary_res = llm::call_model(&drafter_config, &system, &user, max_tokens, Some(token), Some(&usage)).await;
        // v4.3：摘要生成失败时用正文开篇兜底——宁可摘要粗糙，也不能让前情链断裂，
        // 否则后续章节会丢上下文、人物与剧情开始漂移
        let summary_text = match summary_res {
            Ok(s) if !s.trim().is_empty() => s.trim().to_string(),
            _ => {
                let excerpt: String = content.trim().chars().take(160).collect();
                if !excerpt.is_empty() {
                    emit_stage(app, book_id, item_id, STAGE_SUMMARIZE,
                        "剧情摘要生成失败，已用本章开篇兜底（后续章节仍能接上前情）", None,
                        json!({ "fallback": true }));
                    format!("{excerpt}…")
                } else {
                    String::new()
                }
            }
        };
        {
            // v2.3（R5）：重读最新 story，只写回摘要与场景记忆（流水线负责字段）
            let _g = storage::write_lock();
            let mut fresh = storage::load_story_from(&dir, book_id)?;
            if !summary_text.is_empty() {
                if let Some(c) = fresh
                    .volumes
                    .iter_mut()
                    .flat_map(|v| v.chapters.iter_mut())
                    .find(|c| c.id == chapter_id)
                {
                    c.summary = Some(summary_text.clone());
                }
                // 场景摘要入分层记忆
                if let Some(entry) = fresh.memory.scene_summaries.iter_mut().find(|e| e.key == chapter_id) {
                    entry.text = summary_text;
                } else {
                    fresh.memory.scene_summaries.push(crate::types::MemoryEntry { key: chapter_id.clone(), text: summary_text });
                }
            }
            if debt_was_due {
                // 本轮已过：重新扫描超期（可能本章已回收部分，由用户在伏笔视图确认）
                foreshadow::mark_overdue(&mut fresh, order as u32);
            }
            storage::save_story_to(&dir, &mut fresh)?;
        }
        // Stage 8 需要最新的开关配置与状态表
        story = storage::load_story_from(&dir, book_id)?;

        /* ---------- Stage 8: 人物状态更新（Summarize 成功后） ---------- */
        if story.pipeline.update_characters {
            check_abort(token)?;
            emit_stage(app, book_id, item_id, STAGE_CHARACTERS, "提取人物状态…", None, json!({}));
            let current = story.character_states.clone();
            // 提取失败（未配置/调用失败/解析失败）自动降级为不更新，不报错
            let updated = crate::characters::extract_character_states(
                state, book_id, order, &content, current, Some(token),
            )
            .await;
            // v2.3（R5）：重读最新 story 只写回人物状态表
            let n = {
                let _g = storage::write_lock();
                let mut fresh = storage::load_story_from(&dir, book_id)?;
                fresh.character_states = updated;
                storage::save_story_to(&dir, &mut fresh)?;
                fresh.character_states.len()
            };
            let _ = app.emit("characters://updated", json!({ "bookId": book_id, "count": n }));
            emit_stage(app, book_id, item_id, STAGE_CHARACTERS,
                &format!("人物状态表已更新（{n} 人）"), None, json!({ "characters": n }));
        }

        emit_stage(app, book_id, item_id, STAGE_DONE, "流水线完成",
            None, json!({ "chapterId": chapter_id, "hooks": hooks, "wordCount": word_count, "tensionTarget": tension_target }));

        // 返回磁盘最新状态（前端 res.story 直接替换 store.story）
        let final_story = storage::load_story_from(&dir, book_id)?;
        Ok::<PipelineResult, PipelineResult>(PipelineResult { ok: true, error: None, story: Some(final_story) })
    };

    match inner.await {
        Ok(p) => p,
        Err(e) => e,
    }
}

/// 从识别结果构造伏笔条目（默认"待确认入账"）
fn build_foreshadow_items(raw: &serde_json::Value, plant_chapter: u32) -> Vec<crate::types::ForeshadowItem> {
    let empty = vec![];
    let list = raw["foreshadows"].as_array().unwrap_or(&empty);
    list.iter()
        .filter(|f| f["title"].as_str().map(|t| !t.trim().is_empty()).unwrap_or(false))
        .map(|f| {
            let due_after = f["dueAfter"].as_u64().unwrap_or(10).clamp(1, 50) as u32;
            crate::types::ForeshadowItem {
                id: uuid::Uuid::new_v4().to_string(),
                title: f["title"].as_str().unwrap_or("未命名伏笔").trim().to_string(),
                desc: f["desc"].as_str().unwrap_or("").trim().to_string(),
                keywords: f["keywords"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|k| k.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default(),
                plant_chapter,
                status: FS_PENDING.into(),
                due_chapter: Some(plant_chapter.saturating_add(due_after)),
                resolved_chapter: None,
                auto: false,
                ..Default::default()
            }
        })
        .collect()
}
