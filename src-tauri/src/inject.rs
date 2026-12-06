//! 注入引擎移植（v1 shared/inject.ts）：
//! 故事宪法常驻 + 设定卡标题/别称关键词匹配 + alwaysInject 常驻卡
//! + 知识条目匹配拉取 + pinned 常驻知识；注入文本有总预算，装不下则截断

use crate::types::{InjectCard, KnowledgeEntry, KnowledgeItem, SettingCard};

const KIND_LABEL: [(&str, &str); 3] = [("character", "角色"), ("world", "世界观"), ("plot", "大纲")];

/// 从正文片段中挑出命中的设定卡（标题或别称出现即命中）
pub fn match_cards(text: &str, cards: &[SettingCard]) -> Vec<InjectCard> {
    cards
        .iter()
        .filter(|c| {
            if c.always_inject.unwrap_or(false) {
                return true;
            }
            let mut keys: Vec<&str> = vec![c.title.as_str()];
            keys.extend(c.aliases.iter().map(|s| s.as_str()));
            keys.into_iter().filter(|k| k.chars().count() >= 2).any(|k| text.contains(k))
        })
        .map(|c| InjectCard {
            kind: c.kind.clone(),
            title: c.title.clone(),
            aliases: c.aliases.clone(),
            fields: c.fields.clone(),
            notes: c.notes.clone(),
        })
        .collect()
}

/// 从正文片段中挑出要拉取的知识条目（标题/别称命中，或 pinned 常驻）
pub fn match_knowledge(text: &str, items: &[KnowledgeItem]) -> Vec<KnowledgeEntry> {
    items
        .iter()
        .filter(|k| {
            if k.pinned.unwrap_or(false) {
                return true;
            }
            let mut keys: Vec<&str> = vec![k.title.as_str()];
            keys.extend(k.aliases.iter().map(|s| s.as_str()));
            keys.into_iter().filter(|x| x.chars().count() >= 2).any(|x| text.contains(x))
        })
        .map(|k| KnowledgeEntry { title: k.title.clone(), content: k.content.clone() })
        .collect()
}

fn kind_label(kind: &str) -> &'static str {
    KIND_LABEL.iter().find(|(k, _)| *k == kind).map(|(_, l)| *l).unwrap_or("设定")
}

/// 把宪法 + 命中卡 + 知识组装成注入文本（budget 为总字符预算）
pub fn build_injection(
    constitution: &str,
    cards: &[InjectCard],
    knowledge: &[KnowledgeEntry],
    budget: usize,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    let cons = constitution.trim();
    if !cons.is_empty() {
        parts.push(format!("【故事宪法（必须严格遵守）】\n{cons}"));
    }
    for c in cards {
        let body = c
            .fields
            .iter()
            .filter(|f| !f.value.trim().is_empty())
            .map(|f| format!("{}：{}", f.label, f.value.trim()))
            .collect::<Vec<_>>()
            .join("；");
        let alias = if c.aliases.is_empty() { String::new() } else { format!("（又称 {}）", c.aliases.join("、")) };
        let notes = match &c.notes {
            Some(n) if !n.trim().is_empty() => format!("\n补充：{}", n.trim()),
            _ => String::new(),
        };
        parts.push(format!("【{}·{}】{}\n{}{}", kind_label(&c.kind), c.title, alias, body, notes));
    }
    for k in knowledge {
        parts.push(format!("【资料·{}】\n{}", k.title, k.content.trim()));
    }
    let mut out = String::new();
    for p in parts {
        if !out.is_empty() && out.chars().count() + p.chars().count() > budget {
            break;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&p);
    }
    out
}

/* ---------- 单元测试：卡片/知识匹配 + 预算裁剪 ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CardField, InjectCard, KnowledgeEntry, KnowledgeItem, SettingCard};

    fn card(id: &str, title: &str, aliases: &[&str], always: Option<bool>) -> SettingCard {
        SettingCard {
            id: id.into(),
            kind: "character".into(),
            title: title.into(),
            aliases: aliases.iter().map(|s| s.to_string()).collect(),
            fields: vec![CardField { label: "身份".into(), value: "游侠".into() }],
            notes: None,
            always_inject: always,
            updated_at: String::new(),
            derived_from: None,
            world_source_name: None,
        }
    }

    fn knowledge(id: &str, title: &str, aliases: &[&str], pinned: Option<bool>) -> KnowledgeItem {
        KnowledgeItem {
            id: id.into(),
            title: title.into(),
            aliases: aliases.iter().map(|s| s.to_string()).collect(),
            content: format!("《{title}》的资料内容"),
            pinned,
            updated_at: String::new(),
        }
    }

    /* ----- match_cards ----- */

    #[test]
    fn test_match_cards_by_title_and_alias() {
        let cards = vec![card("1", "林惊尘", &["尘哥", "剑痴"], None), card("2", "苏婉", &[], None)];
        // 标题命中
        let hit = match_cards("林惊尘拔剑出鞘", &cards);
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].title, "林惊尘");
        // 别称命中
        let hit2 = match_cards("尘哥皱起眉头", &cards);
        assert_eq!(hit2.len(), 1);
        assert_eq!(hit2[0].title, "林惊尘");
        // InjectCard 精简映射：kind/aliases/fields 保留
        assert_eq!(hit[0].aliases, vec!["尘哥".to_string(), "剑痴".to_string()]);
        assert_eq!(hit[0].fields[0].value, "游侠");
        // 都不出现 → 空
        assert!(match_cards("一段完全无关的正文", &cards).is_empty());
        // 第二张卡命中不影响第一张
        let hit3 = match_cards("苏婉说：尘哥来了", &cards);
        assert_eq!(hit3.len(), 2);
    }

    #[test]
    fn test_match_cards_always_inject_and_short_key_guard() {
        let cards = vec![
            card("1", "天命碑", &[], Some(true)),   // 常驻
            card("2", "单", &[], None),             // 单字标题：太短不参与匹配
            card("3", "墨麒麟", &["麒"], None),     // 单字别称：太短不参与匹配
        ];
        // always_inject 即使正文无关也命中
        let hit = match_cards("无关正文", &cards);
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].title, "天命碑");
        // 正文出现"单"“麒”也不该因单字键命中
        assert_eq!(match_cards("他单手牵着麒", &cards).len(), 1, "单字键不应命中");
        // 但完整标题命中有效
        assert_eq!(match_cards("墨麒麟嘶鸣", &cards).len(), 2);
    }

    /* ----- match_knowledge ----- */

    #[test]
    fn test_match_knowledge_pinned_and_keywords() {
        let items = vec![
            knowledge("k1", "九霄剑法", &["剑诀"], None),
            knowledge("k2", "王朝秘史", &[], Some(true)),
            knowledge("k3", "灵石矿脉", &["晶石"], None),
        ];
        let hit = match_knowledge("他忽然想起了王朝秘史", &items);
        assert_eq!(hit.len(), 1, "只有 pinned 命中");
        assert_eq!(hit[0].title, "王朝秘史");

        let hit2 = match_knowledge("他使出剑诀第三式", &items);
        assert_eq!(hit2.len(), 2, "pinned 常驻 + 别称命中应同时返回");
        assert!(hit2.iter().any(|k| k.title == "九霄剑法"));
        assert!(hit2.iter().any(|k| k.title == "王朝秘史"));
        let jiu = hit2.iter().find(|k| k.title == "九霄剑法").unwrap();
        assert_eq!(jiu.content, "《九霄剑法》的资料内容");

        let hit3 = match_knowledge("晶石遍布山谷", &items);
        assert_eq!(hit3.len(), 2, "pinned 常驻 + 别称命中应同时返回");
        assert!(hit3.iter().any(|k| k.title == "灵石矿脉"));

        // 完全无关正文 → 只有 pinned 常驻
        assert_eq!(match_knowledge("完全无关", &items).len(), 1);
    }

    /* ----- build_injection：组装 + 预算裁剪 ----- */

    fn entry(title: &str, content: &str) -> KnowledgeEntry {
        KnowledgeEntry { title: title.into(), content: content.into() }
    }

    #[test]
    fn test_build_injection_includes_constitution_cards_knowledge() {
        let cards = vec![InjectCard {
            kind: "character".into(),
            title: "林惊尘".into(),
            aliases: vec!["尘哥".into()],
            fields: vec![
                CardField { label: "身份".into(), value: "游侠".into() },
                CardField { label: "空字段".into(), value: "  ".into() }, // 空值应被过滤
            ],
            notes: Some("怕水".into()),
        }];
        let out = build_injection("剑不能圣", &cards, &[entry("剑冢", " 天下剑气所归 ")], 10000);
        assert!(out.contains("【故事宪法（必须严格遵守）】"));
        assert!(out.contains("剑不能圣"));
        assert!(out.contains("【角色·林惊尘】"), "kind 标签应转中文：{out}");
        assert!(out.contains("（又称 尘哥）"));
        assert!(out.contains("身份：游侠"));
        assert!(!out.contains("空字段"), "空值字段不应输出");
        assert!(out.contains("补充：怕水"));
        assert!(out.contains("【资料·剑冢】"));
        assert!(out.contains("天下剑气所归"), "资料内容应 trim");
        // 顺序：宪法 → 卡片 → 知识
        let i_cons = out.find("故事宪法").unwrap();
        let i_card = out.find("林惊尘").unwrap();
        let i_know = out.find("资料·剑冢").unwrap();
        assert!(i_cons < i_card && i_card < i_know);
    }

    #[test]
    fn test_build_injection_budget_truncation() {
        let cons = "宪法A";
        let cards: Vec<InjectCard> = (0..3)
            .map(|i| InjectCard {
                kind: "world".into(),
                title: format!("卡{i}"),
                aliases: vec![],
                fields: vec![CardField { label: "内容".into(), value: "x".repeat(20) }],
                notes: None,
            })
            .collect();
        // 预算只够宪法 + 1 张卡
        let out = build_injection(cons, &cards, &[], 60);
        assert!(out.contains("宪法A"));
        assert!(out.contains("卡0"), "第一张卡应装得下：{out}");
        assert!(!out.contains("卡2"), "超预算的卡不应出现：{out}");
        assert!(out.chars().count() <= 60 + 4, "总长应接近预算（含分隔符），实际 {}", out.chars().count());
    }

    #[test]
    fn test_build_injection_first_part_always_kept_even_over_budget() {
        // 预算极小：第一段（宪法）仍完整保留，其余全部丢弃
        let cons = "这是一段很长的宪法内容超过十个字";
        let out = build_injection(cons, &[], &[], 5);
        assert!(out.contains(cons));
        let header = "【故事宪法（必须严格遵守）】\n";
        assert_eq!(out.chars().count(), cons.chars().count() + header.chars().count());
    }

    #[test]
    fn test_build_injection_empty_constitution_not_emitted() {
        let out = build_injection("   ", &[], &[], 1000);
        assert!(out.is_empty(), "空宪法不应产生空段落头");
        let out2 = build_injection("", &[], &[], 1000);
        assert!(out2.is_empty());
    }

    #[test]
    fn test_kind_label_mapping() {
        assert_eq!(kind_label("character"), "角色");
        assert_eq!(kind_label("world"), "世界观");
        assert_eq!(kind_label("plot"), "大纲");
        assert_eq!(kind_label("unknown-kind"), "设定");
    }
}
