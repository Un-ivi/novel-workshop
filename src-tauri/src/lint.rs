//! 一致性 lint 本地筛查（v2.5）：零 LLM 的确定性规则引擎
//! - 6 条规则：身体状态矛盾 / 位置瞬移 / 死亡复现 / 持有物突变 / 身份漂移 / 伏笔时间线冲突
//! - 关键词表配置化：data_dir/lint_rules.json（无 UI 编辑；缺失/部分缺失回落内置默认）
//! - 输出 Vec<LintFinding>（可疑项 + 原文证据 + 置信度）；AI 复核由用户按项显式触发（lint_ai_review）

use std::path::Path;

use tauri::State;

use crate::state::AppState;
use crate::storage;
use crate::types::{CharacterState, LintFinding, LintRules, Story};

/// 规则 id（与 LintRules.enabled / keywords 的键对应）
pub const RULE_BODY_STATE: &str = "body_state";
pub const RULE_LOCATION_JUMP: &str = "location_jump";
pub const RULE_DEAD_REAPPEAR: &str = "dead_reappear";
pub const RULE_POSSESSION_SHIFT: &str = "possession_shift";
pub const RULE_IDENTITY_DRIFT: &str = "identity_drift";
pub const RULE_FORESHADOW_TIMELINE: &str = "foreshadow_timeline";

pub const ALL_RULES: [&str; 6] = [
    RULE_BODY_STATE,
    RULE_LOCATION_JUMP,
    RULE_DEAD_REAPPEAR,
    RULE_POSSESSION_SHIFT,
    RULE_IDENTITY_DRIFT,
    RULE_FORESHADOW_TIMELINE,
];

/// 规则默认关键词表（lint_rules.json 中对应键存在则整体覆盖）
fn default_keywords() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            RULE_BODY_STATE,
            vec!["重伤", "昏迷", "奄奄一息", "气若游丝", "吐血", "瘫倒"],
        ),
        (
            // 伤后恢复标志词：命中则视为「有交代」，不产出 finding
            "body_recovery",
            vec!["疗伤", "伤势", "痊愈", "恢复", "养伤", "苏醒", "灵药", "丹药"],
        ),
        (
            // 受伤者伤后立刻出现的「正常行动」词：与恢复词同时缺失才可疑
            "body_action",
            vec!["飞奔", "挥剑", "出手", "大步", "奔跑", "跃起", "搏杀", "追击"],
        ),
        (
            RULE_DEAD_REAPPEAR,
            vec!["死了", "身亡", "毙命", "气绝", "一命呜呼", "当场死亡", "死亡"],
        ),
        (
            // 未然 / 否定 / 伪装死亡形态：命中则整句不登记死亡（QA R1 修复）
            "dead_not_yet",
            vec![
                "快死了", "差点死", "差点儿死", "几乎死", "险些死", "没死", "未死", "不死",
                "假装死", "装死", "假死", "诈死", "佯死", "诈亡", "貌似死", "像是死", "仿佛死",
                "要死了", "命不该绝", "死里逃生", "未身亡", "差点身亡", "险些身亡",
            ],
        ),
        (
            // 死因核心词：用于在「多人同句」时定位死者（与谁更近，谁就是被陈述死亡的人）
            "dead_cause",
            vec![
                "毙命", "身亡", "毙", "亡", "殒", "卒", "气绝", "断气", "陨落", "阵亡", "遇害",
                "被杀", "刺死", "劈死", "斩死", "杀死", "毒死", "烧死", "溺死", "自尽", "自刎",
                "陨命", "丧命", "身死", "死亡",
            ],
        ),
        (
            // 死者「复现」可接受的上下文：命中则不算复现
            "dead_excuse",
            vec!["回忆", "幻象", "梦境", "尸体", "遗体", "灵位", "祭拜", "传闻", "生前", "残魂", "转世"],
        ),
        (
            RULE_IDENTITY_DRIFT,
            vec!["宗主", "长老", "弟子", "前辈", "晚辈", "掌门", "侍从", "刺客", "皇帝", "平民"],
        ),
    ]
}

/// 内置默认规则：全部启用 + 默认关键词
pub fn default_rules() -> LintRules {
    let mut rules = LintRules::default();
    for id in ALL_RULES {
        rules.enabled.insert(id.to_string(), true);
    }
    for (id, kws) in default_keywords() {
        rules.keywords.insert(id.to_string(), kws.into_iter().map(String::from).collect());
    }
    // 位置瞬移 / 持有物突变 / 伏笔时间线不依赖关键词，占位空表
    for id in [RULE_LOCATION_JUMP, RULE_POSSESSION_SHIFT, RULE_FORESHADOW_TIMELINE] {
        rules.keywords.entry(id.to_string()).or_default();
    }
    rules
}

/// 读取 lint_rules.json（data_dir 根下）；文件缺失 → 全默认；
/// 存在 → enabled 覆盖开关、keywords 覆盖关键词（键级覆盖，未提及的键回落默认）
pub fn load_lint_rules(data_dir: &Path) -> LintRules {
    let mut rules = default_rules();
    let raw = match std::fs::read_to_string(data_dir.join("lint_rules.json")) {
        Ok(raw) => raw,
        Err(_) => return rules,
    };
    if let Ok(file) = serde_json::from_str::<LintRules>(&raw) {
        for (id, on) in &file.enabled {
            rules.enabled.insert(id.clone(), *on);
        }
        for (id, kws) in &file.keywords {
            rules.keywords.insert(id.clone(), kws.clone());
        }
    }
    rules
}

fn enabled(rules: &LintRules, id: &str) -> bool {
    *rules.enabled.get(id).unwrap_or(&true)
}

/// 取规则关键词（配置缺省回落内置默认）
fn kw<'a>(rules: &'a LintRules, id: &str, builtin: &[&str]) -> Vec<String> {
    match rules.keywords.get(id) {
        Some(list) if !list.is_empty() => list.clone(),
        _ => builtin.iter().map(|s| s.to_string()).collect(),
    }
}

/* ---------- 纯函数工具 ---------- */

/// 按句切分（。！？换行）
pub fn sentences(text: &str) -> Vec<&str> {
    text.split(|c| c == '。' || c == '！' || c == '？' || c == '\n' || c == '\r')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// 句内子句切分（逗号 / 分号 / 顿号 / 冒号）——子句粒度的豁免判断用
pub fn clauses(sentence: &str) -> Vec<&str> {
    sentence
        .split(|c| c == '，' || c == ',' || c == '；' || c == ';' || c == '、' || c == '：' || c == ':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// 在句中找出现的人物名（优先长名：避免「林」匹配「林惊尘」的误配）
pub fn find_name_in_sentence(sentence: &str, names: &[String]) -> Option<String> {
    let mut hit: Option<&String> = None;
    for name in names {
        if name.is_empty() || !sentence.contains(name.as_str()) {
            continue;
        }
        if hit.map(|h| name.len() > h.len()).unwrap_or(true) {
            hit = Some(name);
        }
    }
    hit.cloned()
}

/// 人物名清单：设定卡（character）标题+别称 ∪ 人物状态表姓名+别称（去空去重）
pub fn collect_names(story: &Story) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for card in &story.cards {
        if card.kind == "character" {
            names.push(card.title.clone());
            names.extend(card.aliases.iter().cloned());
        }
    }
    for cs in &story.character_states {
        names.push(cs.name.clone());
        names.extend(cs.aliases.iter().cloned());
    }
    names.retain(|n| !n.trim().is_empty());
    names.sort_by(|a, b| b.len().cmp(&a.len()));
    names.dedup();
    names
}

/// 句中全部命中的人物名（按出现位置升序，剔除已被更长命中名包含的短名）
///
/// 例：「林惊尘一剑将赵无极毙命」→ [("林惊尘",0), ("赵无极",6)]
/// 中文按字符定位（`find` 返回字节偏移，这里用 char 索引保证距离计算正确）。
pub fn find_all_names_in_sentence(sentence: &str, names: &[String]) -> Vec<(usize, String)> {
    let chars: Vec<char> = sentence.chars().collect();
    let mut raw: Vec<(usize, String)> = Vec::new();
    for name in names {
        let nc: Vec<char> = name.chars().collect();
        if nc.is_empty() || nc.len() > chars.len() {
            continue;
        }
        let mut pos = 0usize;
        while pos + nc.len() <= chars.len() {
            if chars[pos..pos + nc.len()] == nc[..] {
                raw.push((pos, name.clone()));
                pos += nc.len(); // 不重叠匹配，避免同一处重复登记
            } else {
                pos += 1;
            }
        }
    }
    // 剔除「被更长名覆盖」的短名（如同时存在「林」与「林惊尘」只保留后者）
    let mut out: Vec<(usize, String)> = Vec::new();
    for (pos, name) in raw.into_iter() {
        let nlen = name.chars().count();
        let covered = out.iter().any(|(p, other)| {
            let olen = other.chars().count();
            olen >= nlen && *p <= pos && pos + nlen <= *p + olen
        });
        if covered {
            continue;
        }
        out.retain(|(p, other)| {
            let olen = other.chars().count();
            !(nlen >= olen && pos <= *p && *p + olen <= pos + nlen)
        });
        out.push((pos, name));
    }
    out.sort_by_key(|(p, _)| *p);
    out
}

/// 从「同句多个人物名」中判定死亡陈述的对象（死者）
///
/// 策略：找句中所有死因词位置，取「人名中心到最近死因词的距离」最小者；
/// 距离相同则取死因词之后（受事位）的人名（中文「A 将 B 毙命」B 才是死者）；
/// 仍无法区分时回退句中最长命中名（保持旧行为，不引入新的漏报）。
fn pick_victim(sentence: &str, found: &[(usize, String)], death_cause: &[String]) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    if found.len() == 1 {
        return Some(found[0].1.clone());
    }
    let chars: Vec<char> = sentence.chars().collect();
    // 收集全部死因词的出现位置
    let mut cause_pos: Vec<usize> = Vec::new();
    for w in death_cause {
        let wc: Vec<char> = w.chars().collect();
        if wc.is_empty() || wc.len() > chars.len() {
            continue;
        }
        for p in 0..=(chars.len() - wc.len()) {
            if chars[p..p + wc.len()] == wc[..] {
                cause_pos.push(p);
            }
        }
    }
    if cause_pos.is_empty() {
        // 无死因词可定位：回退最长名（旧行为）
        return found
            .iter()
            .max_by_key(|(_, n)| n.chars().count())
            .map(|(_, n)| n.clone());
    }
    // 评分：到最近死因词的距离（人名的起始位置 vs 死因词起始位置），
    // 受事位优先（人名紧随地/直接把字之后出现的死因词 → 该人名是死者）
    let mut best: Option<(usize, usize, bool, String)> = None; // (距离, 人名起点, 受事后置, 名)
    for (start, name) in found {
        let nlen = name.chars().count();
        let mid = start + nlen / 2;
        let mut min_dist = usize::MAX;
        let mut after_cause = false;
        for cp in &cause_pos {
            let dist = mid.abs_diff(*cp);
            if dist < min_dist {
                min_dist = dist;
                // 人名起点在死因词之后 → 视为受事（更可能是死者）
                after_cause = *start >= *cp;
            } else if dist == min_dist && *start >= *cp {
                after_cause = true;
            }
        }
        let better = match &best {
            None => true,
            Some((bd, bs, ba, _)) => {
                min_dist < *bd || (min_dist == *bd && (after_cause && !*ba || (after_cause == *ba && *start < *bs)))
            }
        };
        if better {
            best = Some((min_dist, *start, after_cause, name.clone()));
        }
    }
    best.map(|(_, _, _, n)| n)
}

/// 死亡触发词是否「存活」：至少出现在一个不含豁免词的子句中
///
/// v2.5.1（QA P3-1 修复）：豁免判断从整句降为子句粒度——
/// 「他假装死了，其实真死了」这类前假后真复合句不再被整句吞掉：
/// 含豁免词的子句（前假）不登记，不含豁免词且含触发词的子句（后真）正常处理。
pub fn trigger_survives(sentence: &str, word: &str, not_dead: &[String]) -> bool {
    let cs = clauses(sentence);
    if cs.is_empty() {
        // 无子句可切（极端情况）：退化为整句判断
        return !not_dead.iter().any(|k| sentence.contains(k.as_str()));
    }
    cs.iter()
        .any(|c| c.contains(word) && !not_dead.iter().any(|k| c.contains(k.as_str())))
}

/// 置信度：base + 每个额外命中 +10，封顶 90
fn confidence(base: u8, extra_hits: usize) -> u8 {
    (base + (extra_hits as u8).saturating_mul(10)).min(90)
}

/* ---------- 规则实现（纯函数，可单测） ---------- */

/// 规则 1 身体状态矛盾：第 i 章某人受重伤，第 i+1 章同人有激烈行动且无任何恢复交代
pub fn lint_body_state(texts: &[String], names: &[String], rules: &LintRules) -> Vec<LintFinding> {
    let mut out = Vec::new();
    if !enabled(rules, RULE_BODY_STATE) {
        return out;
    }
    let injury = kw(rules, RULE_BODY_STATE, &["重伤", "昏迷", "奄奄一息", "气若游丝", "吐血", "瘫倒"]);
    let recovery = kw(rules, "body_recovery", &["疗伤", "伤势", "痊愈", "恢复", "养伤", "苏醒", "灵药", "丹药"]);
    let action = kw(rules, "body_action", &["飞奔", "挥剑", "出手", "大步", "奔跑", "跃起", "搏杀", "追击"]);

    for i in 1..texts.len() {
        // 章内序号 i（0 基）= 全书第 i+1 章；伤在第 i+1 章，复现行动在下一章
        let prev = &texts[i - 1];
        let cur = &texts[i];
        for s in sentences(prev) {
            let (hit_kw, _) = injury.iter().fold((0usize, 0usize), |(best, _), k| {
                if s.contains(k.as_str()) && k.len() > best {
                    (k.len(), 1)
                } else {
                    (best, 0)
                }
            });
            if hit_kw == 0 {
                continue;
            }
            let extra = injury.iter().filter(|k| s.contains(k.as_str())).count();
            let (who, has_name) = match find_name_in_sentence(s, names) {
                Some(w) => (w, true),
                None => (String::new(), false),
            };
            if !has_name {
                continue;
            }
            // 下一章：同人有激烈行动（含名字的句子命中 action）且全书该章无恢复词
            let acts = sentences(cur)
                .into_iter()
                .filter(|cs| cs.contains(who.as_str()) && action.iter().any(|k| cs.contains(k.as_str())))
                .count();
            let recovered = recovery.iter().any(|k| cur.contains(k.as_str()));
            if acts > 0 && !recovered {
                out.push(LintFinding {
                    rule: RULE_BODY_STATE.into(),
                    character: Some(who),
                    chapter_idx: (i + 1) as u32,
                    evidence: vec![format!("第{}章：{}", i, s), format!("第{}章：伤后无恢复交代即激烈行动", i + 1)],
                    confidence: confidence(60, extra),
                });
                break; // 每章只报一条，避免刷屏
            }
        }
    }
    out
}

/// 规则 2 位置瞬移：人物状态表相邻两次更新（间隔 ≤2 章）位置不同且无移动过程
/// （位置字段直接来自 CharacterState.location；间隔 >2 章视为有赶路时间，不报）
pub fn lint_location_jump(states: &[CharacterState], rules: &LintRules) -> Vec<LintFinding> {
    let mut out = Vec::new();
    if !enabled(rules, RULE_LOCATION_JUMP) {
        return out;
    }
    let mut by_name: Vec<&CharacterState> = states.iter().filter(|s| s.updated_chapter > 0).collect();
    by_name.sort_by_key(|s| s.updated_chapter);
    for (i, cur) in by_name.iter().enumerate() {
        if i == 0 {
            continue;
        }
        let prev = by_name[i - 1];
        if prev.name != cur.name {
            continue;
        }
        let gap = cur.updated_chapter.saturating_sub(prev.updated_chapter);
        if gap == 0 || gap > 2 {
            continue;
        }
        let (a, b) = (prev.location.trim(), cur.location.trim());
        if a.is_empty() || b.is_empty() || a == b {
            continue;
        }
        out.push(LintFinding {
            rule: RULE_LOCATION_JUMP.into(),
            character: Some(cur.name.clone()),
            chapter_idx: cur.updated_chapter as u32,
            evidence: vec![
                format!("第{}章位置：{a}", prev.updated_chapter),
                format!("第{}章位置：{b}（间隔 {gap} 章，疑未交代移动）", cur.updated_chapter),
            ],
            confidence: 55,
        });
    }
    out
}

/// 规则 3 死亡复现：第 i 章某人「死了」，其后章节该人名再次出现在正常叙述中
/// （所在句命中 dead_excuse 词则豁免：回忆/尸体/梦境等）
///
/// v2.5（QA R1 修复）：
/// 1. 未然/否定形态（快死了 / 差点死了 / 假装死了 / 假死 …）不登记为死亡；
/// 2. 死亡句含多个登记人物名时，按「人物名与死因词的字符距离最近」判定死者，
///    避免把凶手（句首施事者）误登记为死者；evidence 列出句内全部命中名。
pub fn lint_dead_reappear(texts: &[String], names: &[String], rules: &LintRules) -> Vec<LintFinding> {
    let mut out = Vec::new();
    if !enabled(rules, RULE_DEAD_REAPPEAR) {
        return out;
    }
    let death = kw(rules, RULE_DEAD_REAPPEAR, &["死了", "身亡", "毙命", "气绝", "一命呜呼", "当场死亡"]);
    // 未然 / 否定 / 伪装死亡形态：所在子句含豁免词则该子句不登记死亡（QA P3-1：子句粒度豁免）
    let not_dead = kw(
        rules,
        "dead_not_yet",
        &[
            "快死了", "差点死", "差点儿死", "几乎死", "险些死", "没死", "未死", "不死",
            "假装死", "装死", "假死", "诈死", "佯死", "诈亡", "貌似死", "像是死", "仿佛死",
            "要死了", "命不该绝", "死里逃生", "未身亡", "差点身亡", "险些身亡",
        ],
    );
    // 死因核心词（用于在句内定位死者：与谁更近，谁就是被陈述死亡的人）
    let death_cause = kw(
        rules,
        "dead_cause",
        &[
            "毙命", "身亡", "毙", "亡", "殒", "卒", "气绝", "断气", "陨落", "阵亡", "遇害",
            "被杀", "刺死", "劈死", "斩死", "杀死", "毒死", "烧死", "溺死", "自尽", "自刎",
            "陨命", "丧命", "身死", "死亡",
        ],
    );
    let excuse = kw(
        rules,
        "dead_excuse",
        &["回忆", "幻象", "梦境", "尸体", "遗体", "灵位", "祭拜", "传闻", "生前", "残魂", "转世"],
    );

    for (i, text) in texts.iter().enumerate() {
        for s in sentences(text) {
            let hits: Vec<&String> = death.iter().filter(|k| s.contains(k.as_str())).collect();
            if hits.is_empty() {
                continue;
            }
            // 未然/否定/伪装形态：子句粒度豁免——触发词仅在含豁免词的子句出现则整句不登记；
            // 复合句（前假后真）中不含豁免词子句的触发词正常处理，不整句吞掉
            if !hits.iter().any(|k| trigger_survives(s, k, &not_dead)) {
                continue;
            }
            // 句内全部命中人物（保留出现顺序，用于 evidence）
            let found: Vec<(usize, String)> = find_all_names_in_sentence(s, names);
            if found.is_empty() {
                continue;
            }
            let all_names = found
                .iter()
                .map(|(_, n)| n.clone())
                .collect::<Vec<_>>()
                .join("、");
            let who = match pick_victim(s, &found, &death_cause) {
                Some(w) => w,
                None => continue,
            };
            // 其后章节找首次复现
            for (j, later) in texts.iter().enumerate().skip(i + 1) {
                for ls in sentences(later) {
                    if !ls.contains(who.as_str()) {
                        continue;
                    }
                    if excuse.iter().any(|k| ls.contains(k.as_str())) {
                        continue; // 回忆/尸体等上下文豁免
                    }
                    let extra = found
                        .iter()
                        .filter(|(_, n)| *n != who)
                        .map(|(_, n)| format!("（同句另见「{n}」，死因归属按与死因词最近者判定）"))
                        .collect::<Vec<_>>()
                        .join("");
                    out.push(LintFinding {
                        rule: RULE_DEAD_REAPPEAR.into(),
                        character: Some(who.clone()),
                        chapter_idx: (j + 1) as u32,
                        evidence: vec![
                            format!("第{}章：{}（句内人物：{}）{}", i + 1, s, all_names, extra),
                            format!("第{}章：{}", j + 1, ls),
                        ],
                        confidence: confidence(75, hits.len().saturating_sub(1)),
                    });
                    return out; // 一书一报，避免重复刷屏
                }
            }
        }
    }
    out
}

/// 规则 4 持有物突变：人物状态表中某物在较早更新存在、较晚更新消失，
/// 且期间章节正文未出现「丢失/交出/被夺」等交代词
pub fn lint_possession_shift(
    states: &[CharacterState],
    texts: &[String],
    rules: &LintRules,
) -> Vec<LintFinding> {
    let mut out = Vec::new();
    if !enabled(rules, RULE_POSSESSION_SHIFT) {
        return out;
    }
    let gone_words = ["丢失", "失去", "交出", "被夺", "被抢", "送人", "归还", "卖掉", "损毁", "遗落"];
    let mut by_name: Vec<&CharacterState> = states.iter().filter(|s| s.updated_chapter > 0).collect();
    by_name.sort_by_key(|s| s.updated_chapter);
    for (i, cur) in by_name.iter().enumerate() {
        for prev in by_name.iter().take(i) {
            if prev.name != cur.name {
                continue;
            }
            for item in &prev.possessions {
                let item = item.trim();
                if item.is_empty() || cur.possessions.iter().any(|p| p.trim() == item) {
                    continue;
                }
                // 扫描 (prev.updated_chapter, cur.updated_chapter] 的正文是否交代去向
                let from = prev.updated_chapter.min(texts.len()).saturating_sub(1);
                let to = cur.updated_chapter.min(texts.len());
                let explained = texts[from..to]
                    .iter()
                    .any(|t| t.contains(item) && gone_words.iter().any(|w| t.contains(w)));
                if !explained {
                    out.push(LintFinding {
                        rule: RULE_POSSESSION_SHIFT.into(),
                        character: Some(cur.name.clone()),
                        chapter_idx: cur.updated_chapter as u32,
                        evidence: vec![
                            format!("第{}章持有：{item}", prev.updated_chapter),
                            format!("第{}章持有清单已无该物，且期间正文未交代去向", cur.updated_chapter),
                        ],
                        confidence: 50,
                    });
                    break;
                }
            }
        }
    }
    out
}

/// 规则 5 身份漂移：同一句中出现同一人物名 + 两个不同的身份头衔词（如「宗主」与「弟子」同句）
pub fn lint_identity_drift(texts: &[String], names: &[String], rules: &LintRules) -> Vec<LintFinding> {
    let mut out = Vec::new();
    if !enabled(rules, RULE_IDENTITY_DRIFT) {
        return out;
    }
    let titles = kw(
        rules,
        RULE_IDENTITY_DRIFT,
        &["宗主", "长老", "弟子", "前辈", "晚辈", "掌门", "侍从", "刺客", "皇帝", "平民"],
    );
    for (i, text) in texts.iter().enumerate() {
        for s in sentences(text) {
            let who = match find_name_in_sentence(s, names) {
                Some(w) => w,
                None => continue,
            };
            let hit: Vec<&String> = titles.iter().filter(|t| s.contains(t.as_str())).collect();
            if hit.len() >= 2 {
                out.push(LintFinding {
                    rule: RULE_IDENTITY_DRIFT.into(),
                    character: Some(who),
                    chapter_idx: (i + 1) as u32,
                    evidence: vec![format!("第{}章：{}", i + 1, s)],
                    confidence: confidence(45, hit.len() - 2),
                });
            }
        }
    }
    out
}

/// 规则 6 伏笔时间线冲突（可降级 P2）：
/// - resolved_chapter < plant_chapter（回收早于埋设）
/// - due_chapter 已过（≤ 全书最后一章）但状态仍 planted（超期未回收）
pub fn lint_foreshadow_timeline(story: &Story, total_chapters: usize, rules: &LintRules) -> Vec<LintFinding> {
    let mut out = Vec::new();
    if !enabled(rules, RULE_FORESHADOW_TIMELINE) {
        return out;
    }
    for f in &story.foreshadows {
        if let Some(resolved) = f.resolved_chapter {
            if f.plant_chapter > 0 && resolved < f.plant_chapter {
                out.push(LintFinding {
                    rule: RULE_FORESHADOW_TIMELINE.into(),
                    character: None,
                    chapter_idx: resolved,
                    evidence: vec![format!(
                        "伏笔《{}》埋设于第{}章，回收登记在第{}章（回收早于埋设）",
                        f.title, f.plant_chapter, resolved
                    )],
                    confidence: 85,
                });
            }
        }
        if f.status == crate::types::FS_PLANTED {
            if let Some(due) = f.due_chapter {
                if total_chapters > 0 && due <= total_chapters as u32 && f.resolved_chapter.is_none() {
                    out.push(LintFinding {
                        rule: RULE_FORESHADOW_TIMELINE.into(),
                        character: None,
                        chapter_idx: due,
                        evidence: vec![format!(
                            "伏笔《{}》期望第{}章回收，全书共{}章，状态仍为 planted（超期未回收）",
                            f.title, due, total_chapters
                        )],
                        confidence: 60,
                    });
                }
            }
        }
    }
    out
}

/* ---------- 编排与命令 ---------- */

/// 全书 lint 编排：读 story + 全部章节正文 → 各规则扫描 → 合并（按 chapterIdx 升序）
pub fn lint_book_core(data_dir: &Path, book_id: &str, rules: &LintRules) -> Result<Vec<LintFinding>, String> {
    let story = storage::load_story_from(data_dir, book_id)?;
    // 全书序号 → 正文（缺失文件降级为空串，不报错）
    let texts: Vec<String> = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .map(|c| {
            std::fs::read_to_string(storage::chapter_file(data_dir, book_id, &c.id)).unwrap_or_default()
        })
        .collect();
    if texts.is_empty() {
        return Err("没有可筛查的章节".into());
    }
    let total = texts.len();
    let names = collect_names(&story);
    let mut findings = Vec::new();
    findings.extend(lint_body_state(&texts, &names, rules));
    findings.extend(lint_location_jump(&story.character_states, rules));
    findings.extend(lint_dead_reappear(&texts, &names, rules));
    findings.extend(lint_possession_shift(&story.character_states, &texts, rules));
    findings.extend(lint_identity_drift(&texts, &names, rules));
    findings.extend(lint_foreshadow_timeline(&story, total, rules));
    findings.sort_by(|a, b| a.chapter_idx.cmp(&b.chapter_idx).then(a.rule.cmp(&b.rule)));
    Ok(findings)
}

#[tauri::command]
pub fn lint_book(state: State<'_, AppState>, book_id: String) -> Result<Vec<LintFinding>, String> {
    let dir = state.data_dir();
    let rules = load_lint_rules(&dir);
    lint_book_core(&dir, &book_id, &rules)
}

/// 按项 AI 复核：单次 LLM 调用，把可疑项 + 相关章节片段交给模型判断真伪，返回结论文本。
/// 用户按项显式触发，无独立 token 槽位（单次短调用，取消走前端提示）。
#[tauri::command]
pub async fn lint_ai_review(
    state: State<'_, AppState>,
    book_id: String,
    finding: LintFinding,
) -> Result<String, String> {
    let dir = state.data_dir();
    let config = crate::llm::load_config_file(&state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let story = storage::load_story_from(&dir, &book_id)?;
    // 取可疑章节及其前一章正文片段作上下文（各截 2000 字）
    let ctx = chapter_context(&dir, &book_id, &story, finding.chapter_idx, 2000);
    let (system, user, max_tokens) =
        crate::prompt::lint_review_prompt(&story.title, &finding, &ctx);
    let usage = crate::llm::UsageCtx::new(&dir, &book_id, "lint_review", Some(finding.chapter_idx));
    crate::llm::call_model(&config, &system, &user, max_tokens, None, Some(&usage)).await
}

/// 取第 idx 章（全书序号 1 起）与前一章的正文片段
fn chapter_context(data_dir: &Path, book_id: &str, story: &Story, idx: u32, limit: usize) -> String {
    let chapters: Vec<&crate::types::ChapterMeta> =
        story.volumes.iter().flat_map(|v| v.chapters.iter()).collect();
    let pos = (idx as usize).saturating_sub(1).min(chapters.len());
    let mut parts = Vec::new();
    if pos > 0 {
        let prev = chapters[pos - 1];
        let text = std::fs::read_to_string(storage::chapter_file(data_dir, book_id, &prev.id))
            .unwrap_or_default();
        parts.push(format!("第{}章《{}》（前文）：{}", pos, prev.title, text.chars().take(limit).collect::<String>()));
    }
    if let Some(cur) = chapters.get(pos) {
        let text = std::fs::read_to_string(storage::chapter_file(data_dir, book_id, &cur.id))
            .unwrap_or_default();
        parts.push(format!("第{}章《{}》（可疑章）：{}", pos + 1, cur.title, text.chars().take(limit).collect::<String>()));
    }
    parts.join("\n\n")
}

/* ---------- 单元测试（纯函数，无网络） ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CharacterState, ForeshadowItem, OutlineItem};

    fn rules_on() -> LintRules {
        default_rules()
    }

    fn rules_off(id: &str) -> LintRules {
        let mut r = default_rules();
        r.enabled.insert(id.to_string(), false);
        r
    }

    fn name(n: &str) -> String {
        n.to_string()
    }

    fn text(s: &str) -> String {
        s.to_string()
    }

    fn finding_of(f: &LintFinding) -> (&str, u32) {
        (f.rule.as_str(), f.chapter_idx)
    }

    /* ----- sentences / find_name_in_sentence ----- */

    #[test]
    fn test_sentences_split_and_trim() {
        let s = sentences("第一句。第二句！第三句？\n第四句");
        assert_eq!(s, vec!["第一句", "第二句", "第三句", "第四句"]);
        assert!(sentences("   ").is_empty(), "纯空白应过滤");
    }

    #[test]
    fn test_find_name_prefers_longest() {
        let names = vec![name("林"), name("林惊尘"), name("苏瑶")];
        assert_eq!(find_name_in_sentence("林惊尘拔剑", &names).as_deref(), Some("林惊尘"));
        assert_eq!(find_name_in_sentence("苏瑶笑了", &names).as_deref(), Some("苏瑶"));
        assert!(find_name_in_sentence("路人甲", &names).is_none());
    }

    #[test]
    fn test_collect_names_dedup_and_sort_by_len() {
        let mut story = Story { ..Default::default() };
        story.cards.push(crate::types::SettingCard {
            kind: "character".into(),
            title: "林惊尘".into(),
            aliases: vec!["尘哥".into(), "林惊尘".into()],
            ..Default::default()
        });
        story.character_states.push(CharacterState {
            name: "苏瑶".into(),
            ..Default::default()
        });
        let names = collect_names(&story);
        assert_eq!(names, vec!["林惊尘".to_string(), "尘哥".to_string(), "苏瑶".to_string()]);
    }

    /* ----- 规则 1 body_state ----- */

    #[test]
    fn test_body_state_detects_injury_then_action_without_recovery() {
        let texts = vec![
            text("林惊尘与魔教搏杀，身受重伤吐血。"),
            text("林惊尘飞奔追击敌人。"),
        ];
        let names = vec![name("林惊尘")];
        let out = lint_body_state(&texts, &names, &rules_on());
        assert_eq!(out.len(), 1);
        assert_eq!(finding_of(&out[0]), (RULE_BODY_STATE, 2));
        assert_eq!(out[0].character.as_deref(), Some("林惊尘"));
        assert!(out[0].evidence[0].contains("重伤"));
    }

    #[test]
    fn test_body_state_exempts_when_recovery_mentioned() {
        let texts = vec![
            text("林惊尘身受重伤。"),
            text("他服下丹药疗伤，伤势恢复了大半。随后林惊尘飞奔追击。"),
        ];
        let names = vec![name("林惊尘")];
        assert!(lint_body_state(&texts, &names, &rules_on()).is_empty(), "有恢复交代不应报");
    }

    #[test]
    fn test_body_state_respects_switch_and_custom_keywords() {
        let texts = vec![text("林惊尘身受重伤。"), text("林惊尘飞奔。")];
        let names = vec![name("林惊尘")];
        assert!(lint_body_state(&texts, &names, &rules_off(RULE_BODY_STATE)).is_empty(), "规则关闭不报");
        // 自定义关键词覆盖
        let mut r = default_rules();
        r.keywords
            .insert(RULE_BODY_STATE.to_string(), vec!["石化".to_string()]);
        r.keywords
            .insert("body_action".to_string(), vec!["行走".to_string()]);
        let texts2 = vec![text("林惊尘被石化。"), text("林惊尘行走如常。")];
        let out = lint_body_state(&texts2, &names, &r);
        assert_eq!(out.len(), 1, "自定义关键词应生效");
    }

    /* ----- 规则 2 location_jump ----- */

    #[test]
    fn test_location_jump_detects_adjacent_state_conflict() {
        let states = vec![
            CharacterState { name: "林惊尘".into(), location: "青云宗".into(), updated_chapter: 3, ..Default::default() },
            CharacterState { name: "林惊尘".into(), location: "南海之滨".into(), updated_chapter: 5, ..Default::default() },
        ];
        let out = lint_location_jump(&states, &rules_on());
        assert_eq!(out.len(), 1);
        assert_eq!(finding_of(&out[0]), (RULE_LOCATION_JUMP, 5));
        assert!(out[0].evidence[0].contains("青云宗"));
    }

    #[test]
    fn test_location_jump_ignores_far_gap_same_place_and_disabled() {
        let mk = |loc: &str, ch: usize| CharacterState {
            name: "林".into(),
            location: loc.into(),
            updated_chapter: ch,
            ..Default::default()
        };
        // 间隔 3 章 → 有赶路时间，不报
        let states = vec![mk("北城", 1), mk("南城", 4)];
        assert!(lint_location_jump(&states, &rules_on()).is_empty());
        // 同地点不报
        let states = vec![mk("北城", 1), mk("北城", 2)];
        assert!(lint_location_jump(&states, &rules_on()).is_empty());
        // 规则关闭不报
        let states = vec![mk("北城", 1), mk("南城", 2)];
        assert!(lint_location_jump(&states, &rules_off(RULE_LOCATION_JUMP)).is_empty());
        // 手动录入（updated_chapter=0）不参与
        let states = vec![mk("北城", 0), mk("南城", 0)];
        assert!(lint_location_jump(&states, &rules_on()).is_empty());
    }

    /* ----- 规则 3 dead_reappear ----- */

    #[test]
    fn test_dead_reappear_detects_living_action_after_death() {
        let texts = vec![
            text("魔尊林惊尘当场死亡。"),
            text("众人祭拜他的灵位。"),
            text("林惊尘一掌拍碎了山门。"),
        ];
        let names = vec![name("林惊尘")];
        let out = lint_dead_reappear(&texts, &names, &rules_on());
        assert_eq!(out.len(), 1, "豁免句后仍复现应报一条");
        assert_eq!(finding_of(&out[0]), (RULE_DEAD_REAPPEAR, 3));
        assert!(out[0].evidence[0].contains("当场死亡"));
    }

    #[test]
    fn test_dead_reappear_exempt_in_memory_context_and_disabled() {
        let texts = vec![text("林惊尘死了。"), text("众人回忆林惊尘的音容笑貌。")];
        let names = vec![name("林惊尘")];
        assert!(lint_dead_reappear(&texts, &names, &rules_on()).is_empty(), "仅回忆提及不报");
        let texts2 = vec![text("林惊尘死了。"), text("林惊尘又出手了。")];
        assert!(lint_dead_reappear(&texts2, &names, &rules_off(RULE_DEAD_REAPPEAR)).is_empty());
    }

    /// v2.5（QA R1 修复回归）：find_all_names_in_sentence 覆盖与顺序
    #[test]
    fn test_find_all_names_in_sentence_orders_and_dedups_overlap() {
        let names = vec![name("林惊尘"), name("赵无极"), name("林")];
        let got = find_all_names_in_sentence("林惊尘一剑将赵无极毙命于山门之下", &names);
        let flat: Vec<&str> = got.iter().map(|(_, n)| n.as_str()).collect();
        // 短名「林」被「林惊尘」覆盖剔除；按出现顺序
        assert_eq!(flat, vec!["林惊尘", "赵无极"], "实际：{flat:?}");
        assert_eq!(got[0].0, 0);
        assert_eq!(got[1].0, 6, "「赵无极」应在第 6 个字符偏移处");
        // 未命中名不出现
        let names2 = vec![name("张三")];
        assert!(find_all_names_in_sentence("林惊尘一剑将赵无极毙命", &names2).is_empty());
    }

    /// v2.5（QA R1 修复回归）：pick_victim 多人同句按死因词距离判定死者
    #[test]
    fn test_pick_victim_uses_death_cause_proximity() {
        let cause = vec!["毙命".to_string(), "身亡".to_string(), "杀死".to_string()];
        // 受事位（死因词之前紧邻）：赵无极是死者
        let s = "林惊尘一剑将赵无极毙命于山门之下";
        let found = find_all_names_in_sentence(s, &[name("林惊尘"), name("赵无极")]);
        assert_eq!(pick_victim(s, &found, &cause).as_deref(), Some("赵无极"));
        // 主谓位：赵无极杀死林惊尘 → 林惊尘是死者
        let s2 = "赵无极反手杀死林惊尘";
        let found2 = find_all_names_in_sentence(s2, &[name("林惊尘"), name("赵无极")]);
        assert_eq!(pick_victim(s2, &found2, &cause).as_deref(), Some("林惊尘"));
        // 单人句直接取该人
        let found3 = vec![(0usize, "林惊尘".to_string())];
        assert_eq!(pick_victim("林惊尘身亡", &found3, &cause).as_deref(), Some("林惊尘"));
    }

    /// v2.5（QA R1 修复回归）：否定/未然形态整句跳过，不产生 finding
    #[test]
    fn test_dead_reappear_negation_forms_skip_whole_sentence() {
        let names = vec![name("林惊尘")];
        for neg in ["林惊尘快死了。", "林惊尘差点死了。", "林惊尘假装死了。", "林惊尘诈死脱身。"] {
            let texts = vec![text(neg), text("林惊尘提剑再战。")];
            assert!(
                lint_dead_reappear(&texts, &names, &rules_on()).is_empty(),
                "「{neg}」不应登记死亡"
            );
        }
        // 正常死亡句仍检出（确保未误伤正例）
        let texts = vec![text("林惊尘当场死亡。"), text("林惊尘推门而入。")];
        assert_eq!(lint_dead_reappear(&texts, &names, &rules_on()).len(), 1);
    }

    /// v2.5.1（QA P3-1 回归）：前假后真复合句按子句豁免——后真子句仍登记死亡
    #[test]
    fn test_dead_reappear_compound_false_then_true_still_registers() {
        let names = vec![name("林惊尘")];
        // 子句 1「假装死了」豁免；子句 2「其实这次是真的死了」无豁免词 → 死亡成立
        let texts = vec![
            text("林惊尘在乱军中假装死了，可这次他是真的死了。"),
            text("次日林惊尘大摇大摆进城。"),
        ];
        let out = lint_dead_reappear(&texts, &names, &rules_on());
        assert_eq!(out.len(), 1, "前假后真复合句应仍登记死亡：{out:?}");
        assert_eq!(out[0].character.as_deref(), Some("林惊尘"));
        assert_eq!(out[0].chapter_idx, 2);
    }

    /// v2.5.1（QA P3-1 回归）：纯假死句（全部子句含豁免）不登记死亡
    #[test]
    fn test_dead_reappear_pure_fake_death_not_registered() {
        let names = vec![name("林惊尘")];
        // 单子句假死
        let texts = vec![text("林惊尘假装死了。"), text("林惊尘起身拍土。")];
        assert!(lint_dead_reappear(&texts, &names, &rules_on()).is_empty());
        // 多子句且每处触发都带豁免词
        let texts2 = vec![text("林惊尘假装死了，又诈死一次。"), text("林惊尘扬长而去。")];
        assert!(lint_dead_reappear(&texts2, &names, &rules_on()).is_empty());
        // 反向：任一子句含触发词且无豁免 → 登记
        let texts3 = vec![text("林惊尘假装死了，敌军竟信了。"), text("林惊尘翻墙而逃。")];
        assert!(lint_dead_reappear(&texts3, &names, &rules_on()).is_empty(), "「敌军竟信了」不含触发词，不构成死亡");
    }

    /// v2.5.1（QA P3-2 回归）：dead_cause 含「死亡」，纯「XX 死亡」句按距离归因死者
    #[test]
    fn test_dead_cause_contains_plain_death_word() {
        let rules = rules_on();
        let cause = rules.keywords.get("dead_cause").expect("dead_cause 关键词表存在");
        assert!(cause.iter().any(|k| k == "死亡"), "dead_cause 应包含「死亡」");
        // 「林惊尘亲眼看着赵无极死亡」：赵无极离死因词更近 → 赵无极是死者
        let s = "林惊尘亲眼看着赵无极死亡";
        let found = find_all_names_in_sentence(s, &[name("林惊尘"), name("赵无极")]);
        assert_eq!(pick_victim(s, &found, cause).as_deref(), Some("赵无极"));
    }

    /// v2.5（QA R1 修复回归）：死者复现 finding 的 evidence 带完整句与句内全部人物
    #[test]
    fn test_dead_reappear_evidence_contains_all_names_in_sentence() {
        let names = vec![name("林惊尘"), name("赵无极")];
        // 赵无极（死者）第 3 章复现
        let texts = vec![
            text("林惊尘一剑将赵无极毙命于山门之下。"),
            text("林惊尘随后飞奔离开。"),
            text("赵无极竟然提刀追来。"),
        ];
        let out = lint_dead_reappear(&texts, &names, &rules_on());
        assert_eq!(out.len(), 1, "应只报赵无极一条：{out:?}");
        assert_eq!(out[0].character.as_deref(), Some("赵无极"));
        assert_eq!(out[0].chapter_idx, 3);
        assert!(
            out[0].evidence[0].contains("林惊尘一剑将赵无极毙命于山门之下"),
            "evidence 应含完整原句：{:?}",
            out[0].evidence
        );
        assert!(out[0].evidence[0].contains("林惊尘、赵无极"), "evidence 应列出句内全部人物");
    }

    /* ----- 规则 4 possession_shift ----- */

    #[test]
    fn test_possession_shift_detects_unexplained_disappearance() {
        let states = vec![
            CharacterState {
                name: "苏瑶".into(),
                possessions: vec!["寒玉簪".into()],
                updated_chapter: 2,
                ..Default::default()
            },
            CharacterState {
                name: "苏瑶".into(),
                possessions: vec![],
                updated_chapter: 4,
                ..Default::default()
            },
        ];
        let texts = vec![text("a"), text("a"), text("a"), text("a")];
        let out = lint_possession_shift(&states, &texts, &rules_on());
        assert_eq!(out.len(), 1);
        assert_eq!(finding_of(&out[0]), (RULE_POSSESSION_SHIFT, 4));
        assert!(out[0].evidence[0].contains("寒玉簪"));
    }

    #[test]
    fn test_possession_shift_exempt_when_explained() {
        let states = vec![
            CharacterState {
                name: "苏瑶".into(),
                possessions: vec!["寒玉簪".into()],
                updated_chapter: 2,
                ..Default::default()
            },
            CharacterState { name: "苏瑶".into(), possessions: vec![], updated_chapter: 4, ..Default::default() },
        ];
        let texts = vec![text("x"), text("寒玉簪在混战中被夺走了"), text("x"), text("x")];
        assert!(lint_possession_shift(&states, &texts, &rules_on()).is_empty(), "正文有交代不报");
    }

    /* ----- 规则 5 identity_drift ----- */

    #[test]
    fn test_identity_drift_detects_conflicting_titles_same_sentence() {
        let texts = vec![text("林惊尘身为宗主却自居弟子。"), text("林惊尘是长老。")];
        let names = vec![name("林惊尘")];
        let out = lint_identity_drift(&texts, &names, &rules_on());
        assert_eq!(out.len(), 1);
        assert_eq!(finding_of(&out[0]), (RULE_IDENTITY_DRIFT, 1));
        // 单一头衔不报
        assert_eq!(lint_identity_drift(&texts[1..], &names, &rules_on()).len(), 0);
    }

    /* ----- 规则 6 foreshadow_timeline ----- */

    fn story_with_foreshadow(f: ForeshadowItem, total: usize) -> (Story, usize) {
        let mut story = Story { ..Default::default() };
        story.foreshadows.push(f);
        story.outline.push(OutlineItem::default());
        (story, total)
    }

    #[test]
    fn test_foreshadow_resolved_before_plant() {
        let f = ForeshadowItem {
            title: "生锈的钥匙".into(),
            plant_chapter: 10,
            status: crate::types::FS_RESOLVED.into(),
            resolved_chapter: Some(3),
            ..Default::default()
        };
        let (story, total) = story_with_foreshadow(f, 20);
        let out = lint_foreshadow_timeline(&story, total, &rules_on());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].chapter_idx, 3);
    }

    #[test]
    fn test_foreshadow_overdue_planted() {
        let f = ForeshadowItem {
            title: "旧约".into(),
            plant_chapter: 1,
            status: crate::types::FS_PLANTED.into(),
            due_chapter: Some(8),
            ..Default::default()
        };
        let (story, total) = story_with_foreshadow(f, 8);
        let out = lint_foreshadow_timeline(&story, total, &rules_on());
        assert_eq!(out.len(), 1, "due 已到但仍 planted 应报");
        assert!(out[0].evidence[0].contains("超期"));
        // 未到期不报
        let (story2, total2) = story_with_foreshadow(
            ForeshadowItem { title: "旧约".into(), plant_chapter: 1, status: crate::types::FS_PLANTED.into(), due_chapter: Some(9), ..Default::default() },
            8,
        );
        assert!(lint_foreshadow_timeline(&story2, total2, &rules_on()).is_empty());
    }

    /* ----- QA 边界补测：误报面与容错 ----- */

    /// 「死了」的否定/未然形态不应按死亡登记（否则后文正常复现全是误报）
    #[test]
    fn test_dead_reappear_negative_forms_not_death() {
        let names = vec![name("林惊尘")];
        // 快死了（未死）→ 后文出现不应报
        let texts = vec![text("林惊尘中了剧毒，眼看快死了。"), text("林惊尘服下解药站了起来。")];
        let out = lint_dead_reappear(&texts, &names, &rules_on());
        assert!(
            out.iter().all(|f| f.character.as_deref() != Some("林惊尘")),
            "「快死了」不应登记为死亡，实际：{:?}",
            out
        );
        // 假装死了 → 后文复现不报
        let texts2 = vec![text("林惊尘在乱军中假装死了。"), text("次日林惊尘大摇大摆进城。")];
        assert!(lint_dead_reappear(&texts2, &names, &rules_on()).is_empty(), "「假装死了」不应按死亡登记");
        // 差点死了 → 不报
        let texts3 = vec![text("林惊尘差点死了。"), text("林惊尘挥剑再战。")];
        assert!(lint_dead_reappear(&texts3, &names, &rules_on()).is_empty());
    }

    /// 死亡句中同时出现凶手名与死者名时，登记对象应为死者而非凶手
    #[test]
    fn test_dead_reappear_killer_vs_victim_attribution() {
        let names = vec![name("林惊尘"), name("赵无极")];
        // 第 1 章：林惊尘（凶手）杀死赵无极（死者）；第 2 章林惊尘正常行动
        let texts = vec![
            text("林惊尘一剑将赵无极毙命于山门之下。"),
            text("林惊尘随后飞奔离开。"),
        ];
        let out = lint_dead_reappear(&texts, &names, &rules_on());
        let wrong = out.iter().any(|f| f.character.as_deref() == Some("林惊尘"));
        assert!(!wrong, "不应把凶手林惊尘登记为死者，实际：{:?}", out);
    }

    /// lint_rules.json 非法 JSON：容错回落全默认（不 panic、不半覆盖）
    #[test]
    fn test_load_lint_rules_invalid_json_returns_defaults() {
        let dir = std::env::temp_dir().join(format!("nw-lint-bad-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("lint_rules.json"), r#"{"enabled":{"body_state": "not-a-bool"#).unwrap();
        let rules = load_lint_rules(&dir);
        assert_eq!(*rules.enabled.get(RULE_BODY_STATE).unwrap(), true, "非法 JSON 应回落默认启用");
        assert_eq!(*rules.enabled.get(RULE_DEAD_REAPPEAR).unwrap(), true);
        assert!(rules.keywords.get(RULE_BODY_STATE).unwrap().contains(&"重伤".to_string()), "关键词回落默认");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /* ----- load_lint_rules：配置覆盖与回落 ----- */

    #[test]
    fn test_load_lint_rules_missing_file_returns_defaults() {
        let dir = std::env::temp_dir().join(format!("nw-lint-missing-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let rules = load_lint_rules(&dir);
        assert_eq!(*rules.enabled.get(RULE_BODY_STATE).unwrap(), true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_load_lint_rules_overrides_merge_key_level() {
        let dir = std::env::temp_dir().join(format!("nw-lint-cfg-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lint_rules.json"),
            r#"{"enabled":{"dead_reappear":false},"keywords":{"body_state":["石化"]}}"#,
        )
        .unwrap();
        let rules = load_lint_rules(&dir);
        assert_eq!(*rules.enabled.get(RULE_DEAD_REAPPEAR).unwrap(), false, "开关键级覆盖");
        assert_eq!(*rules.enabled.get(RULE_BODY_STATE).unwrap(), true, "未提及的键回落默认");
        assert_eq!(rules.keywords.get(RULE_BODY_STATE).unwrap(), &vec!["石化".to_string()]);
        assert!(!rules.keywords.get(RULE_DEAD_REAPPEAR).unwrap().is_empty(), "未提及的关键词回落默认");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
