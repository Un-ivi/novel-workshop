//! 各阶段 prompt 组装 + LLM JSON 容错解析 + 张力曲线/节拍器（确定性算法，与前端 shared/algorithms.ts 同公式）

use serde_json::Value;

use crate::types::{AiRequest, CritiqueReport, OutlineItem, Story};

/* ---------- JSON 容错解析：剥 ``` 围栏 → 正则提取首个 {...} → 降级纯文本 ---------- */

/// 剥掉 ```json ... ``` 围栏（同时去掉可能存在的 UTF-8 BOM）
pub fn strip_fence(text: &str) -> String {
    let t = text.trim().trim_start_matches('\u{feff}').trim();
    if t.starts_with("```") {
        let inner = t.trim_start_matches('`');
        // 去掉语言标记行（json / JSON）
        let inner = inner.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        let inner = inner.trim_start_matches('\n');
        return inner.trim_end_matches('`').trim().to_string();
    }
    t.to_string()
}

/// 提取首个平衡的 {...} 或 [...] 块（忽略引号内花括号干扰的简单处理已足够鲁棒）
fn extract_balanced(text: &str, open: char, close: char) -> Option<String> {
    let bytes: Vec<char> = text.chars().collect();
    let start = bytes.iter().position(|&c| c == open)?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    for i in start..bytes.len() {
        let c = bytes[i];
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' && in_string {
            escape = true;
            continue;
        }
        if c == '"' {
            in_string = !in_string;
            continue;
        }
        if !in_string {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(bytes[start..=i].iter().collect());
                }
            }
        }
    }
    None
}

/// LLM 输出 JSON 容错解析：直接 parse → 剥围栏 → 提取首个平衡块（对象或数组）→ 修尾逗号 → None
/// v4.7.11：GLM 等模型常把列表直接输出成根数组，旧实现只找 {...} 会丢掉整个数组；
/// 现在按文本中先出现的定界符决定优先提取对象还是数组，并容忍尾逗号。
pub fn parse_llm_json(text: &str) -> Option<Value> {
    let t = strip_fence(text);
    if let Ok(v) = serde_json::from_str::<Value>(&t) {
        return Some(v);
    }
    let mut candidates: Vec<(char, char)> = Vec::new();
    match (t.find('{'), t.find('[')) {
        (Some(o), Some(a)) if a < o => {
            candidates.push(('[', ']'));
            candidates.push(('{', '}'));
        }
        (Some(_), Some(_)) => {
            candidates.push(('{', '}'));
            candidates.push(('[', ']'));
        }
        (Some(_), None) => candidates.push(('{', '}')),
        (None, Some(_)) => candidates.push(('[', ']')),
        (None, None) => return None,
    }
    for (open, close) in candidates {
        if let Some(block) = extract_balanced(&t, open, close) {
            if let Ok(v) = serde_json::from_str::<Value>(&block) {
                return Some(v);
            }
            let repaired = repair_trailing_commas(&block);
            if let Ok(v) = serde_json::from_str::<Value>(&repaired) {
                return Some(v);
            }
        }
    }
    None
}

/// 去掉字符串外的尾逗号（`{"a":1,}` / `[1,2,]`），模型输出的常见小毛病
fn repair_trailing_commas(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut in_string = false;
    let mut escape = false;
    for (i, &c) in chars.iter().enumerate() {
        if escape {
            out.push(c);
            escape = false;
            continue;
        }
        if c == '\\' && in_string {
            out.push(c);
            escape = true;
            continue;
        }
        if c == '"' {
            in_string = !in_string;
            out.push(c);
            continue;
        }
        if !in_string && c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// 从 LLM JSON 中取列表：根数组直接返回；对象按候选 key 依次找第一个数组。
/// v4.7.11：治「模型返回裸数组但解析器只认 {"items":[...]}」导致的静默丢失。
pub fn value_list<'a>(v: &'a Value, keys: &[&str]) -> &'a [Value] {
    if let Some(a) = v.as_array() {
        return a;
    }
    for k in keys {
        if let Some(a) = v.get(*k).and_then(Value::as_array) {
            return a;
        }
    }
    &[]
}

/// v4.7.4：LLM 字段容错读取——模型常把人物档案/世界观输出成字符串数组或对象，
/// 直接 `as_str()` 会取不到导致整段内容丢失。这里统一折叠为可读文本。
pub fn field_text(v: &Value, key: &str) -> String {
    if let Some(found) = v.get(key) {
        let s = value_text(found);
        if !s.is_empty() {
            return s;
        }
    }
    // 兼容模型改写成 snake_case 的情况（characterSheet → character_sheet）
    let snake: String = key
        .chars()
        .fold(String::new(), |mut acc, c| {
            if c.is_ascii_uppercase() {
                acc.push('_');
                acc.push(c.to_ascii_lowercase());
            } else {
                acc.push(c);
            }
            acc
        });
    v.get(&snake).map(value_text).unwrap_or_default()
}

/// 把任意 JSON 值折叠成文本：字符串原样，数组换行拼接，对象「键：值」拼接。
pub fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Array(items) => items
            .iter()
            .map(value_text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(map) => map
            .iter()
            .map(|(k, val)| {
                let t = value_text(val);
                if t.is_empty() {
                    k.clone()
                } else {
                    format!("{k}：{t}")
                }
            })
            .collect::<Vec<_>>()
            .join("；"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/* ---------- 张力曲线 / 节拍器（确定性，与前端同公式） ---------- */

pub const DEFAULT_BEAT_PROFILE: [f64; 4] = [0.3, 0.5, 0.9, 0.6];

/// expected(全书进度, 前章实际强度) → 0~10 期望强度
/// 进度按起承转合四段取节拍模板值，再向前章实际强度平滑收敛
pub fn expected_tension(progress: f64, prev_strength: f64, profile: &[f64]) -> f64 {
    let prof: Vec<f64> = if profile.len() == 4 { profile.to_vec() } else { DEFAULT_BEAT_PROFILE.to_vec() };
    let p = progress.clamp(0.0, 1.0);
    let section = ((p * 4.0).floor() as usize).min(3);
    let mut target = prof[section] * 10.0;
    if prev_strength > 0.0 {
        target = target * 0.7 + (prev_strength * 0.85).clamp(0.0, 10.0) * 0.3;
    }
    target.clamp(1.0, 10.0)
}

/* ---------- 编辑器模式 prompt（v1 移植：continue/polish/expand/test） ---------- */

pub type Message = (String, String);

/// 返回 (messages, max_tokens, temperature)
pub fn build_mode_messages(req: &AiRequest) -> (Vec<Message>, u32, f64) {
    let tail: String = req.text.chars().rev().take(3000).collect::<String>().chars().rev().collect();
    let sel: String = req.sel_text.clone().unwrap_or_default().chars().take(3000).collect();
    let injection = crate::inject::build_injection(
        req.constitution.as_deref().unwrap_or(""),
        req.cards.as_deref().unwrap_or(&[]),
        req.knowledge.as_deref().unwrap_or(&[]),
        2000,
    );
    let sel_len = sel.chars().count() as f64;
    // v4.3：选区指令（用户对这次改写提出的额外要求）
    let extra = req.instruction.as_deref().map(str::trim).filter(|s| !s.is_empty());
    match req.mode.as_str() {
        "polish" => (
            vec![(
                "system".into(),
                "你是中文小说润色助手。在不改变情节、人称与视角的前提下，润色给定文字：修正语病、增强画面感与节奏，长度与原文相当。只输出润色后的文字，不要任何解释。".into(),
            )],
            // v2.9.2：按选区长度动态定预算（原固定 1400 → 3000 字选区必被截断，
            // 而前端是「替换选区」，截断等于吞掉原文尾部）
            (sel_len * 1.6 + 200.0).min(8000.0) as u32,
            0.85,
        )
        .with_user(match extra {
            Some(x) => format!("请润色以下文字（额外要求：{x}）：\n\n{sel}"),
            None => format!("请润色以下文字：\n\n{sel}"),
        }),
        "expand" => (
            vec![(
                "system".into(),
                "你是中文小说扩写助手。将给定文字扩写为更详尽的版本（约原文 2-3 倍）：补充动作细节、环境描写与心理活动，保持情节与文风一致。只输出扩写后的文字，不要任何解释。".into(),
            )],
            (sel_len * 3.2 + 400.0).min(12000.0) as u32,
            0.85,
        )
        .with_user(match extra {
            Some(x) => format!("请扩写以下文字（额外要求：{x}）：\n\n{sel}"),
            None => format!("请扩写以下文字：\n\n{sel}"),
        }),
        "test" => (vec![("user".into(), "请只回复四个字：连接成功".into())], 16, 0.0)
            .with_user(String::new()),
        _ => {
            // continue（默认）
            // v4.3：卡文助手选中的剧情方向，作为本节续写的硬约束
            let direction = extra
                .map(|x| format!("\n\n本节续写必须沿着这个方向推进：{x}"))
                .unwrap_or_default();
            let system = format!(
                "你是一位专业的中文小说续写助手。请直接续写用户给出的正文：1) 紧承上文情节、文风与人称，自然衔接；2) 只输出续写的正文，不要重复已有内容，不要任何解释、标题或引号；3) 一次续写约 300-500 字，在情节有推进感处收笔。{}{}",
                if injection.is_empty() {
                    String::new()
                } else {
                    format!("\n\n以下是与当前正文相关的设定资料，续写必须严格遵守其中的人设、世界观与情节约定：\n\n{injection}")
                },
                direction
            );
            (
                vec![
                    ("system".into(), system),
                    ("user".into(), format!("书名《{}》，以下是正文末尾，请直接续写：\n\n{tail}", req.title)),
                ],
                1200,
                0.85,
            )
        }
    }
}

trait WithUser {
    fn with_user(self, user: String) -> (Vec<Message>, u32, f64);
}

impl WithUser for (Vec<Message>, u32, f64) {
    fn with_user(mut self, user: String) -> (Vec<Message>, u32, f64) {
        if !user.is_empty() {
            self.0.push(("user".into(), user));
        }
        self
    }
}

/* ---------- v3.2：创作地图（跨卷一致性参照） ---------- */

/// 故事圣经 + 全书大纲 + 本章所在卷的本卷大纲。
/// 注入 Plan/Draft/Critique 与审计，治长书跨卷跑偏。
pub fn canon_text(story: &Story, chapter_id: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let b = &story.bible;
    let bible = [
        (!b.logline.trim().is_empty()).then(|| format!("卖点：{}", b.logline.trim())),
        (!b.theme.trim().is_empty()).then(|| format!("主题：{}", b.theme.trim())),
        (!b.tone.trim().is_empty()).then(|| format!("基调：{}", b.tone.trim())),
        (!b.protagonist_arc.trim().is_empty()).then(|| format!("主角弧线：{}", b.protagonist_arc.trim())),
        (!b.world_rules.trim().is_empty()).then(|| format!("世界规则：{}", b.world_rules.trim())),
        (!b.main_conflict.trim().is_empty()).then(|| format!("核心冲突：{}", b.main_conflict.trim())),
        (!b.taboo.trim().is_empty()).then(|| format!("禁忌红线：{}", b.taboo.trim())),
        (!b.notes.trim().is_empty()).then(|| format!("备注：{}", b.notes.trim())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n");
    if !bible.is_empty() {
        parts.push(format!("【故事圣经】\n{bible}"));
    }
    if !story.book_outline.trim().is_empty() {
        parts.push(format!("【全书大纲】\n{}", story.book_outline.trim()));
    }
    if let Some(cid) = chapter_id {
        if let Some(v) = story.volumes.iter().find(|v| v.chapters.iter().any(|c| c.id == cid)) {
            if !v.outline.trim().is_empty() {
                parts.push(format!("【本卷大纲（{}）】\n{}", v.title, v.outline.trim()));
            }
        }
    }
    parts.join("\n\n")
}

/* ---------- 流水线各阶段 prompt ---------- */

/// 章纲规划阶段：输出 JSON {"beats":["节拍1",...],"hookType":"悬念反转|危机|谜团|情绪爆点","tensionTarget":n}
pub fn plan_stage(
    story: &Story,
    item: &OutlineItem,
    order: usize,
    summaries: &str,
    injection: &str,
    debt: &str,
    characters: &str,
    tension_target: f64,
) -> (String, String, u32) {
    let seed_brief = match &story.seed {
        Some(s) => format!(
            "核心设定：{}\n主角：{}\n世界观：{}\n核心冲突：{}\n基调：{}",
            s.premise, s.protagonist, s.world, s.conflict, s.tone
        ),
        None => String::new(),
    };
    let system = "你是小说章纲规划师。为指定章节规划细纲：3-6 个剧情节拍（每拍一句话，覆盖场景/冲突/推进），并指定本章末钩子类型与目标张力强度。只输出 JSON：{\"beats\":[\"节拍1\",\"节拍2\"],\"hookType\":\"悬念反转|危机|谜团|情绪爆点 之一\",\"tensionTarget\":数字0-10}，禁止任何其他文字。".to_string();
    let canon = canon_text(story, item.chapter_id.as_deref());
    let user = [
        format!("书名《{}》", story.title),
        seed_brief,
        (!story.constitution.is_empty()).then(|| format!("故事宪法：{}", story.constitution)).unwrap_or_default(),
        (!canon.is_empty()).then(|| format!("创作地图（跨卷一致性参照，必须遵守）：\n{canon}")).unwrap_or_default(),
        (!injection.is_empty()).then(|| format!("设定资料：\n{injection}")).unwrap_or_default(),
        (!summaries.is_empty()).then(|| format!("前情提要：\n{summaries}")).unwrap_or_default(),
        (!debt.is_empty()).then(|| format!("【伏笔债务告警】以下伏笔已超期，必须在本章或近期安排回收：\n{debt}")).unwrap_or_default(),
        // 人物状态机：紧邻伏笔债务注入，规划节拍时必须与人物当前位置/处境一致
        (!characters.is_empty()).then(|| format!("【人物当前状态】（每行：姓名｜位置｜状态｜携带｜情绪，规划时必须保持一致）：\n{characters}")).unwrap_or_default(),
        format!(
            "本章是第 {} 章《{}》，章纲要点：{}。\n节拍器目标强度：{tension_target:.1}（0-10，按全书节奏起承转合确定）。\n请规划本章细纲。",
            order + 1,
            item.title,
            item.summary
        ),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (system, user, 900)
}

/// 初稿阶段：1500-2500 字正文
pub fn draft_stage(
    story: &Story,
    item: &OutlineItem,
    order: usize,
    beats: &str,
    summaries: &str,
    injection: &str,
    memory: &str,
    tension_target: f64,
) -> (String, String, u32) {
    let seed_brief = match &story.seed {
        Some(s) => format!(
            "核心设定：{}\n主角：{}\n世界观：{}\n核心冲突：{}\n基调：{}",
            s.premise, s.protagonist, s.world, s.conflict, s.tone
        ),
        None => String::new(),
    };
    let system = format!(
        "你是中文小说作家。根据章纲细纲与资料写出本章正文。要求：直接输出正文（不要章节标题、解释或引号）；人物言行符合设定；情节完整推进并在结尾埋下钩子；篇幅 1500-2500 字；叙事张力目标 {tension_target:.1}/10。{}",
        if injection.is_empty() { String::new() } else { format!("\n\n以下设定资料必须严格遵守：\n\n{injection}") }
    );
    let canon = canon_text(story, item.chapter_id.as_deref());
    let user = [
        format!("书名《{}》", story.title),
        seed_brief,
        (!canon.is_empty()).then(|| format!("创作地图（跨卷一致性参照，必须遵守）：\n{canon}")).unwrap_or_default(),
        (!memory.is_empty()).then(|| format!("分层记忆（远→近）：\n{memory}")).unwrap_or_default(),
        (!summaries.is_empty()).then(|| format!("前情提要（前文剧情档案）：\n{summaries}")).unwrap_or_default(),
        (!beats.is_empty()).then(|| format!("本章细纲节拍：\n{beats}")).unwrap_or_default(),
        format!("本章是第 {} 章《{}》，剧情要点：{}\n请写出本章正文。", order + 1, item.title, item.summary),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (system, user, 4000)
}

/// v2.10：初稿截断后的续写 prompt——以已完成部分尾部为上文，要求"从最后一个完整句子之后接着写"。
/// max_tokens 与 draft_stage 一致；用量 stage 由调用方记为 draft_continue
pub fn draft_continue_stage(story: &Story, item: &OutlineItem, order: usize, head_tail: &str, injection: &str) -> (String, String, u32) {
    let system = format!(
        "你是中文小说作家。下面是第 {} 章《{}》写到一半的正文，因长度限制被截断。请**从最后一句完整句子之后无缝接着写**，直到本章自然收尾（结尾埋下钩子）。只输出续写部分，不要重复已有内容，不要任何解释或标题。{}",
        order + 1,
        item.title,
        if injection.is_empty() { String::new() } else { format!("\n\n以下设定资料必须严格遵守：\n\n{injection}") }
    );
    let user = format!(
        "书名《{}》\n剧情要点：{}\n\n已写好的开头（可能在中途截断）：\n\n{head_tail}\n\n请直接接着写完本章。",
        story.title, item.summary
    );
    (system, user, 4000)
}

/// v4.3：初稿偏短时的补写 prompt——不是被截断，而是模型写得太短就收了尾。
/// 以已写正文的结尾为上文，要求继续推进情节、补足细节，把全章写到目标字数。
pub fn draft_extend_stage(
    story: &Story,
    item: &OutlineItem,
    order: usize,
    written_tail: &str,
    injection: &str,
    current_words: u64,
    target_words: u64,
) -> (String, String, u32) {
    let need = target_words.saturating_sub(current_words);
    let system = format!(
        "你是中文小说作家。第 {} 章《{}》目前只写了约 {} 字，篇幅明显不足（目标 {} 字以上）。请从最后一句之后继续写：承接现有情节，补充场景、动作、对话与心理描写，把本章推进到自然收尾并埋下钩子。只输出续写部分，不要重复已有内容，不要任何解释或标题，也不要另起一章。{}",
        order + 1,
        item.title,
        current_words,
        target_words,
        if injection.is_empty() { String::new() } else { format!("\n\n以下设定资料必须严格遵守：\n\n{injection}") }
    );
    let user = format!(
        "书名《{}》\n剧情要点：{}\n至少还需补足约 {} 字。\n\n已写正文的结尾：\n\n{}\n\n请直接接着往下写。",
        story.title, item.summary, need, written_tail
    );
    (system, user, 4000)
}

/// v2.10：拼接续写结果——按句末标点对齐去重叠（纯函数）。
/// 规则：取 head 尾部与 tail 头部，找最长公共子串（≥8 字且含句末标点），
/// 找到则去重拼接；找不到则把 head 最后一个未闭合片段去掉再拼（避免"半句+完整句"硬接）。
/// 模型偶尔会在续写开头复述截断处最后半句，直接拼会产生重复
pub fn join_tail(head: &str, tail: &str) -> String {
    const PUNCT: &[char] = &['。', '！', '？', '…', '.', '!', '?', '」', '”', '"', '\''];
    let h = head.trim_end();
    let t = tail.trim_start();
    let h_chars: Vec<char> = h.chars().collect();
    let t_chars: Vec<char> = t.chars().collect();
    let h_len = h_chars.len();
    if h_len == 0 {
        return t.to_string();
    }
    if t_chars.is_empty() {
        return h.to_string();
    }
    let max_anchor = 120.min(h_len);
    let probe: String = t_chars.iter().take(200).collect();
    // 从最长的 head 尾部片段往短了试：tail 开头包含它、且片段含句末标点 → 视为模型复述了截断处
    for anchor_len in (8..=max_anchor).rev() {
        let start = h_len - anchor_len;
        let frag: String = h_chars[start..].iter().collect();
        if !frag.chars().any(|c| PUNCT.contains(&c)) {
            continue;
        }
        if let Some(pos) = probe.find(&frag) {
            let consumed: usize = probe[..pos + frag.len()].chars().count();
            let rest: String = t_chars.iter().skip(consumed).collect();
            return format!("{h}{}", rest.trim_start());
        }
    }
    // 无重叠：head 已完整收句 → 直接拼
    if h_chars.last().map(|c| PUNCT.contains(c)).unwrap_or(false) {
        return format!("{h}{t}");
    }
    // 无重叠且 head 尾部是半句：去掉最后一个句末标点之后的部分再拼（避免"半句+完整句"硬接）
    let cut = h_chars
        .iter()
        .rposition(|c| PUNCT.contains(c))
        .map(|p| p + 1)
        .unwrap_or(h_len);
    let kept: String = h_chars[..cut].iter().collect();
    format!("{}{}", kept.trim_end(), t)
}

/// 毒舌编辑阶段：对照设定/前情/创作地图输出问题清单
pub fn critique_stage(injection: &str, summaries: &str, content: &str, canon: &str) -> (String, String, u32) {
    let system = "你是毒舌编辑。请对照设定资料与前情，毫不留情地挑出本章初稿的问题：人设崩、时间线矛盾、剧情注水、口头禅重复用词、逻辑硬伤、节奏失衡。只输出 JSON：{\"issues\":[{\"kind\":\"人设崩|时间线矛盾|注水|口头禅|逻辑|节奏\",\"severity\":\"high|mid|low\",\"desc\":\"具体问题与位置，50字内\"}],\"verdict\":\"pass|fix\"}。问题严重必须修订时 verdict 为 fix，几乎无问题才 pass。禁止任何其他文字。".to_string();
    let user = [
        (!canon.is_empty()).then(|| format!("创作地图（跨卷一致性参照）：\n{canon}")).unwrap_or_default(),
        (!injection.is_empty()).then(|| format!("设定资料：\n{injection}")).unwrap_or_default(),
        (!summaries.is_empty()).then(|| format!("前情提要：\n{summaries}")).unwrap_or_default(),
        format!("本章初稿：\n{}", content.chars().take(6000).collect::<String>()),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    // v2.9.2：1200 → 2000（问题多的一章会让 issues 数组被截断，解析失败后 verdict 落回 pass，
    // 等于「审不了」被当成「没问题」而跳过修订）
    (system, user, 2000)
}

/// 修订阶段：问题清单驱动
pub fn revise_stage(content: &str, report: &CritiqueReport, round: u32, canon: &str) -> (String, String, u32) {
    let system = "你是小说修订作家。根据毒舌编辑的问题清单修订正文：逐条修复人设崩、时间线矛盾、注水、口头禅等问题，保持原有情节骨架、文风与篇幅（1500-2500 字）。只输出修订后的完整正文，不要任何解释或标题。".to_string();
    let issues = report
        .issues
        .iter()
        .enumerate()
        .map(|(i, it)| format!("{}. [{}]（{}）{}", i + 1, it.kind, it.severity, it.desc))
        .collect::<Vec<_>>()
        .join("\n");
    let user = [
        // v4.0.1（R-04）：创作地图进入修订链路，避免改稿时偏离故事圣经/全书大纲
        (!canon.is_empty()).then(|| format!("创作地图（跨卷一致性参照，必须遵守）：\n{canon}")).unwrap_or_default(),
        format!("第 {round} 轮修订。问题清单：\n{issues}"),
        format!("原稿：\n{}", content.chars().take(6000).collect::<String>()),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (system, user, 4000)
}

/// 章末钩子阶段：出 3 版结尾。style_hooks 为挂载风格卡的钩子写法规律
/// （v2.4，可为空——为空时不注入）。
pub fn hook_stage(item: &OutlineItem, hook_type: &str, content: &str, style_hooks: &str) -> (String, String, u32) {
    let system = "你是小说结尾设计师。为本章设计 3 版章末钩子（每版 80-150 字的结尾段落，可直接拼在正文后）：第 1 版扣住本章冲突的悬念反转，第 2 版制造迫近危机，第 3 版抛出谜团或情绪爆点。只输出 JSON：{\"hooks\":[\"版本1\",\"版本2\",\"版本3\"]}，禁止任何其他文字。".to_string();
    let hooks_block = (!style_hooks.trim().is_empty())
        .then(|| format!("【风格卡：模仿以下钩子写法规律】{}", style_hooks.trim()))
        .unwrap_or_default();
    let user = [
        (!hooks_block.is_empty()).then_some(hooks_block.clone()).unwrap_or_default(),
        format!(
            "章纲要点：{}\n指定钩子类型：{hook_type}\n正文结尾：\n{}",
            item.summary,
            content.chars().rev().take(1500).collect::<String>().chars().rev().collect::<String>()
        ),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (system, user, 900)
}

/// 摘要阶段：150-300 字剧情档案
pub fn summary_stage(title: &str, content: &str) -> (String, String, u32) {
    let system = "你是小说编辑。为给定章节生成 150-300 字剧情档案：本章发生的事件、人物状态变化、埋下或回收的伏笔。只输出档案正文，不要标题和解释。".to_string();
    let user = format!("章节《{title}》正文：\n{}", content.chars().take(4000).collect::<String>());
    (system, user, 600)
}

/// v4.4：卷摘要阶段——把本卷各章剧情档案压缩成卷级记忆（远层上下文）
pub fn volume_summary_stage(volume_title: &str, chapters: &str) -> (String, String, u32) {
    let system = "你是小说编辑。把本卷各章剧情档案压缩成 200-300 字的卷摘要：保留主线推进、关键转折、人物变化与尚未回收的伏笔。只输出摘要正文，不要标题和解释。".to_string();
    let user = format!(
        "卷名《{volume_title}》\n各章剧情档案：\n{}",
        chapters.chars().take(6000).collect::<String>()
    );
    (system, user, 500)
}

/// 伏笔识别阶段：输出 JSON
pub fn foreshadow_recognize_stage(title: &str, content: &str) -> (String, String, u32) {
    let system = "你是小说伏笔登记员。从本章正文中识别新埋下的伏笔（未解释的异常物件/对话暗示/身份疑点/未兑现的威胁等），每条给出标题、描述、触发关键词与期望回收章距离。只输出 JSON：{\"foreshadows\":[{\"title\":\"伏笔名(2-8字)\",\"desc\":\"埋设内容描述，50字内\",\"keywords\":[\"关键词1\",\"关键词2\"],\"dueAfter\":10}]}，dueAfter 为建议几章内回收（数字，默认10）。没有新伏笔输出 {\"foreshadows\":[]}。禁止任何其他文字。".to_string();
    let user = format!("章节《{title}》正文：\n{}", content.chars().take(5000).collect::<String>());
    (system, user, 900)
}

/// 人物状态提取阶段：对照当前状态表，提取本章结束时每个出场人物的状态
pub fn character_extract_stage(content: &str, current_states: &str) -> (String, String, u32) {
    let system = "你是小说人物状态记录员。对照当前人物状态表与本章正文，提取本章结束时每个出场人物的最新状态（人物状态机）。只输出 JSON：{\"characters\":[{\"name\":\"姓名\",\"aliases\":[\"别称1\",\"别称2\"],\"location\":\"本章结束时所在位置\",\"condition\":\"身体状况/处境（如受伤/被囚/自由/中毒）\",\"possessions\":[\"重要随身物品\"],\"emotion\":\"当前情绪\"}]}。只记录本章实际出场的人物；没有信息用空字符串或空数组；本章没有出场人物输出 {\"characters\":[]}。禁止任何其他文字。".to_string();
    let user = [
        (!current_states.is_empty())
            .then(|| format!("当前人物状态表：\n{current_states}"))
            .unwrap_or_default(),
        format!("本章正文：\n{}", content.chars().take(5000).collect::<String>()),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    // v2.9.2：900 → 1600（每人 ≈6 个英文键名 + 30~80 字值，出场 8 人以上原预算必截断，
    // 截断后解析失败会让「人物状态已更新」变成谎报）
    (system, user, 1600)
}

/// 全书一致性审计阶段（v2.2）：按批次喂正文 + 故事宪法 + 设定卡摘要 + 人物状态表 + 伏笔登记表，
/// 输出跨章问题清单 JSON
pub fn audit_stage(
    book_title: &str,
    constitution: &str,
    canon: &str,
    cards_text: &str,
    characters_text: &str,
    foreshadow_text: &str,
    batch_text: &str,
) -> (String, String, u32) {
    let system = "你是小说全书一致性审计员。请对照故事宪法、设定资料、人物当前状态表与伏笔登记表，审查给定批次章节正文中的跨章问题：人设矛盾（言行/性格/立场与设定或前文冲突）、时间线矛盾（日期顺序/时长/年龄对不上）、伏笔问题（埋了不收、收得突兀、与登记表不符）、设定矛盾（世界观/规则/地点前后不一致）、文风漂移（叙事视角或文风与前文明显断裂）。只输出 JSON：{\"issues\":[{\"chapterRefs\":[1,2],\"type\":\"人设|时间线|伏笔|设定矛盾|文风\",\"description\":\"问题描述 60 字内，写明涉及哪些章\",\"suggestion\":\"修改建议 60 字内\"}]}。chapterRefs 为问题涉及章节的全书序号（从 1 起）。没有问题输出 {\"issues\":[]}。禁止任何其他文字。".to_string();
    let user = [
        format!("书名《{book_title}》"),
        (!constitution.is_empty()).then(|| format!("故事宪法：{constitution}")).unwrap_or_default(),
        (!canon.is_empty()).then(|| format!("创作地图（故事圣经/全书大纲/本卷大纲）：\n{canon}")).unwrap_or_default(),
        (!cards_text.is_empty()).then(|| format!("设定资料摘要：\n{cards_text}")).unwrap_or_default(),
        (!characters_text.is_empty())
            .then(|| format!("人物当前状态表（每行：姓名｜位置｜状态｜携带｜情绪）：\n{characters_text}"))
            .unwrap_or_default(),
        (!foreshadow_text.is_empty()).then(|| format!("伏笔登记表（planted/due）：\n{foreshadow_text}")).unwrap_or_default(),
        format!("本批章节正文：\n{}", batch_text.chars().take(30000).collect::<String>()),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    // v2.9.2：2000 → 3000（8 章一批问题清单容易超 20 条，截断后整批 0 问题）
    (system, user, 3000)
}

/* ---------- v2.4 拆书分析（风格卡） ---------- */

/// 拆书单批 prompt：从一批正文提取风格要素 JSON
pub fn style_batch_prompt(book_title: &str, idx: usize, total: usize, batch: &str) -> (String, String, u32) {
    let system = "你是资深小说编辑，正在对一本书做拆书分析。从给定的正文片段中提取写作风格要素，只输出一个 JSON 对象，禁止任何其他文字或代码块标记：\
{\"structure\":\"情节结构规律（章节结构、开篇方式、节奏推进模板，100-200字）\",\"hooks\":\"钩子写法规律（开头钩子与章末悬念的设计套路，80-150字）\",\"characters\":\"人物塑造手法（如何立人：外貌/对话/动作/心理的运用方式，80-150字）\",\"prose\":\"文笔风格特征（句式、用词、修辞、叙事视角，80-150字）\",\"samples\":[\"最具代表性的原文片段1（50-150字，可直接摘抄）\",\"片段2\"]}".to_string();
    let user = format!(
        "书名《{book_title}》。以下是拆书片段（第 {idx}/{total} 批）：\n\n{}",
        batch.chars().take(8000).collect::<String>()
    );
    (system, user, 1500)
}

/// 拆书归并 prompt：把各批次要素汇总为一份风格卡。>8 批时先做两层预归并（每层 ≤8 份）。
pub fn style_reduce_prompt(book_title: &str, parts: &[serde_json::Value]) -> (String, String, u32) {
    let per: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(
                "批次{}：结构={}; 钩子={}; 人物={}; 文笔={}; 样章={}",
                i + 1,
                v["structure"].as_str().unwrap_or(""),
                v["hooks"].as_str().unwrap_or(""),
                v["characters"].as_str().unwrap_or(""),
                v["prose"].as_str().unwrap_or(""),
                v["samples"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" / ")).unwrap_or_default(),
            )
        })
        .collect();
    let system = "你是资深小说编辑。以下是同一本书各批次拆书纪要，请汇总为一份完整的写作风格卡，供作者模仿学习。只输出一个 JSON 对象，禁止任何其他文字：\
{\"structure\":\"全书情节结构规律总述（150-250字）\",\"hooks\":\"全书钩子写法规律总述（100-200字）\",\"characters\":\"人物塑造手法总述（100-200字）\",\"prose\":\"文笔风格特征总述（100-200字）\",\"samples\":[\"最具代表性的原文片段1\",\"片段2\",\"片段3（各50-150字，可直接摘抄）\"]}".to_string();
    let user = format!("书名《{book_title}》。各批次拆书纪要：\n\n{}", per.join("\n"));
    (system, user, 2000)
}

/// v4.6：参考书批次提取 prompt——在文风之外同时提取结构、剧情、人物档案、世界观。
pub fn reference_batch_prompt(
    book_title: &str,
    idx: usize,
    total: usize,
    batch: &str,
) -> (String, String, u32) {
    let system = "你是资深小说编辑，正在对一本参考书做深度拆解。从给定正文片段中同时提取写作风格与可借鉴的参考信息，只输出一个 JSON 对象，禁止任何其他文字或代码块标记：\
{\"structure\":\"本片段的结构与节奏手法（80-150字）\",\"hooks\":\"钩子与悬念手法（60-120字）\",\"characters\":\"人物塑造手法（60-120字）\",\"prose\":\"文笔特征（60-120字）\",\"plot\":\"本片段发生的剧情事件与推进（80-150字）\",\"characterSheet\":[\"人物1：姓名/身份/目标/性格/关系（30-80字）\",\"人物2：...\"],\"worldSetting\":\"本片段体现的世界观与关键设定（60-120字）\",\"outline\":\"本片段在全书结构中的位置与关键节点（60-120字）\",\"samples\":[\"代表性原文片段1\",\"片段2（各50-120字，可直接摘抄）\"]}\
。characterSheet 必须逐一列出本片段出场的所有重要人物，尤其是男女主、重要女性角色、主要反派与反复出场的配角（按重要性排序，至少 1 人；片段完全没有人物时输出空数组 []），不得省略该字段。"
        .to_string();
    let user = format!(
        "参考书《{book_title}》。以下是正文片段（第 {idx}/{total} 批）：\n\n{}",
        batch.chars().take(8000).collect::<String>()
    );
    (system, user, 2200)
}

/// v4.6：参考书归并 prompt——把各批纪要合并为完整参考书（保留关键人物、事件与结构节点）。
pub fn reference_reduce_prompt(book_title: &str, parts: &[serde_json::Value]) -> (String, String, u32) {
    let per: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(
                "批次{}：结构={}; 钩子={}; 人物手法={}; 文笔={}; 剧情={}; 人物档案={}; 世界观={}; 结构节点={}; 样章={}",
                i + 1,
                field_text(v, "structure"),
                field_text(v, "hooks"),
                field_text(v, "characters"),
                field_text(v, "prose"),
                field_text(v, "plot"),
                field_text(v, "characterSheet"),
                field_text(v, "worldSetting"),
                field_text(v, "outline"),
                value_text(&v["samples"]),
            )
        })
        .collect();
    let system = "你是资深小说编辑。以下是同一本参考书各批次的拆解纪要，请合并为一份完整参考书。要求：保留关键人物、核心事件与结构节点；同一人物/设定合并去重，信息冲突时取更具体者；只输出一个 JSON 对象，禁止任何其他文字：\
{\"structure\":\"全书结构与节奏手法总述（150-250字）\",\"hooks\":\"钩子与悬念手法总述（100-200字）\",\"characters\":\"人物塑造手法总述（100-200字）\",\"prose\":\"文笔风格总述（100-200字）\",\"plot\":\"剧情主线与关键事件（200-350字）\",\"characterSheet\":\"主要人物档案：每行一位，格式「姓名｜身份/阵营｜核心目标｜性格｜人物关系｜成长弧光」，合计400-700字\",\"worldSetting\":\"世界观与关键设定（150-250字）\",\"outline\":\"全书结构拆解：卷/章骨架与关键节点（150-300字）\",\"samples\":[\"代表性原文片段1\",\"片段2\",\"片段3（各50-150字）\"]}\
。characterSheet 必须基于各批人物档案合并去重后输出，覆盖男女主、核心配角、主要反派与反复出场的人物，不得只保留少数主角；不能为空（全书确实没有人物时除外），不得省略该字段。"
        .to_string();
    let user = format!("参考书《{book_title}》。各批次拆解纪要：\n\n{}", per.join("\n"));
    // v4.7.3：4000 token 容易被截断导致 JSON 解析失败，提到 6000
    (system, user, 6000)
}

/// 风格卡注入块（Draft 阶段）：结构 + 文笔 + 样章，约 800 token 以内。
/// v4.6：参考书额外注入结构拆解/剧情/人物档案/世界观（各字段硬截断，总长约 1500 token）。
/// 卡片缺省字段自动跳过；空卡片返回空串（不产生无效注入）。
pub fn stylecard_inject_block(card: &crate::types::StyleCard) -> String {
    let is_reference = card.kind == "reference"
        || !card.plot.trim().is_empty()
        || !card.character_sheet.trim().is_empty()
        || !card.world_setting.trim().is_empty()
        || !card.outline.trim().is_empty();
    let cut = |s: &str, max: usize| s.trim().chars().take(max).collect::<String>();
    let mut lines = Vec::new();
    lines.push(
        if is_reference {
            "【参考书：借鉴以下结构/剧情/人设，禁止照搬】"
        } else {
            "【风格卡：模仿以下写作风格】"
        }
        .to_string(),
    );
    let mut has_any = false;
    if is_reference {
        let sections: [(&str, &str, usize); 4] = [
            ("结构拆解", &card.outline, 240),
            ("剧情主线", &card.plot, 260),
            ("主要人物", &card.character_sheet, 260),
            ("世界观设定", &card.world_setting, 240),
        ];
        for (label, value, max) in sections {
            if !value.trim().is_empty() {
                lines.push(format!("{label}：{}", cut(value, max)));
                has_any = true;
            }
        }
    }
    if !card.structure.trim().is_empty() {
        lines.push(format!(
            "情节结构：{}",
            if is_reference { cut(&card.structure, 300) } else { card.structure.trim().to_string() }
        ));
        has_any = true;
    }
    if !card.prose.trim().is_empty() {
        lines.push(format!(
            "文笔风格：{}",
            if is_reference { cut(&card.prose, 300) } else { card.prose.trim().to_string() }
        ));
        has_any = true;
    }
    if !card.samples.is_empty() {
        let take_n = if is_reference { 2 } else { 3 };
        let max_chars = if is_reference { 150 } else { 200 };
        let samples: Vec<String> = card
            .samples
            .iter()
            .filter(|s| !s.trim().is_empty())
            .take(take_n)
            .map(|s| s.trim().chars().take(max_chars).collect())
            .collect();
        if !samples.is_empty() {
            lines.push(format!("范文片段（模仿其句式与用词）：\n{}", samples.join("\n———\n")));
            has_any = true;
        }
    }
    if has_any {
        lines.join("\n")
    } else {
        String::new()
    }
}

/* ---------- v2.6：共享世界观注入 ---------- */

/// 共享世界观注入项（调用方已按 story.sharedRefs 过滤排除项与缺失库）
#[derive(Debug, Clone)]
pub struct SharedWorldItem {
    /// 所属库名（注入时标注「[共享·库名]」）
    pub world_name: String,
    pub entry: crate::types::WorldEntry,
}

/// 共享世界观注入块：拼接在本书设定卡之后。
/// 规则：本书设定同名（标题或别名）覆盖 → 同名共享条目跳过注入；
/// 每条标注来源库名，提示模型这是只读共享设定（除非派生副本否则不修改）。
pub fn world_inject_block(book_cards: &[crate::types::SettingCard], shared: &[SharedWorldItem]) -> String {
    // 本书设定的名字集合（含别名），同名条目由本书覆盖
    let owned: Vec<String> = book_cards
        .iter()
        .flat_map(|c| std::iter::once(c.title.trim().to_string()).chain(c.aliases.iter().map(|a| a.trim().to_string())))
        .filter(|t| !t.is_empty())
        .collect();

    let mut lines = vec!["【共享世界观（只读，注入于本书设定之后；如与本书设定冲突以本书为准）】".to_string()];
    let mut has_any = false;
    for item in shared {
        let dup = owned.iter().any(|t| {
            t == item.entry.title.trim()
                || item.entry.aliases.iter().any(|a| a.trim() == t)
        });
        if dup {
            continue;
        }
        let mut seg = vec![format!("[共享·{}] {}", item.world_name, item.entry.title.trim())];
        if !item.entry.aliases.is_empty() {
            seg.push(format!("别名：{}", item.entry.aliases.join("、")));
        }
        for f in &item.entry.fields {
            if !f.label.trim().is_empty() {
                seg.push(format!("{}：{}", f.label.trim(), f.value.trim()));
            }
        }
        if let Some(n) = item.entry.notes.as_deref() {
            if !n.trim().is_empty() {
                seg.push(format!("备注：{}", n.trim()));
            }
        }
        lines.push(seg.join("｜"));
        has_any = true;
    }
    if has_any {
        lines.join("\n")
    } else {
        String::new()
    }
}

#[cfg(test)]
mod world_tests {
    use super::*;
    use crate::types::{CardField, SettingCard, WorldEntry, WE_CHARACTER, WE_LOCATION};

    fn entry(title: &str, aliases: Vec<&str>) -> WorldEntry {
        WorldEntry {
            id: format!("we_{}", title.len()),
            kind: WE_LOCATION.into(),
            title: title.into(),
            aliases: aliases.into_iter().map(String::from).collect(),
            fields: vec![CardField { label: "气候".into(), value: "常年多雨".into() }],
            notes: Some("南方港城".into()),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn test_world_inject_block_basic_format() {
        let shared = vec![SharedWorldItem {
            world_name: "东陆世界观".into(),
            entry: entry("临安城", vec!["安城"]),
        }];
        let block = world_inject_block(&[], &shared);
        assert!(block.contains("【共享世界观"));
        assert!(block.contains("[共享·东陆世界观] 临安城"));
        assert!(block.contains("别名：安城"));
        assert!(block.contains("气候：常年多雨"));
        assert!(block.contains("备注：南方港城"));
    }

    #[test]
    fn test_world_inject_same_title_overridden_by_book() {
        // 本书设定与共享条目同名 → 共享条目跳过注入（本书优先）
        let book_card = SettingCard { title: "临安城".into(), ..Default::default() };
        let shared = vec![SharedWorldItem {
            world_name: "东陆".into(),
            entry: entry("临安城", vec![]),
        }];
        assert_eq!(world_inject_block(&[book_card], &shared), "");
        // 别名同名同样覆盖
        let book_card = SettingCard { title: "别的东西".into(), aliases: vec!["安城".into()], ..Default::default() };
        let shared = vec![SharedWorldItem { world_name: "东陆".into(), entry: entry("临安城", vec!["安城"]) }];
        assert_eq!(world_inject_block(&[book_card], &shared), "");
    }

    #[test]
    fn test_world_inject_empty_returns_empty() {
        assert_eq!(world_inject_block(&[], &[]), "");
        // 有条目但全被覆盖 → 空
        let card = SettingCard { title: "临安城".into(), ..Default::default() };
        let shared = vec![SharedWorldItem { world_name: "x".into(), entry: entry("临安城", vec![]) }];
        assert_eq!(world_inject_block(&[card], &shared), "");
    }

    #[test]
    fn test_world_inject_multiple_entries_ordered() {
        let shared = vec![
            SharedWorldItem { world_name: "库A".into(), entry: entry("地点一", vec![]) },
            SharedWorldItem { world_name: "库B".into(), entry: WorldEntry { kind: WE_CHARACTER.into(), title: "人物二".into(), fields: vec![], notes: None, ..entry("人物二", vec![]) } },
        ];
        let block = world_inject_block(&[], &shared);
        assert!(block.contains("[共享·库A] 地点一"));
        assert!(block.contains("[共享·库B] 人物二"));
        let a = block.find("[共享·库A]").unwrap();
        let b = block.find("[共享·库B]").unwrap();
        assert!(a < b, "按传入顺序拼接（本书设定之后）");
    }
}

/* ---------- v2.5 全书改稿指令 / lint AI 复核 ---------- */

/// 改稿分析 prompt（单次调用）：指令 + 章纲 + 人物状态表 → 受影响章节清单。
/// 输出 JSON：{"items":[{"chapterIdx":n,"impact":"high|medium|low","notes":"该章修改要点"}]}
pub fn revision_analyze_prompt(
    book_title: &str,
    instruction: &str,
    outline_text: &str,
    characters_text: &str,
) -> (String, String, u32) {
    let system = "你是资深小说编辑。作者给出一条全书改稿指令，请结合章纲与人物状态表，判断哪些章节需要修改。\
只输出一个 JSON 对象，禁止任何其他文字或代码块标记：\
{\"items\":[{\"chapterIdx\":章节全书序号(数字),\"impact\":\"high|medium|low\",\"notes\":\"该章具体修改要点(50-150字)\"}]}\
。注意：chapterIdx 必须是给定章纲中的真实序号；只列受影响的章节，按序号升序；无受影响章节时输出 {\"items\":[]}"
        .to_string();
    let user = [
        format!("书名《{book_title}》"),
        format!("改稿指令：{instruction}"),
        (!outline_text.is_empty()).then(|| format!("全书章纲：\n{outline_text}")).unwrap_or_default(),
        (!characters_text.is_empty())
            .then(|| format!("人物当前状态表（每行：姓名｜位置｜状态｜携带｜情绪）：\n{characters_text}"))
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    // v2.9.2：2500 → 5000（受影响章多时 notes 数组必然超 2500 token，
    // 截断后改稿分析直接失败，长书「全书改稿」等于不可用）
    (system, user, 5000)
}

/// 改稿执行 prompt（rewrite 通路）：按该章修改要点重写正文。
/// 输出纯文本正文为主；若模型执意输出 JSON，由调用方 parse 失败后整段当正文降级。
pub fn rewrite_prompt(
    book_title: &str,
    chapter_title: &str,
    old_text: &str,
    notes: &str,
    constitution: &str,
    style_block: &str,
    canon: &str,
) -> (String, String, u32) {
    let system = format!(
        "你是中文小说改稿执行者。按「修改要点」重写给定章节，要求：\
1. 忠实落实修改要点，其余情节骨架保持不变；\
2. 与前后文风格、人称一致；\
3. 只输出重写后的正文纯文本，不要任何解释、标题、JSON 或代码块标记。{}",
        style_block
    );
    let user = [
        format!("书名《{book_title}》"),
        (!constitution.trim().is_empty()).then(|| format!("故事宪法：{}", constitution.trim())).unwrap_or_default(),
        // v4.0.1（R-04）：创作地图进入改稿链路，重写时不得偏离故事圣经/全书大纲
        (!canon.is_empty()).then(|| format!("创作地图（跨卷一致性参照，必须遵守）：\n{canon}")).unwrap_or_default(),
        format!("章节《{chapter_title}》"),
        format!("修改要点：{notes}"),
        format!("原正文：\n{}", old_text.chars().take(6000).collect::<String>()),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (system, user, 4000)
}

/// lint 可疑项 AI 复核 prompt：单条可疑项 + 上下文 → 结论（真伪 + 理由 + 建议）
pub fn lint_review_prompt(book_title: &str, finding: &crate::types::LintFinding, context: &str) -> (String, String, u32) {
    let system = "你是中文小说连续性审校。给定一条本地规则扫描出的「可疑项」与相关章节上下文，\
判断它是否为真实的一致性问题。只输出一个 JSON 对象，禁止任何其他文字：\
{\"verdict\":\"confirmed|false_positive|uncertain\",\"reason\":\"判断理由(50-150字)\",\"suggestion\":\"修复建议(可选,50字内)\"}"
        .to_string();
    let character = finding.character.clone().unwrap_or_default();
    let user = [
        format!("书名《{book_title}》"),
        format!("可疑项：规则={}，人物={}，章节={}，置信度={}", finding.rule, character, finding.chapter_idx, finding.confidence),
        format!("证据：\n{}", finding.evidence.join("\n")),
        (!context.trim().is_empty()).then(|| format!("相关章节上下文：\n{}", context.chars().take(5000).collect::<String>())).unwrap_or_default(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (system, user, 900)
}

/* ---------- 单元测试：JSON 容错解析 + 张力曲线（确定性） ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CritiqueIssue, OutlineItem, StorySeed, Volume, ChapterMeta};

    /* ----- strip_fence ----- */

    #[test]
    fn test_strip_fence_json_marked_block() {
        assert_eq!(strip_fence("```json\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(strip_fence("```JSON\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(strip_fence("```\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(strip_fence("```json\n[{\"a\":1}]\n```"), "[{\"a\":1}]");
    }

    #[test]
    fn test_strip_fence_plain_text_untouched() {
        assert_eq!(strip_fence("{\"a\":1}"), "{\"a\":1}");
        assert_eq!(strip_fence("  {\"a\":1}  "), "{\"a\":1}", "首尾空白应 trim");
        assert_eq!(strip_fence("前言：{\"a\":1}"), "前言：{\"a\":1}", "非围栏文本不动");
    }

    /* ----- parse_llm_json：直接 parse → 剥围栏 → 提取首块 → None ----- */

    #[test]
    fn test_parse_llm_json_direct() {
        let v = parse_llm_json("{\"beats\":[\"起\"],\"tensionTarget\":7}").unwrap();
        assert_eq!(v["tensionTarget"], 7);
        assert_eq!(v["beats"][0], "起");
    }

    #[test]
    fn test_parse_llm_json_fenced() {
        let text = "```json\n{\"hooks\":[\"甲\",\"乙\",\"丙\"]}\n```";
        let v = parse_llm_json(text).unwrap();
        assert_eq!(v["hooks"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn test_parse_llm_json_embedded_in_prose() {
        let text = "好的，以下是规划：{\"issues\":[],\"verdict\":\"pass\"} 希望对你有帮助。";
        let v = parse_llm_json(text).unwrap();
        assert_eq!(v["verdict"], "pass");
    }

    #[test]
    fn test_parse_llm_json_braces_inside_strings_do_not_confuse_extractor() {
        // 引号内的 { } 不应破坏平衡提取
        let text = "{\"desc\":\"格式如 {x} 所示\",\"ok\":true}";
        let v = parse_llm_json(text).unwrap();
        assert_eq!(v["ok"], true);
        // 带转义引号的字符串
        let text2 = "{\"quote\":\"他说：\\\"完毕\\\"\"}";
        let v2 = parse_llm_json(text2).unwrap();
        assert!(v2["quote"].as_str().unwrap().contains("完毕"));
    }

    #[test]
    fn test_parse_llm_json_degrades_to_none() {
        assert!(parse_llm_json("完全没有任何 JSON 的纯文本").is_none(), "无 JSON 应返回 None 供调用方降级");
        assert!(parse_llm_json("").is_none());
        assert!(parse_llm_json("{不平衡的").is_none());
        assert!(parse_llm_json("{\"a\":1,}").is_some(), "尾逗号应被修复");
        // 围栏未闭合：剥围栏后残留，但提取仍可救出 JSON
        let v = parse_llm_json("```json\n{\"a\":1}").unwrap();
        assert_eq!(v["a"], 1);
    }

    #[test]
    fn test_parse_llm_json_root_array_with_prose() {
        let v = parse_llm_json("好的，结果如下：\n[{\"text\":\"类型？\"},{\"text\":\"主角？\"}]\n以上。").unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2, "根数组应被完整提取");
    }

    #[test]
    fn test_value_list_accepts_root_and_wrappers() {
        let root: Value = serde_json::from_str("[1,2]").unwrap();
        assert_eq!(value_list(&root, &["items"]).len(), 2);
        let wrapped: Value = serde_json::from_str("{\"items\":[1]}").unwrap();
        assert_eq!(value_list(&wrapped, &["hooks", "items"]).len(), 1);
        let none: Value = serde_json::from_str("{\"a\":1}").unwrap();
        assert!(value_list(&none, &["items"]).is_empty());
    }

    /* ----- expected_tension：与前端 shared/algorithms.ts 同公式 ----- */

    #[test]
    fn test_expected_tension_beat_sections() {
        // prev_strength=0：纯节拍模板 ×10
        assert!((expected_tension(0.0, 0.0, &[]) - 3.0).abs() < 1e-9, "起（0.3×10）");
        assert!((expected_tension(0.3, 0.0, &[]) - 5.0).abs() < 1e-9, "承（0.5×10）");
        assert!((expected_tension(0.5, 0.0, &[]) - 9.0).abs() < 1e-9, "转（0.9×10）");
        assert!((expected_tension(0.8, 0.0, &[]) - 6.0).abs() < 1e-9, "合（0.6×10）");
        // 段界：floor(p*4)，p=0.25 → 承
        assert!((expected_tension(0.25, 0.0, &[]) - 5.0).abs() < 1e-9);
        // 段界收敛：p=1.0 → 合
        assert!((expected_tension(1.0, 0.0, &[]) - 6.0).abs() < 1e-9);
    }

    #[test]
    fn test_expected_tension_smoothing_with_prev_strength() {
        // prev>0 时 target = prof*10*0.7 + clamp(prev*0.85,0,10)*0.3
        // p=0（起，3.0），prev=10 → 3*0.7 + 8.5*0.3 = 2.1 + 2.55 = 4.65
        assert!((expected_tension(0.0, 10.0, &[]) - 4.65).abs() < 1e-9);
        // prev 超界：clamp 作用在 prev*0.85 上 → 84.15→10 → 2.1+3.0 = 5.1
        assert!((expected_tension(0.0, 99.0, &[]) - 5.1).abs() < 1e-9);
        // p=0.5（转，9.0），prev=5 → 9*0.7 + 4.25*0.3 = 6.3 + 1.275 = 7.575
        assert!((expected_tension(0.5, 5.0, &[]) - 7.575).abs() < 1e-9);
    }

    #[test]
    fn test_expected_tension_clamps_and_profile_fallback() {
        // progress 超界 clamp 到 [0,1]
        assert!((expected_tension(-0.5, 0.0, &[]) - 3.0).abs() < 1e-9);
        assert!((expected_tension(2.0, 0.0, &[]) - 6.0).abs() < 1e-9);
        // 非 4 长度 profile → 回落默认
        assert!((expected_tension(0.5, 0.0, &[1.0, 2.0]) - 9.0).abs() < 1e-9);
        // 自定义 4 段 profile 生效
        assert!((expected_tension(0.5, 0.0, &[0.1, 0.2, 0.8, 0.4]) - 8.0).abs() < 1e-9);
        // 结果下限 clamp 到 1
        assert!((expected_tension(0.0, 0.0, &[0.01, 0.1, 0.1, 0.1]) - 1.0).abs() < 1e-9, "0.1 应被 clamp 到 1");
    }

    #[test]
    fn test_expected_tension_is_deterministic() {
        let a = expected_tension(0.37, 6.2, &[]);
        let b = expected_tension(0.37, 6.2, &[]);
        assert_eq!(a, b, "同一输入必须产生完全相同的输出");
    }

    /* ----- 各阶段 prompt 组装（内容存在性 + 截断 + 条件段） ----- */

    fn outline() -> OutlineItem {
        OutlineItem { id: "o1".into(), title: "风雪夜".into(), summary: "主角夜探古宅".into(), ..Default::default() }
    }

    fn story() -> Story {
        Story {
            id: "b".into(),
            title: "雪落无声".into(),
            constitution: "剑不能圣".into(),
            seed: Some(StorySeed {
                title: "雪落无声".into(),
                genre: "武侠".into(),
                premise: "雪夜追凶".into(),
                protagonist: "林惊尘".into(),
                world: "北境".into(),
                conflict: "门派之争".into(),
                tone: "冷峻".into(),
            }),
            volumes: vec![Volume { id: "v".into(), title: "卷".into(), chapters: vec![ChapterMeta::default()], outline: String::new() }],
            ..Default::default()
        }
    }

    #[test]
    fn test_plan_stage_contains_required_sections() {
        let s = story();
        let (system, user, max_tokens) = plan_stage(
            &s, &outline(), 2, "前情提要A", "设定B", "债务C", "林惊尘｜北境｜轻伤｜长剑｜警觉", 7.5,
        );
        assert!(system.contains("章纲规划师") && system.contains("JSON"));
        assert!(user.contains("《雪落无声》"));
        assert!(user.contains("核心设定：雪夜追凶"), "seed 简报应包含");
        assert!(user.contains("故事宪法：剑不能圣"));
        assert!(user.contains("设定资料：\n设定B"));
        assert!(user.contains("前情提要：\n前情提要A"));
        assert!(user.contains("【伏笔债务告警】") && user.contains("债务C"));
        assert!(
            user.contains("【人物当前状态】") && user.contains("林惊尘｜北境｜轻伤｜长剑｜警觉"),
            "人物状态应紧邻伏笔债务注入"
        );
        assert!(user.contains("第 3 章"), "order=2 → 第 3 章（1 起）");
        assert!(user.contains("《风雪夜》") && user.contains("主角夜探古宅"));
        assert!(user.contains("节拍器目标强度：7.5"));
        assert_eq!(max_tokens, 900);
    }

    #[test]
    fn test_plan_stage_omits_empty_sections() {
        let mut s = story();
        s.constitution.clear();
        s.seed = None;
        let (_, user, _) = plan_stage(&s, &outline(), 0, "", "", "", "", 3.0);
        assert!(!user.contains("核心设定"), "无 seed 不应出现 seed 段");
        assert!(!user.contains("故事宪法"), "空宪法不应出现");
        assert!(!user.contains("设定资料"));
        assert!(!user.contains("前情提要"));
        assert!(!user.contains("伏笔债务告警"));
        assert!(!user.contains("人物当前状态"), "空状态表不应出现注入段");
        assert!(user.contains("第 1 章"));
        assert!(user.contains("节拍器目标强度：3.0"));
    }

    #[test]
    fn test_draft_stage_requires_word_count_and_memory_chain() {
        let s = story();
        let (system, user, max_tokens) = draft_stage(&s, &outline(), 1, "节拍X", "摘要Y", "注入Z", "记忆M", 8.0);
        assert!(system.contains("1500-2500 字"));
        assert!(system.contains("8.0/10"), "张力目标应进 system：{system}");
        assert!(system.contains("注入Z"));
        assert!(user.contains("分层记忆（远→近）：\n记忆M"));
        assert!(user.contains("前情提要（前文剧情档案）：\n摘要Y"));
        assert!(user.contains("本章细纲节拍：\n节拍X"));
        assert!(user.contains("第 2 章"));
        assert_eq!(max_tokens, 4000);
    }

    #[test]
    fn test_draft_extend_stage_asks_for_shortfall() {
        // v4.3：字数兜底提示词要说明偏短、给出缺口，并要求接着写而不是重写
        let s = story();
        let (system, user, max_tokens) = draft_extend_stage(&s, &outline(), 1, "尾部X", "注入Z", 600, 1500);
        assert!(system.contains("篇幅明显不足"));
        assert!(system.contains("1500 字以上"));
        assert!(system.contains("注入Z"));
        assert!(user.contains("至少还需补足约 900 字"), "缺口计算错误：{user}");
        assert!(user.contains("尾部X"));
        assert_eq!(max_tokens, 4000);
    }

    #[test]
    fn test_critique_stage_truncates_content_to_6000_chars() {
        let content = "正".repeat(8000);
        let (system, user, max_tokens) = critique_stage("", "", &content, "");
        assert!(system.contains("毒舌编辑") && system.contains("verdict"));
        let body = user.split("本章初稿：\n").nth(1).unwrap();
        assert_eq!(body.chars().count(), 6000, "初稿应截断到 6000 字");
        // v2.9.2：1200 → 2000（问题多的章 issues 数组会被截断，解析失败会被当成 pass）
        assert_eq!(max_tokens, 2000);
    }

    #[test]
    fn test_revise_stage_lists_issues_with_round_number() {
        let report = CritiqueReport {
            issues: vec![
                CritiqueIssue { kind: "人设崩".into(), severity: "high".into(), desc: "主角突然会飞".into() },
                CritiqueIssue { kind: "口头禅".into(), severity: "low".into(), desc: "滥用'竟然'".into() },
            ],
            verdict: "fix".into(),
        };
        let (system, user, max_tokens) = revise_stage("原稿正文", &report, 2, "【故事圣经】末世求生");
        assert!(system.contains("修订作家"));
        assert!(user.contains("第 2 轮修订"));
        assert!(user.contains("1. [人设崩]（high）主角突然会飞"));
        assert!(user.contains("2. [口头禅]（low）滥用'竟然'"));
        assert!(user.contains("创作地图（跨卷一致性参照，必须遵守）：\n【故事圣经】末世求生"));
        assert!(user.contains("原稿：\n原稿正文"));
        assert_eq!(max_tokens, 4000);
    }

    #[test]
    fn test_hook_stage_takes_tail_1500_chars() {
        let content = "结".repeat(2000);
        let (system, user, _) = hook_stage(&outline(), "悬念反转", &content, "");
        assert!(system.contains("3 版章末钩子"));
        let body = user.split("正文结尾：\n").nth(1).unwrap();
        assert_eq!(body.chars().count(), 1500, "应取正文末尾 1500 字");
        assert!(user.contains("悬念反转"));
        assert!(user.contains("夜探古宅"));
    }

    #[test]
    fn test_summary_and_foreshadow_stages() {
        let (s1, u1, mt1) = summary_stage("风雪夜", "正文内容");
        assert!(s1.contains("150-300 字剧情档案"));
        assert!(u1.contains("章节《风雪夜》正文：\n正文内容"));
        assert_eq!(mt1, 600);

        let (s2, u2, mt2) = foreshadow_recognize_stage("风雪夜", "他捡到钥匙");
        assert!(s2.contains("伏笔登记员") && s2.contains("dueAfter"));
        assert!(u2.contains("他捡到钥匙"));
        assert_eq!(mt2, 900);
    }

    #[test]
    fn test_character_extract_stage() {
        // 带状态表：注入当前表 + 截断正文
        let (s1, u1, mt1) = character_extract_stage("正文X", "林惊尘｜北境｜轻伤｜剑｜冷");
        assert!(s1.contains("人物状态记录员") && s1.contains("characters"));
        assert!(u1.contains("当前人物状态表：\n林惊尘｜北境｜轻伤｜剑｜冷"));
        assert!(u1.contains("本章正文：\n正文X"));
        // v2.9.2：900 → 1600（出场人物多时 JSON 会被截断，导致「已更新」谎报）
        assert_eq!(mt1, 1600);
        // 状态表为空：不出现空段
        let (_, u2, _) = character_extract_stage("正文Y", "");
        assert!(!u2.contains("当前人物状态表"));
        // 正文截断到 5000 字
        let (_, u3, _) = character_extract_stage(&"长".repeat(6000), "");
        let body = u3.split("本章正文：\n").nth(1).unwrap();
        assert_eq!(body.chars().count(), 5000);
    }

    /* ----- v3.2：创作地图 canon_text ----- */

    #[test]
    fn test_canon_text_bible_outlines_and_volume_scope() {
        let mut s = Story::default();
        s.bible.logline = "卖点X".into();
        s.bible.taboo = "不能复活".into();
        s.book_outline = "全书主线".into();
        s.volumes = vec![Volume {
            id: "v1".into(),
            title: "第一卷".into(),
            chapters: vec![ChapterMeta { id: "c1".into(), ..Default::default() }],
            outline: "本卷梗概".into(),
        }];
        let t = canon_text(&s, Some("c1"));
        assert!(t.contains("【故事圣经】") && t.contains("卖点：卖点X") && t.contains("禁忌红线：不能复活"));
        assert!(t.contains("【全书大纲】\n全书主线"));
        assert!(t.contains("【本卷大纲（第一卷）】\n本卷梗概"));
        // 无章节归属 → 不注入本卷大纲
        assert!(!canon_text(&s, None).contains("本卷大纲"));
        // 空书 → 空串
        assert!(canon_text(&Story::default(), Some("x")).is_empty());
    }

    /* ----- audit_stage（v2.2） ----- */

    #[test]
    fn test_audit_stage_sections_and_truncation() {
        let (system, user, max_tokens) = audit_stage(
            "雪落无声",
            "剑不能圣",
            "【故事圣经】\n主题：守住烟火气",
            "【人物·林惊尘】身份：主角",
            "林惊尘｜北境｜轻伤｜剑｜冷",
            "《生锈的钥匙》（第1章埋设，期望第11章回收）：阁楼钥匙",
            &"正".repeat(40000),
        );
        assert!(system.contains("一致性审计员") && system.contains("chapterRefs") && system.contains("\"type\""));
        assert!(user.contains("《雪落无声》"));
        assert!(user.contains("故事宪法：剑不能圣"));
        assert!(user.contains("创作地图") && user.contains("守住烟火气"));
        assert!(user.contains("设定资料摘要：\n【人物·林惊尘】"));
        assert!(user.contains("人物当前状态表") && user.contains("林惊尘｜北境｜轻伤｜剑｜冷"));
        assert!(user.contains("伏笔登记表") && user.contains("生锈的钥匙"));
        let body = user.split("本批章节正文：\n").nth(1).unwrap();
        assert_eq!(body.chars().count(), 30000, "批次正文应截断到 30000 字");
        // v2.9.2：2000 → 3000（问题多的一批会被截断，整批 0 问题属静默盲区）
        assert_eq!(max_tokens, 3000);
        // 空段不出现
        let (_, user2, _) = audit_stage("书", "", "", "", "", "", "正文");
        assert!(!user2.contains("故事宪法"));
        assert!(!user2.contains("创作地图"));
        assert!(!user2.contains("设定资料摘要"));
        assert!(!user2.contains("人物当前状态表"));
        assert!(!user2.contains("伏笔登记表"));
    }

    /* ----- build_mode_messages（编辑器四模式） ----- */

    fn ai_req(mode: &str) -> AiRequest {
        AiRequest {
            request_id: "r".into(),
            mode: mode.into(),
            config: Default::default(),
            title: "测试书".into(),
            text: "已有正文".into(),
            sel_text: Some("选中片段".into()),
            instruction: None,
            constitution: Some("宪法".into()),
            cards: Some(vec![]),
            knowledge: Some(vec![]),
            book_id: None,
            chapter_idx: None,
        }
    }

    #[test]
    fn test_mode_messages_polish_expand_test_continue() {
        // polish
        let (msgs, mt, temp) = build_mode_messages(&ai_req("polish"));
        assert!(msgs[0].1.contains("润色"));
        // v2.9.2：预算随选区长度动态（原固定 1400 会让长选区被截断＝吞掉原文尾部）
        assert_eq!(mt, ("选中片段".chars().count() as f64 * 1.6 + 200.0) as u32);
        assert!(mt >= 200, "短选区也要留足余量：{mt}");
        assert!((temp - 0.85).abs() < 1e-9);
        assert!(msgs.iter().any(|(r, c)| r == "user" && c.contains("请润色以下文字") && c.contains("选中片段")));

        // v4.3：选区指令拼进 user 消息
        let mut req = ai_req("polish");
        req.instruction = Some("更紧张一点".into());
        let (msgs, _, _) = build_mode_messages(&req);
        assert!(msgs.iter().any(|(r, c)| r == "user" && c.contains("额外要求：更紧张一点")));

        // expand
        let (msgs, mt, _) = build_mode_messages(&ai_req("expand"));
        assert!(msgs[0].1.contains("扩写"));
        assert_eq!(mt, ("选中片段".chars().count() as f64 * 3.2 + 400.0) as u32);
        assert!(mt > 400, "扩写要按 2~3 倍留余量：{mt}");

        // test
        let (msgs, mt, temp) = build_mode_messages(&ai_req("test"));
        assert!(msgs[0].1.contains("连接成功"));
        assert_eq!(mt, 16);
        assert!((temp - 0.0).abs() < 1e-9);
        assert_eq!(msgs.len(), 1, "test 模式空 user 不应追加消息");

        // continue（默认 + 未知 mode 都落这里）
        for mode in ["continue", "unknown-mode"] {
            let (msgs, mt, _) = build_mode_messages(&ai_req(mode));
            assert!(msgs[0].1.contains("续写"));
            // v2.9.2：800 → 1200（续写要 300~500 字，留足句尾收束余量）
            assert_eq!(mt, 1200);
            // 有宪法/资料时 system 内含注入段
            assert!(msgs[0].1.contains("设定资料"), "{mode} 应包含注入资料");
            assert!(msgs.iter().any(|(r, c)| r == "user" && c.contains("书名《测试书》")));
        }
    }

    #[test]
    fn test_mode_messages_continue_without_injection() {
        let mut req = ai_req("continue");
        req.constitution = None;
        req.cards = None;
        req.knowledge = None;
        let (msgs, _, _) = build_mode_messages(&req);
        assert!(!msgs[0].1.contains("设定资料"), "无资料不应出现注入段");
    }

    #[test]
    fn test_mode_messages_continue_with_direction() {
        // v4.3：卡文助手选中的方向要作为续写硬约束进入 system
        let mut req = ai_req("continue");
        req.instruction = Some("让师父突然出现救场".into());
        let (msgs, _, _) = build_mode_messages(&req);
        assert!(msgs[0].1.contains("必须沿着这个方向推进：让师父突然出现救场"));
    }

    #[test]
    fn test_mode_messages_truncates_tail_and_selection_to_3000() {
        let mut req = ai_req("continue");
        req.text = "长".repeat(5000);
        let (msgs, _, _) = build_mode_messages(&req);
        let user_msg = msgs.iter().find(|(r, _)| r == "user").unwrap();
        // tail 3000 字 + 前缀若干，正文段不含全部 5000 字
        assert!(!user_msg.1.contains(&"长".repeat(4000)), "tail 应截断到 3000 字");

        let mut req2 = ai_req("polish");
        req2.sel_text = Some("选".repeat(4000));
        let (msgs2, _, _) = build_mode_messages(&req2);
        let user_msg2 = msgs2.iter().find(|(r, _)| r == "user").unwrap();
        assert!(!user_msg2.1.contains(&"选".repeat(3500)), "选区应截断到 3000 字");
    }

    /* ----- v2.5：改稿 / lint 复核 prompt ----- */

    #[test]
    fn test_revision_analyze_prompt_contains_instruction_and_outline() {
        let (system, user, mt) = revision_analyze_prompt("测试书", "主角弧光转暖", "第1章：开端", "林惊尘｜青云宗｜重伤");
        assert!(system.contains("chapterIdx") && system.contains("impact"));
        assert!(user.contains("改稿指令：主角弧光转暖"));
        assert!(user.contains("第1章：开端"));
        assert!(user.contains("林惊尘"));
        assert_eq!(mt, 5000);
    }

    #[test]
    fn test_rewrite_prompt_truncates_old_text_and_injects_style() {
        let (system, user, mt) = rewrite_prompt("书", "开端", &"长".repeat(8000), "重写开场", "宪法", "【风格卡】", "【全书大纲】守城");
        assert!(system.contains("风格卡"), "style_block 应拼入 system");
        assert!(user.contains("宪法"));
        assert!(user.contains("创作地图（跨卷一致性参照，必须遵守）：\n【全书大纲】守城"));
        assert!(user.contains("修改要点：重写开场"));
        assert!(!user.contains(&"长".repeat(7000)), "原正文应截断到 6000 字");
        assert_eq!(mt, 4000);
    }

    #[test]
    fn test_lint_review_prompt_carries_finding_fields() {
        let f = crate::types::LintFinding {
            rule: "dead_reappear".into(),
            character: Some("林惊尘".into()),
            chapter_idx: 42,
            evidence: vec!["第3章：当场死亡".into()],
            confidence: 75,
        };
        let (system, user, mt) = lint_review_prompt("书", &f, "上下文片段");
        assert!(system.contains("false_positive"));
        assert!(user.contains("dead_reappear") && user.contains("林惊尘"));
        assert!(user.contains("第3章：当场死亡"));
        assert!(user.contains("上下文片段"));
        assert_eq!(mt, 900);
    }

    /* ----- v2.10：续写拼接 join_tail ----- */

    #[test]
    fn test_stylecard_inject_style_only_unchanged() {
        let card = crate::types::StyleCard {
            structure: "三幕推进".into(),
            prose: "短句冷峻".into(),
            samples: vec!["样章一".into(), "样章二".into(), "样章三".into(), "样章四".into()],
            ..Default::default()
        };
        let block = stylecard_inject_block(&card);
        assert!(block.starts_with("【风格卡：模仿以下写作风格】"), "{block}");
        assert!(block.contains("情节结构：三幕推进"));
        assert!(block.contains("文笔风格：短句冷峻"));
        assert!(block.contains("样章三") && !block.contains("样章四"), "纯文风卡最多 3 段样章");
        assert!(!block.contains("剧情主线"));
    }

    #[test]
    fn test_stylecard_inject_reference_sections_and_caps() {
        let long = "字".repeat(1000);
        let card = crate::types::StyleCard {
            kind: "reference".into(),
            outline: long.clone(),
            plot: long.clone(),
            character_sheet: long.clone(),
            world_setting: long.clone(),
            structure: long.clone(),
            prose: long.clone(),
            samples: vec![long.clone(), long.clone(), long.clone()],
            ..Default::default()
        };
        let block = stylecard_inject_block(&card);
        assert!(block.starts_with("【参考书：借鉴以下结构/剧情/人设，禁止照搬】"), "{block}");
        for label in ["结构拆解：", "剧情主线：", "主要人物：", "世界观设定：", "情节结构：", "文笔风格："] {
            assert!(block.contains(label), "缺少 {label}");
        }
        // 四个参考区块各截断 240/260 字；样章 2 段 ×150 字
        assert!(block.chars().count() < 2600, "参考书注入块过长：{}", block.chars().count());
        let cut240: String = long.chars().take(240).collect();
        let cut150: String = long.chars().take(150).collect();
        assert!(block.matches(&cut240).count() >= 2, "参考区块应按上限截断");
        assert!(block.matches(&cut150).count() >= 2, "样章应截断到 150 字且最多 2 段");
    }

    #[test]
    fn test_join_tail_cases() {
        // 1) head 已完整收句 → 直接拼
        let a = join_tail("他推开门。屋里漆黑一片。", "凉子早已等在那里。");
        assert_eq!(a, "他推开门。屋里漆黑一片。凉子早已等在那里。");
        // 2) 模型复述了截断处最后一句（head 以完整句结尾，tail 以同一句开头）→ 去重
        let head = "时雨拾起怀表，表针停在十点十分。他忽然意识到，死者临死前刻意调快了一个小时。";
        let tail = "他忽然意识到，死者临死前刻意调快了一个小时。这说明凶手就在现场。凉子冷笑了一声。";
        let b = join_tail(head, tail);
        assert_eq!(b, "时雨拾起怀表，表针停在十点十分。他忽然意识到，死者临死前刻意调快了一个小时。这说明凶手就在现场。凉子冷笑了一声。", "复述句去重：{b}");
        assert_eq!(b.matches("刻意调快").count(), 1);
        // 3) 无锚点：head 尾部半句被去掉再拼
        let c = join_tail("第一句完整。第二句没有写完就被截断", "所以接下来发生的事谁也没料到。");
        assert_eq!(c, "第一句完整。所以接下来发生的事谁也没料到。");
        // 4) 空 head → 只返回 tail
        assert_eq!(join_tail("", "开头。"), "开头。");
        // 5) 空 tail → 原样
        assert_eq!(join_tail("完整一句。", ""), "完整一句。");
    }
}