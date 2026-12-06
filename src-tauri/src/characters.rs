//! 人物状态机：
//! - extract_character_states：一次 LLM 调用，输入正文 + 当前状态表，输出人物状态；
//!   解析失败/调用失败一律降级为"不更新"，绝不报错打断流水线
//! - character_states_injection：状态表压缩为「姓名｜位置｜状态｜携带｜情绪」注入文本，
//!   最多 15 条（按 updatedChapter 最近更新优先），供流水线 Plan 阶段注入
//! - CRUD 命令：list / update（按 name+aliases upsert）/ delete

use serde_json::Value;
use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::llm;
use crate::prompt;
use crate::state::AppState;
use crate::storage;
use crate::types::{CharacterRelation, CharacterState};

/// 注入上限：状态表过长会挤占 prompt 预算，按最近更新优先截断
const INJECTION_LIMIT: usize = 15;

/// 把状态表压成紧凑注入文本，每行「姓名｜位置｜状态｜携带｜情绪」
pub fn character_states_injection(states: &[CharacterState]) -> String {
    let mut sorted: Vec<&CharacterState> =
        states.iter().filter(|s| !s.name.trim().is_empty()).collect();
    // 超出上限时按 updatedChapter 取最近更新的
    sorted.sort_by(|a, b| b.updated_chapter.cmp(&a.updated_chapter));
    sorted
        .into_iter()
        .take(INJECTION_LIMIT)
        .map(|s| {
            let possessions = s
                .possessions
                .iter()
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("、");
            format!(
                "{}｜{}｜{}｜{}｜{}",
                s.name.trim(),
                s.location.trim(),
                s.condition.trim(),
                possessions,
                s.emotion.trim()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 合并别称并去重（保序）
fn union_aliases(base: Vec<String>, extra: &[String]) -> Vec<String> {
    let mut out = base;
    for a in extra {
        let a = a.trim();
        if !a.is_empty() && !out.iter().any(|x| x == a) {
            out.push(a.to_string());
        }
    }
    out
}

/// 两条身份相交（正式名相同 / 互为对方正式名或别称 / 别称相交）即视为同一人物
fn identities_collide(a: &CharacterState, b: &CharacterState) -> bool {
    a.name == b.name
        || a.aliases.contains(&b.name)
        || b.aliases.contains(&a.name)
        || a.aliases.iter().any(|x| b.aliases.contains(x))
}

/// 重名吸收：身份相交的条目合并为一条——保留 updatedChapter 较新者的字段，
/// 落选者正式名与别称并入保留者别称（并集去重），循环直至表中无身份冲突。
/// 保证 upsert 后表内不存在同名/同身份的重复条目。
fn absorb_duplicate_states(states: &mut Vec<CharacterState>) {
    loop {
        let pair = (0..states.len()).find_map(|i| {
            ((i + 1)..states.len())
                .find(|j| identities_collide(&states[i], &states[*j]))
                .map(|j| (i, j))
        });
        let Some((i, j)) = pair else { break };
        // 保留章号较新者；相等时保留靠前者（稳定）
        let (keep, drop) = if states[j].updated_chapter > states[i].updated_chapter {
            (j, i)
        } else {
            (i, j)
        };
        let dropped = states.remove(drop);
        let keep_idx = if drop < keep { keep - 1 } else { keep };
        let k = &mut states[keep_idx];
        k.aliases = union_aliases(std::mem::take(&mut k.aliases), &dropped.aliases);
        if dropped.name != k.name && !k.aliases.contains(&dropped.name) {
            k.aliases.push(dropped.name);
        }
        // 清理自别称（正式名不应同时出现在自己的别称里）
        k.aliases.retain(|a| a != &k.name);
    }
}

/// 把提取结果 upsert 进状态表：
/// - 身份判定优先级：name 精确匹配 > 别称匹配（避免 incoming 别称命中 A、
///   正式名命中 B 时合并进 A 而残留两条同名记录）
/// - 只进不退：incoming.updatedChapter >= 既有值才覆盖状态字段；
///   小于时保留既有条目字段不动，仅把 incoming 的新别称并入既有 aliases
/// - 合并结束后做一次重名吸收：身份相交的条目合并为一条，别称并集去重
pub fn merge_character_states(
    states: &mut Vec<CharacterState>,
    incoming: Vec<CharacterState>,
    chapter_idx: usize,
) {
    for mut s in incoming {
        s.name = s.name.trim().to_string();
        if s.name.is_empty() {
            continue;
        }
        s.aliases =
            s.aliases.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
        s.location = s.location.trim().to_string();
        s.condition = s.condition.trim().to_string();
        s.emotion = s.emotion.trim().to_string();
        s.possessions.retain(|p| !p.trim().is_empty());
        if s.updated_chapter == 0 {
            s.updated_chapter = chapter_idx;
        }
        // 查找优先级：name 精确匹配 > 别称匹配
        let hit = states.iter().position(|e| e.name == s.name).or_else(|| {
            states.iter().position(|e| {
                s.aliases.iter().any(|a| a == &e.name)
                    || e.aliases.iter().any(|a| a == &s.name)
                    || s.aliases.iter().any(|b| e.aliases.iter().any(|a| a == b))
            })
        });
        match hit {
            Some(idx) => {
                let e = &mut states[idx];
                // 别称始终并入（回退场景下 incoming 的新别称也不能丢）
                e.aliases = union_aliases(std::mem::take(&mut e.aliases), &s.aliases);
                // 只进不退：仅当 incoming 章号不小于既有值才覆盖状态字段
                if s.updated_chapter >= e.updated_chapter {
                    if s.updated_chapter > 0 {
                        e.updated_chapter = s.updated_chapter;
                    }
                    e.location = s.location;
                    e.condition = s.condition;
                    e.possessions = s.possessions;
                    e.emotion = s.emotion;
                    // 正式名变化（如全名替代小名）：旧名保留为别称，避免身份断裂
                    if e.name != s.name {
                        let old = std::mem::replace(&mut e.name, s.name);
                        if !e.aliases.contains(&old) {
                            e.aliases.push(old);
                        }
                    }
                }
                // 清理自别称（incoming 可能把正式名同时列为别称）
                e.aliases.retain(|a| a != &e.name);
            }
            None => states.push(s),
        }
    }
    absorb_duplicate_states(states);
}

/// 从单条提取结果解析 CharacterState（缺字段一律空值兜底；无 name 丢弃）
fn parse_character(v: &Value) -> Option<CharacterState> {
    let name = v["name"].as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let str_list = |k: &str| -> Vec<String> {
        v[k].as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).collect())
            .unwrap_or_default()
    };
    Some(CharacterState {
        name,
        aliases: str_list("aliases"),
        location: v["location"].as_str().unwrap_or("").trim().to_string(),
        condition: v["condition"].as_str().unwrap_or("").trim().to_string(),
        possessions: str_list("possessions"),
        emotion: v["emotion"].as_str().unwrap_or("").trim().to_string(),
        updated_chapter: 0,
    })
}

/// LLM 提取人物状态：输入本章正文 + 当前状态表。
/// 任何失败（未配置 API Key / 调用失败 / 解析失败）都原样返回 current_states，
/// 降级为"不更新、不报错"。book_id 仅用于用量归账（usage.json）。
pub async fn extract_character_states(
    state: &State<'_, AppState>,
    book_id: &str,
    chapter_idx: usize,
    content: &str,
    current_states: Vec<CharacterState>,
    token: Option<&CancellationToken>,
) -> Vec<CharacterState> {
    let Some(config) = llm::load_config_file(state).filter(|c| !c.api_key.is_empty()) else {
        return current_states;
    };
    let (system, user, max_tokens) =
        prompt::character_extract_stage(content, &character_states_injection(&current_states));
    let usage = llm::UsageCtx::new(&state.data_dir(), book_id, "extract_characters", Some(chapter_idx as u32));
    let Ok(out) = llm::call_model(&config, &system, &user, max_tokens, token, Some(&usage)).await else {
        return current_states;
    };
    let Some(v) = prompt::parse_llm_json(&out) else {
        return current_states;
    };
    // 兼容两种输出：包装对象 {"characters":[...]} 与裸数组 [...]
    let list: Vec<Value> = match v {
        Value::Array(items) => items,
        v => v["characters"].as_array().cloned().unwrap_or_default(),
    };
    let incoming: Vec<CharacterState> = list.iter().filter_map(|v| parse_character(v)).collect();
    let mut next = current_states;
    merge_character_states(&mut next, incoming, chapter_idx);
    next
}

/* ---------- Tauri 命令 ---------- */

#[tauri::command]
pub fn list_character_states(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CharacterState>, String> {
    let story = storage::load_story_from(&state.data_dir(), &book_id)?;
    Ok(story.character_states)
}

/// 按 name+aliases upsert 一条人物状态，返回更新后的完整状态表
#[tauri::command]
pub fn update_character_state(
    state: State<'_, AppState>,
    book_id: String,
    character: CharacterState,
) -> Result<Vec<CharacterState>, String> {
    let dir = state.data_dir();
    let _g = storage::write_lock(); // v2.3（R3）：读-改-写持锁
    let mut story = storage::load_story_from(&dir, &book_id)?;
    merge_character_states(&mut story.character_states, vec![character], 0);
    storage::save_story_to(&dir, &mut story)?;
    Ok(story.character_states)
}

/// 按姓名（含别称匹配）删除一条人物状态，返回更新后的完整状态表
#[tauri::command]
pub fn delete_character_state(
    state: State<'_, AppState>,
    book_id: String,
    name: String,
) -> Result<Vec<CharacterState>, String> {
    let dir = state.data_dir();
    let _g = storage::write_lock(); // v2.3（R3）：读-改-写持锁
    let mut story = storage::load_story_from(&dir, &book_id)?;
    story
        .character_states
        .retain(|c| c.name != name && !c.aliases.iter().any(|a| a == &name));
    storage::save_story_to(&dir, &mut story)?;
    Ok(story.character_states)
}

/* ----- v4.1：人物关系（故事地图） ----- */

/// 规范化并校验一条关系：去空白、拒绝空端点/自环、为空 id 生成新 id。
/// created_at 不在此处补——更新既有关系时由 apply_save_relation 保留原创建时间。
pub fn normalize_relation(mut relation: CharacterRelation) -> Result<CharacterRelation, String> {
    relation.id = relation.id.trim().to_string();
    relation.from = relation.from.trim().to_string();
    relation.to = relation.to.trim().to_string();
    relation.kind = relation.kind.trim().to_string();
    relation.note = relation.note.trim().to_string();
    relation.created_at = relation.created_at.trim().to_string();
    if relation.from.is_empty() || relation.to.is_empty() {
        return Err("关系双方不能为空".into());
    }
    if relation.from == relation.to {
        return Err("不能建立人物与自己的关系".into());
    }
    if relation.kind.is_empty() {
        relation.kind = "其他".into();
    }
    if relation.id.is_empty() {
        relation.id = uuid::Uuid::new_v4().to_string();
    }
    Ok(relation)
}

/// 关系表 upsert（纯函数）：
/// - 同 id → 覆盖字段并保留原 created_at
/// - 新边命中「同类型同无向边」→ 更新该边，避免重复
/// - 否则追加（created_at 为空时补当前时间）
pub fn apply_save_relation(
    list: &mut Vec<CharacterRelation>,
    relation: CharacterRelation,
) -> Result<(), String> {
    let mut rel = normalize_relation(relation)?;
    if let Some(idx) = list.iter().position(|r| r.id == rel.id) {
        rel.created_at = list[idx].created_at.clone();
        list[idx] = rel;
        return Ok(());
    }
    let duplicate = list.iter().position(|r| {
        r.kind == rel.kind
            && ((r.from == rel.from && r.to == rel.to) || (r.from == rel.to && r.to == rel.from))
    });
    if let Some(idx) = duplicate {
        list[idx].from = rel.from;
        list[idx].to = rel.to;
        list[idx].note = rel.note;
        return Ok(());
    }
    if rel.created_at.is_empty() {
        rel.created_at = storage::now_iso();
    }
    list.push(rel);
    Ok(())
}

#[tauri::command]
pub fn list_character_relations(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CharacterRelation>, String> {
    Ok(storage::load_story_from(&state.data_dir(), &book_id)?.character_relations)
}

/// 新建/更新一条人物关系，返回更新后的完整关系表
#[tauri::command]
pub fn save_character_relation(
    state: State<'_, AppState>,
    book_id: String,
    relation: CharacterRelation,
) -> Result<Vec<CharacterRelation>, String> {
    let dir = state.data_dir();
    let _g = storage::write_lock();
    let mut story = storage::load_story_from(&dir, &book_id)?;
    apply_save_relation(&mut story.character_relations, relation)?;
    storage::save_story_to(&dir, &mut story)?;
    Ok(story.character_relations)
}

/// 删除一条人物关系，返回更新后的完整关系表
#[tauri::command]
pub fn delete_character_relation(
    state: State<'_, AppState>,
    book_id: String,
    id: String,
) -> Result<Vec<CharacterRelation>, String> {
    let dir = state.data_dir();
    let _g = storage::write_lock();
    let mut story = storage::load_story_from(&dir, &book_id)?;
    story.character_relations.retain(|r| r.id != id);
    storage::save_story_to(&dir, &mut story)?;
    Ok(story.character_relations)
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str, aliases: &[&str], location: &str, condition: &str, possessions: &[&str], emotion: &str, chapter: usize) -> CharacterState {
        CharacterState {
            name: name.into(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            location: location.into(),
            condition: condition.into(),
            possessions: possessions.iter().map(|p| p.to_string()).collect(),
            emotion: emotion.into(),
            updated_chapter: chapter,
        }
    }

    /* ----- character_states_injection ----- */

    #[test]
    fn test_injection_format_and_order() {
        let states = vec![
            state("林惊尘", &["惊尘"], "北境雪原", "左臂轻伤", &["长剑", "玉佩"], "警觉", 3),
            state("苏晚", &[], "临安城", "健康", &[], "平静", 5),
        ];
        let text = character_states_injection(&states);
        let lines: Vec<&str> = text.split('\n').collect();
        assert_eq!(lines.len(), 2);
        // 按最近更新优先：第 5 章的苏晚在前
        assert_eq!(lines[0], "苏晚｜临安城｜健康｜｜平静");
        assert_eq!(lines[1], "林惊尘｜北境雪原｜左臂轻伤｜长剑、玉佩｜警觉");
    }

    #[test]
    fn test_injection_caps_at_15_most_recent() {
        let states: Vec<CharacterState> = (0..20)
            .map(|i| state(&format!("人物{i}"), &[], "某处", "正常", &[], "平静", i + 1))
            .collect();
        let text = character_states_injection(&states);
        assert_eq!(text.split('\n').count(), 15, "应截断到 15 条");
        // 最近更新（第 20 章）必须保留
        assert!(text.contains("人物19"), "updatedChapter 最大者应保留");
        assert!(!text.contains("人物0\n"), "最久未更新者应被截掉");
    }

    #[test]
    fn test_injection_empty_table() {
        assert_eq!(character_states_injection(&[]), "");
    }

    /* ----- merge_character_states ----- */

    #[test]
    fn test_merge_updates_existing_by_alias_and_keeps_name_as_alias() {
        let mut states = vec![state("晚晚", &["苏晚"], "临安城", "健康", &[], "平静", 2)];
        let incoming = vec![state("苏晚", &[], "北境", "重伤", &["药箱"], "绝望", 0)];
        merge_character_states(&mut states, incoming, 7);
        assert_eq!(states.len(), 1, "按别称判定同一人物，不应新增");
        let c = &states[0];
        assert_eq!(c.name, "苏晚", "正式名以最新提取为准");
        assert!(c.aliases.contains(&"晚晚".to_string()), "旧正式名应降级为别称");
        assert_eq!(c.location, "北境");
        assert_eq!(c.condition, "重伤");
        assert_eq!(c.updated_chapter, 7, "流水线提取记为本章");
    }

    #[test]
    fn test_merge_manual_edit_preserves_updated_chapter() {
        let mut states = vec![state("林惊尘", &[], "北境", "健康", &[], "平静", 3)];
        let incoming = vec![state("林惊尘", &[], "南疆", "中毒", &[], "恍惚", 9)];
        merge_character_states(&mut states, incoming, 0);
        let c = &states[0];
        assert_eq!(c.updated_chapter, 9, "手动编辑带正值应保留");
        assert_eq!(c.location, "南疆");
    }

    #[test]
    fn test_merge_new_character_and_alias_union() {
        let mut states = vec![state("林惊尘", &["惊尘"], "北境", "健康", &[], "平静", 1)];
        let incoming = vec![
            state("苏晚", &["晚晚"], "临安", "健康", &[], "期待", 0),
            state("林惊尘", &["林大侠"], "北境", "健康", &[], "振奋", 0),
        ];
        merge_character_states(&mut states, incoming, 4);
        assert_eq!(states.len(), 2);
        let lin = states.iter().find(|c| c.name == "林惊尘").unwrap();
        assert_eq!(lin.updated_chapter, 4);
        assert!(lin.aliases.contains(&"惊尘".to_string()));
        assert!(lin.aliases.contains(&"林大侠".to_string()), "别称应合并去重");
    }

    #[test]
    fn test_merge_skips_empty_name_and_trims_possessions() {
        let mut states = vec![];
        let incoming = vec![
            state("", &[], "某处", "", &[], "", 0),
            state("阿乙", &[], "某处", "正常", &["", "  ", "地图"], "", 0),
        ];
        merge_character_states(&mut states, incoming, 2);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].possessions, vec!["地图".to_string()], "空物品应被过滤");
    }

    /* ----- merge_character_states（v2.1 边界补充） ----- */

    #[test]
    fn test_merge_alias_colliding_with_other_character_official_name() {
        // v2.1 修复后语义：查找优先级 name 精确匹配 > 别称匹配。
        // incoming 正式名「苏晚」精确命中表中「苏晚」条目 → 合并进该条目；
        // 随后重名吸收把正式名已沦为别称的「晚晚」条目并入，不再残留重复身份。
        let mut states = vec![
            state("晚晚", &[], "临安", "健康", &[], "平静", 2),
            state("苏晚", &[], "北境", "重伤", &[], "绝望", 5),
        ];
        let incoming = vec![state("苏晚", &["晚晚"], "北境", "重伤", &[], "绝望", 0)];
        merge_character_states(&mut states, incoming, 7);
        assert_eq!(states.len(), 1, "重名吸收后应只剩一条，不得残留重复身份");
        let c = &states[0];
        assert_eq!(c.name, "苏晚", "应合并进 name 精确命中的条目");
        assert!(c.aliases.contains(&"晚晚".to_string()), "被吸收条目的正式名应保留为别称");
        assert_eq!(c.updated_chapter, 7);
        assert_eq!(c.location, "北境", "字段应以来自较新条目的合并结果为准");
    }

    #[test]
    fn test_merge_no_collision_entries_stay_separate() {
        // 反向用例：身份互不相交的条目不应被重名吸收误合并，各自独立保留
        let mut states = vec![
            state("林惊尘", &["惊尘"], "北境", "健康", &[], "平静", 3),
            state("苏晚", &[], "临安", "健康", &[], "平静", 4),
        ];
        let incoming = vec![state("王铁匠", &["铁匠"], "临安", "健康", &[], "平和", 0)];
        merge_character_states(&mut states, incoming, 6);
        assert_eq!(states.len(), 3, "无身份相交应各自独立，不得误吸收");
        assert!(states.iter().any(|c| c.name == "林惊尘"));
        assert!(states.iter().any(|c| c.name == "苏晚"));
        assert!(states.iter().any(|c| c.name == "王铁匠"));
    }

    #[test]
    fn test_merge_updated_chapter_regression_keeps_existing() {
        // v2.1 修复后语义：只进不退——incoming 带正值且章号 < 既有值时，
        // 保留既有条目状态字段不动，仅把 incoming 的新别称并入既有 aliases。
        let mut states = vec![state("林惊尘", &["惊尘"], "北境", "健康", &[], "平静", 10)];
        let incoming = vec![state("林惊尘", &["林少侠"], "南疆", "中毒", &["药箱"], "恍惚", 3)];
        merge_character_states(&mut states, incoming, 0);
        assert_eq!(states.len(), 1);
        let c = &states[0];
        assert_eq!(c.updated_chapter, 10, "章号不应回退");
        assert_eq!(c.location, "北境", "回退时既有状态字段不得被旧章信息覆盖");
        assert_eq!(c.condition, "健康");
        assert_eq!(c.emotion, "平静");
        assert!(c.aliases.contains(&"惊尘".to_string()), "既有别称应保留");
        assert!(c.aliases.contains(&"林少侠".to_string()), "回退时 incoming 新别称仍应并入");
    }

    #[test]
    fn test_merge_same_chapter_still_updates_fields() {
        // 反向用例：incoming 章号 == 既有值视为"不退"，状态字段正常覆盖
        let mut states = vec![state("林惊尘", &[], "北境", "健康", &[], "平静", 10)];
        let incoming = vec![state("林惊尘", &[], "北境", "轻伤", &["绷带"], "隐忍", 10)];
        merge_character_states(&mut states, incoming, 0);
        assert_eq!(states.len(), 1);
        let c = &states[0];
        assert_eq!(c.updated_chapter, 10);
        assert_eq!(c.condition, "轻伤", "同章号应允许覆盖（只进不退含相等边界）");
        assert_eq!(c.emotion, "隐忍");
        assert_eq!(c.possessions, vec!["绷带".to_string()]);
    }

    #[test]
    fn test_merge_empty_aliases_keeps_existing_aliases() {
        // incoming 空 aliases 不应清空既有别称
        let mut states = vec![state("林惊尘", &["惊尘", "林大侠"], "北境", "健康", &[], "平静", 1)];
        let incoming = vec![state("林惊尘", &[], "南疆", "中毒", &[], "恍惚", 0)];
        merge_character_states(&mut states, incoming, 6);
        assert_eq!(states.len(), 1);
        let c = &states[0];
        assert_eq!(
            c.aliases,
            vec!["惊尘".to_string(), "林大侠".to_string()],
            "空别称不应清空既有别称"
        );
        assert_eq!(c.location, "南疆");
        assert_eq!(c.updated_chapter, 6);
    }

    #[test]
    fn test_merge_multi_alias_hits_merge_into_single_entry_dedup() {
        // 同人物多别名命中：name 与多个别称都指向同一条目 → 只合并一条，别称去重保序
        let mut states = vec![state("林惊尘", &["惊尘", "林大侠"], "北境", "健康", &[], "平静", 1)];
        let incoming = vec![state(
            "林惊尘",
            &["惊尘", "林大侠", "惊尘", "  ", "林少侠"],
            "南疆",
            "中毒",
            &[],
            "恍惚",
            0,
        )];
        merge_character_states(&mut states, incoming, 6);
        assert_eq!(states.len(), 1, "多别名命中同一人物不应拆成多条");
        let c = &states[0];
        assert_eq!(c.location, "南疆");
        assert_eq!(c.condition, "中毒");
        assert!(c.aliases.contains(&"惊尘".to_string()));
        assert!(c.aliases.contains(&"林大侠".to_string()));
        assert!(c.aliases.contains(&"林少侠".to_string()), "新别称应并入");
        // 去重：同名别称只保留一份
        assert_eq!(c.aliases.iter().filter(|a| a.as_str() == "惊尘").count(), 1);
        assert_eq!(c.aliases.iter().filter(|a| a.as_str() == "林大侠").count(), 1);
        // 空白别称被过滤
        assert!(!c.aliases.iter().any(|a| a.trim().is_empty()));
    }

    /* ----- character_states_injection（v2.1 边界补充） ----- */

    #[test]
    fn test_injection_truncation_order_is_desc_by_updated_chapter() {
        // 16 条（updatedChapter 1..=16）→ 截到 15 条：保留 16..=2，丢弃最久未更新的 1
        let states: Vec<CharacterState> = (1..=16)
            .map(|i| state(&format!("人物{i}"), &[], "某处", "正常", &[], "平静", i))
            .collect();
        let text = character_states_injection(&states);
        let lines: Vec<&str> = text.split('\n').collect();
        assert_eq!(lines.len(), 15, "16 条应截断到 15 条");
        assert!(lines[0].starts_with("人物16"), "第 1 行应是最近更新者");
        assert!(lines[14].starts_with("人物2"), "最后 1 行应是保留者中最久未更新的");
        assert!(!text.contains("人物1｜"), "updatedChapter=1 最久未更新者应被截掉");
    }

    #[test]
    fn test_injection_renders_rows_with_empty_fields() {
        // 字段为空的行仍应渲染（空段占位），且携带列表过滤空白项
        let states = vec![
            state("哑巴角色", &[], "", "", &[], "", 4),
            state("空携带者", &[], "临安", "健康", &["  ", "", "地图"], "", 5),
        ];
        let text = character_states_injection(&states);
        let lines: Vec<&str> = text.split('\n').collect();
        assert_eq!(lines.len(), 2);
        // 降序：第 5 章在前
        assert_eq!(lines[0], "空携带者｜临安｜健康｜地图｜");
        assert_eq!(lines[1], "哑巴角色｜｜｜｜", "全空字段行应渲染为空段而不是丢行");
    }

    #[test]
    fn test_injection_drops_whitespace_only_names() {
        // 纯空白姓名不入注入（防脏行），且不影响其他行
        let states = vec![
            state("  ", &[], "某处", "", &[], "", 2),
            state("真人", &[], "某处", "", &[], "", 1),
        ];
        let text = character_states_injection(&states);
        assert_eq!(text, "真人｜某处｜｜｜");
    }

    /* ----- parse_character ----- */

    #[test]
    fn test_parse_character_full_and_minimal() {
        let v: Value = serde_json::from_str(
            r#"{"name":"林惊尘","aliases":["惊尘"],"location":"北境","condition":"轻伤","possessions":["剑"],"emotion":"冷"}"#,
        )
        .unwrap();
        let c = parse_character(&v).unwrap();
        assert_eq!(c.name, "林惊尘");
        assert_eq!(c.aliases, vec!["惊尘".to_string()]);
        assert_eq!(c.possessions, vec!["剑".to_string()]);
        assert_eq!(c.updated_chapter, 0, "解析产物章节位由 merge 填写");

        let v2: Value = serde_json::from_str(r#"{"name":"阿丙"}"#).unwrap();
        let c2 = parse_character(&v2).unwrap();
        assert!(c2.location.is_empty() && c2.possessions.is_empty());

        let v3: Value = serde_json::from_str(r#"{"name":"  ","location":"x"}"#).unwrap();
        assert!(parse_character(&v3).is_none(), "空名应丢弃");
    }

    /* ----- v4.1：人物关系 ----- */

    fn relation(id: &str, from: &str, to: &str, kind: &str, note: &str) -> CharacterRelation {
        CharacterRelation {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: kind.into(),
            note: note.into(),
            created_at: String::new(),
        }
    }

    #[test]
    fn test_normalize_relation_trims_and_fills_defaults() {
        let r = normalize_relation(relation("  ", " 林惊尘 ", " 苏晚 ", "  ", " 同门 ")).unwrap();
        assert_eq!(r.from, "林惊尘");
        assert_eq!(r.to, "苏晚");
        assert_eq!(r.kind, "其他", "空关系类型应回落为其他");
        assert_eq!(r.note, "同门");
        assert!(!r.id.is_empty(), "空 id 应生成新 id");
    }

    #[test]
    fn test_normalize_relation_rejects_empty_and_self() {
        assert!(normalize_relation(relation("", "", "苏晚", "盟友", "")).is_err());
        assert!(normalize_relation(relation("", "林惊尘", " ", "盟友", "")).is_err());
        assert!(normalize_relation(relation("", "林惊尘", "林惊尘", "盟友", "")).is_err());
    }

    #[test]
    fn test_apply_save_relation_appends_and_dedupes_same_edge() {
        let mut list = vec![];
        apply_save_relation(&mut list, relation("", "林惊尘", "苏晚", "师徒", "旧备注")).unwrap();
        assert_eq!(list.len(), 1);
        let created = list[0].created_at.clone();
        assert!(!created.is_empty(), "新边应补创建时间");
        // 反向同类型边视为同一条，更新备注而非新增
        apply_save_relation(&mut list, relation("", "苏晚", "林惊尘", "师徒", "新备注")).unwrap();
        assert_eq!(list.len(), 1, "同类型无向边不应重复");
        assert_eq!(list[0].note, "新备注");
        assert_eq!(list[0].created_at, created, "更新不应改创建时间");
        // 不同关系类型允许并存
        apply_save_relation(&mut list, relation("", "林惊尘", "苏晚", "敌对", "")).unwrap();
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn test_apply_save_relation_updates_by_id_and_keeps_created_at() {
        let mut list = vec![];
        apply_save_relation(&mut list, relation("rel-1", "林惊尘", "苏晚", "师徒", "")).unwrap();
        let created = list[0].created_at.clone();
        apply_save_relation(&mut list, relation("rel-1", "林惊尘", "苏晚", "盟友", "改")).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, "盟友");
        assert_eq!(list[0].note, "改");
        assert_eq!(list[0].created_at, created, "按 id 更新应保留创建时间");
    }
}
