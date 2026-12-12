//! 共享规则层：`rules.toml` 的加载、校验、归一化与通用匹配。
//!
//! 入库服务负责完整十步决策，网页只使用 [`screen_web`] 这一组可独立执行的
//! 拦截规则；两边共用同一份配置结构和标签匹配语义。

use std::{collections::HashSet, path::Path, sync::Arc};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::warn;
use unicode_normalization::UnicodeNormalization;

pub const R18G_TAGS: [&str; 2] = ["r-18g", "r18g"];
pub const CONTENT_TAG_EXCLUDES: [&str; 6] = [
    "オリジナル",
    "漫画",
    "イラスト",
    "original",
    "manga",
    "illustration",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default, deny_unknown_fields)]
pub struct RuleConfig {
    pub rules: RulesSection,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RulesSection {
    pub version: String,
    pub config_hash_check: bool,
    pub blacklist: Blacklist,
    pub rating: RatingRules,
    pub ai: AiRules,
    pub tag_budget: TagBudget,
    pub dedup: DedupRules,
    pub size: SizeRules,
}

impl Default for RulesSection {
    fn default() -> Self {
        Self {
            version: "2026-11-28.1".to_string(),
            config_hash_check: true,
            blacklist: Blacklist::default(),
            rating: RatingRules::default(),
            ai: AiRules::default(),
            tag_budget: TagBudget::default(),
            dedup: DedupRules::default(),
            size: SizeRules::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Blacklist {
    pub users: Vec<String>,
    pub tags: Vec<String>,
    pub watch: Vec<String>,
    pub combos: Vec<ComboRule>,
}

/// 「只有 X、没有 Y」这类单个词表达不了的条件。
///
/// `any` 命中任一即成立，`none` 命中任一即否决；两个表都按标签归一化后精确匹配。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ComboRule {
    pub name: String,
    pub any: Vec<String>,
    pub none: Vec<String>,
    pub needs_tags: bool,
    /// block | review
    pub action: String,
}

impl Default for ComboRule {
    fn default() -> Self {
        Self {
            name: String::new(),
            any: Vec::new(),
            none: Vec::new(),
            needs_tags: true,
            action: "block".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RatingRules {
    pub block: Vec<String>,
    pub allow: Vec<String>,
    pub sanity_review_threshold: i64,
}

impl Default for RatingRules {
    fn default() -> Self {
        Self {
            block: vec!["r18g".to_string()],
            allow: vec!["all".to_string(), "r18".to_string()],
            sanity_review_threshold: 6,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AiRules {
    pub allow: bool,
}

impl Default for AiRules {
    fn default() -> Self {
        Self { allow: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct TagBudget {
    pub min_tags: usize,
    pub ignore: Vec<String>,
    pub ignore_suffixes: Vec<String>,
}

impl Default for TagBudget {
    fn default() -> Self {
        Self {
            min_tags: 5,
            ignore: CONTENT_TAG_EXCLUDES
                .iter()
                .map(|tag| tag.to_string())
                .collect(),
            ignore_suffixes: vec!["users入り".to_string()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct DedupRules {
    pub enabled: bool,
    pub on_conflict: String,
}

impl Default for DedupRules {
    fn default() -> Self {
        Self {
            enabled: true,
            on_conflict: "block".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SizeRules {
    pub min_width: u32,
    pub min_height: u32,
    pub on_fail: String,
}

impl Default for SizeRules {
    fn default() -> Self {
        Self {
            min_width: 512,
            min_height: 512,
            on_fail: "review".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRules {
    pub config: Arc<RuleConfig>,
    pub config_hash: String,
    pub version: String,
}

pub fn load_file(path: &Path) -> Result<LoadedRules> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading rules file {}", path.display()))?;
    load_str(&text)
}

pub fn load_str(text: &str) -> Result<LoadedRules> {
    let config: RuleConfig = toml::from_str(text).context("parse rules file")?;
    let config = normalize_and_validate(config)?;
    let version = config.rules.version.clone();
    Ok(LoadedRules {
        config_hash: config_hash(&config),
        version,
        config: Arc::new(config),
    })
}

pub fn config_hash(config: &RuleConfig) -> String {
    let canonical = serde_json::to_string(config).expect("canonical rule json");
    let digest = Sha256::digest(canonical.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl RuleConfig {
    /// 标签黑名单为空时没有任何硬拦词：启动/重载要告警，管理页要显示。
    pub fn tag_blacklist_is_empty(&self) -> bool {
        self.rules.blacklist.tags.is_empty()
    }
}

pub fn normalize_tag(raw: &str) -> String {
    UnicodeNormalization::nfkc(raw.chars())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn normalize_unique(tags: Vec<String>, label: &str) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for raw in tags {
        let normalized = normalize_tag(&raw);
        if normalized.is_empty() {
            bail!("{label} contains an empty tag");
        }
        if seen.insert(normalized) {
            result.push(raw.trim().to_string());
        } else {
            warn!(table = label, tag = %raw, "duplicate rule tag normalized and ignored");
        }
    }
    Ok(result)
}
fn normalize_and_validate(mut config: RuleConfig) -> Result<RuleConfig> {
    if config.rules.version.trim().is_empty() {
        bail!("rules.version must not be empty");
    }
    config.rules.version = config.rules.version.trim().to_string();
    config.rules.blacklist.users = normalize_unique(config.rules.blacklist.users, "users")?;
    config.rules.blacklist.tags = normalize_unique(config.rules.blacklist.tags, "tags")?;
    config.rules.blacklist.watch = normalize_unique(config.rules.blacklist.watch, "watch")?;
    for combo in &mut config.rules.blacklist.combos {
        combo.name = combo.name.trim().to_string();
        if combo.name.is_empty() {
            bail!("rules.blacklist.combos contains an empty name");
        }
        if combo.any.is_empty() {
            bail!(
                "rules.blacklist.combos {:?} has an empty any list",
                combo.name
            );
        }
        if combo.action != "block" && combo.action != "review" {
            bail!(
                "rules.blacklist.combos {:?} action must be block or review",
                combo.name
            );
        }
        let label = format!("combos.{}", combo.name);
        combo.any = normalize_unique(std::mem::take(&mut combo.any), &label)?;
        combo.none = normalize_unique(std::mem::take(&mut combo.none), &label)?;
        let any: HashSet<_> = combo.any.iter().map(|tag| normalize_tag(tag)).collect();
        for tag in &combo.none {
            if any.contains(&normalize_tag(tag)) {
                bail!(
                    "rules.blacklist.combos {:?} has {tag:?} in both any and none",
                    combo.name
                );
            }
        }
    }
    config.rules.rating.block = normalize_unique(config.rules.rating.block, "rating.block")?;
    config.rules.rating.allow = normalize_unique(config.rules.rating.allow, "rating.allow")?;
    config.rules.tag_budget.ignore =
        normalize_unique(config.rules.tag_budget.ignore, "tag_budget.ignore")?;

    if config
        .rules
        .rating
        .block
        .iter()
        .any(|rating| rating != "r18g")
    {
        bail!("rules.rating.block only permits r18g");
    }
    if config
        .rules
        .tag_budget
        .ignore_suffixes
        .iter()
        .any(|suffix| suffix.trim().is_empty())
    {
        bail!("rules.tag_budget.ignore_suffixes contains an empty suffix");
    }
    if config.rules.dedup.on_conflict != "block" && config.rules.dedup.on_conflict != "review" {
        bail!("rules.dedup.on_conflict must be block or review");
    }
    if config.rules.size.on_fail != "review" && config.rules.size.on_fail != "block" {
        bail!("rules.size.on_fail must be review or block");
    }
    let watch: HashSet<_> = config
        .rules
        .blacklist
        .watch
        .iter()
        .map(|tag| normalize_tag(tag))
        .collect();
    for tag in &config.rules.blacklist.tags {
        if watch.contains(&normalize_tag(tag)) {
            bail!("tag {tag:?} is both in tags and watch");
        }
    }
    for tag in &config.rules.rating.block {
        if config.rules.rating.allow.contains(tag) {
            bail!("rating {tag:?} is both blocked and allowed");
        }
    }
    Ok(config)
}

pub fn content_tag_values(name: &str, translated_name: Option<&str>) -> Vec<String> {
    let mut values = vec![normalize_tag(name)];
    if let Some(translated) = translated_name {
        values.push(normalize_tag(translated));
    }
    values.retain(|tag| !tag.is_empty());
    values
}

pub fn is_content_tag(config: &RuleConfig, candidates: &[String]) -> bool {
    candidates.iter().any(|tag| {
        !config
            .rules
            .tag_budget
            .ignore
            .iter()
            .any(|ignore| normalize_tag(ignore) == *tag)
            && !config
                .rules
                .tag_budget
                .ignore_suffixes
                .iter()
                .any(|suffix| tag.ends_with(&normalize_tag(suffix)))
    })
}

pub fn content_tag_count(config: &RuleConfig, tags: &[(String, Option<String>)]) -> usize {
    let mut unique = HashSet::new();
    // 译名只是同一标签的另一写法，不能重复计数。
    for (name, _translated) in tags {
        let normalized = normalize_tag(name);
        if normalized.is_empty() {
            continue;
        }
        if is_content_tag(config, std::slice::from_ref(&normalized)) {
            unique.insert(normalized);
        }
    }
    unique.len()
}

pub fn author_blacklisted(config: &RuleConfig, candidates: &[String]) -> Option<String> {
    candidates.iter().find_map(|candidate| {
        let normalized = normalize_tag(candidate);
        config
            .rules
            .blacklist
            .users
            .iter()
            .any(|user| normalize_tag(user) == normalized)
            .then(|| candidate.clone())
    })
}

pub fn has_r18g_tag(tags: &HashSet<String>) -> bool {
    R18G_TAGS.iter().any(|tag| tags.contains(*tag))
}

pub fn blacklist_hits(config: &RuleConfig, tags: &HashSet<String>) -> Vec<String> {
    config
        .rules
        .blacklist
        .tags
        .iter()
        .filter(|rule| tags.contains(&normalize_tag(rule)))
        .map(|rule| format!("tag:{rule}"))
        .collect()
}

pub fn watch_hits(config: &RuleConfig, tags: &HashSet<String>) -> Vec<String> {
    config
        .rules
        .blacklist
        .watch
        .iter()
        .filter(|rule| tags.contains(&normalize_tag(rule)))
        .map(|rule| format!("watch:{rule}"))
        .collect()
}

pub fn combo_hits<'a>(
    config: &'a RuleConfig,
    tags: &HashSet<String>,
) -> Vec<(&'a ComboRule, String)> {
    config
        .rules
        .blacklist
        .combos
        .iter()
        .filter_map(|combo| {
            // 只要 `none` 出现，这条组合就整体不成立；哪怕 `any` 也命中。
            if combo
                .none
                .iter()
                .map(|rule| normalize_tag(rule))
                .any(|rule| tags.contains(&rule))
            {
                return None;
            }
            let hit = combo
                .any
                .iter()
                .map(|rule| normalize_tag(rule))
                .find(|rule| tags.contains(rule))?;
            Some((combo, format!("combo:{}:{hit}", combo.name)))
        })
        .collect()
}

/// 比较 `2026-11-22.2` 这类点分版本；数字段按数值比，混合段时数字更新。
pub fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    fn tokens(value: &str) -> Vec<&str> {
        value
            .split(|character: char| !character.is_alphanumeric())
            .filter(|token| !token.is_empty())
            .collect()
    }
    let left = tokens(left);
    let right = tokens(right);
    for (a, b) in left.iter().zip(right.iter()) {
        let ordering = match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => std::cmp::Ordering::Greater,
            (Err(_), Ok(_)) => std::cmp::Ordering::Less,
            (Err(_), Err(_)) => a.cmp(b),
        };
        if ordering != std::cmp::Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Block,
    Review,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Block => "block",
            Self::Review => "review",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleOutcome {
    pub decision: Decision,
    pub reason: String,
    pub matched: Vec<String>,
    pub needs_tagging: bool,
}

impl RuleOutcome {
    pub fn block(reason: impl Into<String>, matched: Vec<String>) -> Self {
        Self {
            decision: Decision::Block,
            reason: reason.into(),
            matched,
            needs_tagging: false,
        }
    }

    pub fn review(reason: impl Into<String>, matched: Vec<String>) -> Self {
        Self {
            decision: Decision::Review,
            reason: reason.into(),
            matched,
            needs_tagging: false,
        }
    }

    pub fn review_public(reason: impl Into<String>, matched: Vec<String>) -> Self {
        Self::review(reason, matched)
    }

    pub fn allow(reason: impl Into<String>) -> Self {
        Self {
            decision: Decision::Allow,
            reason: reason.into(),
            matched: Vec::new(),
            needs_tagging: false,
        }
    }
}

/// 网页侧独立筛查对象；只有作者、标签与尺寸，不依赖入库数据库。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebScreenSubject {
    pub author_ids: Vec<String>,
    pub tags: Vec<(String, Option<String>)>,
    pub width: u32,
    pub height: u32,
}

/// 网页墙独立执行的硬拦截：作者/标签黑名单、R18G、block 组合与尺寸下限。
///
/// `watch` 只用于入库复核，不在网页墙拦截；`review` 组合同样只影响入库。
pub fn screen_web(config: &RuleConfig, subject: &WebScreenSubject) -> RuleOutcome {
    if let Some(hit) = author_blacklisted(config, &subject.author_ids) {
        return RuleOutcome::block("author blacklist", vec![format!("user:{hit}")]);
    }

    let tags = subject
        .tags
        .iter()
        .flat_map(|(name, translated)| content_tag_values(name, translated.as_deref()))
        .collect::<HashSet<_>>();

    if has_r18g_tag(&tags) {
        return RuleOutcome::block("r18g", vec!["rating:tag".to_string()]);
    }

    let hits = blacklist_hits(config, &tags);
    if !hits.is_empty() {
        return RuleOutcome::block("tag blacklist", hits);
    }

    let combos = combo_hits(config, &tags);
    if combos.iter().any(|(combo, _)| combo.action == "block") {
        return RuleOutcome::block(
            "combo rule",
            combos
                .iter()
                .filter(|(combo, _)| combo.action == "block")
                .map(|(_, hit)| hit.clone())
                .collect(),
        );
    }

    if subject.width > 0
        && subject.height > 0
        && (subject.width < config.rules.size.min_width
            || subject.height < config.rules.size.min_height)
        && config.rules.size.on_fail == "block"
    {
        return RuleOutcome::block("size below minimum", vec!["size:low".to_string()]);
    }

    RuleOutcome::allow("all rules passed")
}
#[cfg(test)]
mod tests {
    use super::*;

    fn config(tags: &[&str], watch: &[&str]) -> RuleConfig {
        RuleConfig {
            rules: RulesSection {
                blacklist: Blacklist {
                    users: vec!["blocked-author".to_string()],
                    tags: tags.iter().map(|tag| tag.to_string()).collect(),
                    watch: watch.iter().map(|tag| tag.to_string()).collect(),
                    ..Blacklist::default()
                },
                ..RulesSection::default()
            },
        }
    }

    fn base_subject() -> WebScreenSubject {
        WebScreenSubject {
            author_ids: vec!["author".to_string()],
            tags: (0..5).map(|index| (format!("tag{index}"), None)).collect(),
            width: 800,
            height: 800,
        }
    }

    fn combo_config(combos: &str) -> Arc<RuleConfig> {
        load_str(&format!(
            r#"
[rules]
version = "v1"
{combos}
"#
        ))
        .unwrap()
        .config
    }

    #[test]
    fn normalization_is_case_and_width_insensitive() {
        assert_eq!(normalize_tag("  ＡＢＣ  "), "abc");
        assert_eq!(normalize_tag("R-18G"), "r-18g");
        let parsed = load_str(
            r#"
[rules]
version = "v1"
[rules.blacklist]
users = ["A", "ａ"]
tags = ["QOS", "qos"]
watch = ["tentacle"]
"#,
        )
        .unwrap();
        assert_eq!(parsed.config.rules.blacklist.users, vec!["A"]);
        assert_eq!(parsed.config.rules.blacklist.tags, vec!["QOS"]);
    }

    #[test]
    fn config_validation_rejects_conflicts() {
        let error = load_str(
            r#"
[rules]
version = "v1"
[rules.blacklist]
tags = ["same"]
watch = ["SAME"]
"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("both in tags and watch"));

        let error = load_str(
            r#"
[rules]
version = "v1"
[[rules.blacklist.combos]]
name = "bad"
any = ["1boy"]
none = ["1BOY"]
"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("in both any and none"));
    }

    #[test]
    fn author_candidates_cover_external_and_prefixed_ids() {
        let config = config(&[], &[]);
        assert_eq!(
            author_blacklisted(&config, &["blocked-author".to_string()]),
            Some("blocked-author".to_string())
        );
        assert_eq!(author_blacklisted(&config, &["other".to_string()]), None);
        assert_eq!(
            author_blacklisted(&config, &["  BLOCKED-AUTHOR ".to_string()]),
            Some("  BLOCKED-AUTHOR ".to_string())
        );
    }

    #[test]
    fn r18g_is_blocked_by_tag() {
        let mut subject = base_subject();
        subject.tags.push(("R-18G".to_string(), None));
        let outcome = screen_web(&config(&[], &[]), &subject);
        assert_eq!(outcome.decision, Decision::Block);
        assert_eq!(outcome.reason, "r18g");
        assert_eq!(outcome.matched, vec!["rating:tag"]);
    }

    #[test]
    fn tag_blacklist_uses_translated_names() {
        let mut subject = base_subject();
        subject.tags = vec![("日本語".to_string(), Some("blocked".to_string()))];
        let outcome = screen_web(&config(&["blocked"], &[]), &subject);
        assert_eq!(outcome.decision, Decision::Block);
        assert_eq!(outcome.matched, vec!["tag:blocked"]);
    }

    #[test]
    fn watch_tags_do_not_block_on_web() {
        let mut subject = base_subject();
        subject.tags = vec![("Tentacle".to_string(), None)];
        let outcome = screen_web(&config(&[], &["tentacle"]), &subject);
        assert_eq!(outcome.decision, Decision::Allow);
    }

    #[test]
    fn combo_none_vetoes_any_and_review_combos_do_not_block() {
        let config = combo_config(
            r#"
[[rules.blacklist.combos]]
name = "male_only"
any = ["1boy", "2boys"]
none = ["1girl"]
action = "block"
"#,
        );
        let mut subject = base_subject();
        subject.tags = vec![("1boy".to_string(), None), ("1girl".to_string(), None)];
        assert_eq!(screen_web(&config, &subject).decision, Decision::Allow);

        let config = combo_config(
            r#"
[[rules.blacklist.combos]]
name = "male_only"
any = ["1boy", "2boys"]
none = ["1girl"]
action = "review"
"#,
        );
        let mut subject = base_subject();
        subject.tags = vec![("1boy".to_string(), None)];
        assert_eq!(screen_web(&config, &subject).decision, Decision::Allow);
    }

    #[test]
    fn block_combo_matches_any() {
        let config = combo_config(
            r#"
[[rules.blacklist.combos]]
name = "creature_only"
any = ["pokemon", "creature"]
none = ["1girl", "1boy"]
action = "block"
"#,
        );
        let mut subject = base_subject();
        subject.tags = vec![("pokemon".to_string(), None)];
        let outcome = screen_web(&config, &subject);
        assert_eq!(outcome.decision, Decision::Block);
        assert_eq!(outcome.reason, "combo rule");
        assert_eq!(outcome.matched, vec!["combo:creature_only:pokemon"]);
    }

    #[test]
    fn size_only_blocks_when_on_fail_is_block_and_dimensions_are_known() {
        let mut subject = base_subject();
        subject.width = 100;
        let review = config(&[], &[]);
        assert_eq!(screen_web(&review, &subject).decision, Decision::Allow);

        let mut block = config(&[], &[]);
        block.rules.size.on_fail = "block".to_string();
        let outcome = screen_web(&block, &subject);
        assert_eq!(outcome.decision, Decision::Block);
        assert_eq!(outcome.reason, "size below minimum");

        subject.width = 0;
        assert_eq!(screen_web(&block, &subject).decision, Decision::Allow);
    }

    #[test]
    fn content_tags_exclude_ignored_names_and_suffixes() {
        let config = config(&[], &[]);
        let tags = vec![
            ("オリジナル".to_string(), Some("original".to_string())),
            ("1000users入り".to_string(), None),
            ("girl".to_string(), Some("女の子".to_string())),
        ];
        assert_eq!(content_tag_count(&config, &tags), 1);
        assert!(is_content_tag(&config, &["girl".to_string()]));
        assert!(!is_content_tag(&config, &["original".to_string()]));
    }

    #[test]
    fn version_compare_handles_numeric_segments() {
        assert_eq!(
            compare_versions("2026-11-22.1", "2026-11-22.2"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            compare_versions("2026-11-22.10", "2026-11-22.9"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_versions("2026-11-22.1", "2026-11-22.1"),
            std::cmp::Ordering::Equal
        );
    }
}
