//! Conservative identity syntax from character-summary fields, never prose NER.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterIdentity {
    pub name: String,
    pub aliases: Vec<String>,
    /// Unlabeled parentheses are only hints, never evidence of equal identity.
    pub parenthetical_aliases: Vec<String>,
}

fn width_normalized(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '\u{3000}' => ' ',
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(character as u32 - 0xfee0).unwrap(),
            _ => character,
        })
        .collect()
}

fn clean(value: &str) -> String {
    width_normalized(value)
        .trim()
        .trim_matches(['“', '”', '‘', '’', '「', '」', '『', '』', '"', '\''])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Case/width/whitespace normalization only. No approximate name matching.
pub fn normalize_character_name(value: &str) -> String {
    clean(value).to_lowercase()
}

/// Colons inside an alias annotation belong to the name field.
pub fn split_character_summary(value: &str) -> (&str, &str) {
    let mut depth = 0usize;
    for (offset, character) in value.char_indices() {
        match character {
            '(' | '（' | '[' | '【' => depth += 1,
            ')' | '）' | ']' | '】' => depth = depth.saturating_sub(1),
            ':' | '：' if depth == 0 => {
                return (&value[..offset], &value[offset + character.len_utf8()..]);
            }
            _ => {}
        }
    }
    (value, "")
}

const ALIAS_LABELS: &[&str] = &[
    "曾用名",
    "化名",
    "别名",
    "又名",
    "本名",
    "真名",
    "原名",
    "笔名",
    "艺名",
    "绰号",
    "代号",
];
const ROLE_ANNOTATIONS: &[&str] = &[
    "男主",
    "女主",
    "主角",
    "配角",
    "反派",
    "医生",
    "老师",
    "校长",
    "警官",
    "警察",
    "店主",
    "老板",
    "同学",
    "少女",
    "青年",
    "少年",
    "女孩",
    "男孩",
    "女子",
    "男子",
    "男人",
    "女人",
    "员工",
    "同事",
    "父亲",
    "母亲",
    "哥哥",
    "姐姐",
    "妹妹",
    "弟弟",
    "师父",
    "师傅",
    "修士",
    "刺客",
    "保安",
    "秘书",
    "助理",
    "总裁",
    "经理",
    "丈夫",
    "妻子",
    "男友",
    "女友",
    "保镖",
    "侍女",
    "路人",
    "男主角",
    "女主角",
    "队长",
    "族长",
    "长老",
    "掌门",
    "弟子",
    "学生",
    "教师",
    "护士",
    "厨师",
    "炼器师",
    "商人",
];

fn named_alias(value: &str, explicitly_labeled: bool) -> Option<String> {
    let value = clean(value);
    if value.is_empty()
        || value.chars().count() > 40
        || value.contains([
            '。', '，', ',', ';', '；', ':', '：', '!', '！', '?', '？', '(', ')',
        ])
        || value.contains(['的', '与', '和', '并', '在', '\n'])
        || ["关系", "亲近", "不是", "并非", "疑似", "可能", "身份行动"]
            .iter()
            .any(|word| value.contains(word))
        || ROLE_ANNOTATIONS.contains(&value.as_str())
        || (!explicitly_labeled && ROLE_ANNOTATIONS.iter().any(|role| value.ends_with(role)))
    {
        return None;
    }
    Some(value)
}

fn labeled_alias(value: &str) -> Option<String> {
    let value = value.trim();
    let remainder = ALIAS_LABELS
        .iter()
        .find_map(|label| value.strip_prefix(label))?
        .trim_start_matches([' ', ':', '：', '为', '是']);
    // A quote only identifies the alias if the entire clause is a declaration.
    // “化名‘乙’的女孩帮助了他” describes another actor and is not evidence.
    for (open, close) in [
        ('“', '”'),
        ('‘', '’'),
        ('「', '」'),
        ('『', '』'),
        ('"', '"'),
        ('\'', '\''),
    ] {
        if let Some(remainder) = remainder.strip_prefix(open) {
            let (alias, suffix) = remainder.split_once(close)?;
            if !suffix.trim().is_empty() {
                return None;
            }
            return named_alias(alias, true);
        }
    }
    // Unquoted text must be a name, not a narrative clause about another actor.
    if remainder.contains(['的', '与', '并', '在', '和'])
        || remainder.split_whitespace().count() > 3
    {
        return None;
    }
    named_alias(remainder, true)
}

/// Supported evidence: the summary's name/alias notation and standalone alias
/// clauses in its description. Occupation annotations do not create identities.
pub fn parse_character_identity(name: &str, description: &str) -> CharacterIdentity {
    let normalized = width_normalized(name);
    // A slash can separate distinct people; only explicit alias declarations link them.
    let head = normalized.trim();
    let (base, annotation) = if head.ends_with(')') {
        head.split_once('(')
            .map(|(base, rest)| (base, Some(&rest[..rest.len() - 1])))
            .unwrap_or((head, None))
    } else {
        (head, None)
    };
    // Unlabeled qualifiers can distinguish homonyms (e.g. 李明（甲城）).
    let strip_annotation = annotation.is_some_and(|value| {
        labeled_alias(value).is_some() || ROLE_ANNOTATIONS.contains(&value.trim())
    });
    let name = clean(if strip_annotation { base } else { head });
    let mut aliases = Vec::new();
    let mut parenthetical_aliases = Vec::new();
    if let Some(annotation) = annotation {
        // Never split a descriptive parenthesis into putative names. A mention
        // of another known character does not establish an alias relationship.
        if let Some(alias) = labeled_alias(annotation) {
            aliases.push(alias);
        } else if let Some(alias) = named_alias(annotation, false) {
            parenthetical_aliases.push(alias);
        }
    }
    // Only a leading self-contained alias declaration has a known subject.
    // Splitting arbitrary prose at commas discards subject/negation context.
    let first_clause = description
        .split(['，', ',', ';', '；', '。', '\n'])
        .next()
        .unwrap_or_default()
        .trim();
    if !["不是", "并非", "误称", "疑似", "可能"]
        .iter()
        .any(|word| description.contains(word))
    {
        if let Some(alias) = labeled_alias(first_clause) {
            aliases.push(alias);
        }
    }
    let key = normalize_character_name(&name);
    let mut seen = std::collections::HashSet::new();
    aliases.retain(|alias| {
        let alias = normalize_character_name(alias);
        alias != key && seen.insert(alias)
    });
    CharacterIdentity {
        name,
        aliases,
        parenthetical_aliases,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_separators_qualifiers_and_generic_aliases_remain_distinct() {
        for name in ["张三/李四", "李明（甲城）", "李明（乙城）", "甲（乙）"] {
            let parsed = parse_character_identity(name, "");
            assert_eq!(parsed.name, width_normalized(name));
            assert!(parsed.aliases.is_empty());
        }
        assert!(
            parse_character_identity("张三", "别名医生")
                .aliases
                .is_empty()
        );
        assert!(
            parse_character_identity("张三（别名医生）", "")
                .aliases
                .is_empty()
        );
    }

    #[test]
    fn explicit_summary_alias_spellings_share_one_identity() {
        for value in [
            "梵真诀（化名“路人一”）",
            "梵真诀（化名路人一）",
            "梵真诀（别名：路人一）",
        ] {
            let (name, description) = split_character_summary(value);
            let parsed = parse_character_identity(name, description);
            assert_eq!(parsed.name, "梵真诀");
            assert_eq!(
                [parsed.aliases, parsed.parenthetical_aliases].concat(),
                vec!["路人一"]
            );
        }
        assert_eq!(
            normalize_character_name("  Ａｄａ　 Ｌｏｖｅｌａｃｅ  "),
            "ada lovelace"
        );
        assert_ne!(
            normalize_character_name("李明"),
            normalize_character_name("李鸣")
        );
    }

    #[test]
    fn only_explicit_alias_clauses_link_names_and_roles_are_not_guessed() {
        assert!(
            parse_character_identity("张三（医生）", "认识李四，李四化名王五")
                .aliases
                .is_empty()
        );
        assert_eq!(
            parse_character_identity("张三", "化名“王五”；医者，知道李四的秘密").aliases,
            vec!["王五"]
        );
        assert!(
            parse_character_identity("李四", "与张三一样是医生")
                .aliases
                .is_empty()
        );
        assert_eq!(
            split_character_summary("张三（别名：王五）：人物描述"),
            ("张三（别名：王五）", "人物描述")
        );
    }

    #[test]
    fn relationships_negation_and_quoted_suffixes_are_not_alias_evidence() {
        for (name, description) in [
            ("慕芊芊（女，孤儿，与梵真诀关系亲近，梵真诀）", ""),
            ("慕芊芊（梵真诀的朋友）", ""),
            ("甲", "认识乙，化名‘丙’的女孩帮助了他"),
            ("甲", "并非乙，化名丙"),
            ("甲", "化名‘乙’的女孩帮助了他"),
            ("甲", "化名‘乙’，但这是误称"),
        ] {
            let parsed = parse_character_identity(name, description);
            assert!(parsed.aliases.is_empty(), "{name}: {description}");
            assert!(parsed.parenthetical_aliases.is_empty(), "{name}");
        }
        let hint = parse_character_identity("甲（乙）", "");
        assert!(hint.aliases.is_empty());
        assert_eq!(hint.parenthetical_aliases, vec!["乙"]);
    }
}
