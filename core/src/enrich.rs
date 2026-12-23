//! Ordered user-rule enrichment (stage 7 of `docs/RECONCILIATION.md` §3, §10).
//!
//! Rules map narration/payee patterns to a normalized merchant name, label, and category.
//! User rules run before community/builtin rules, higher priority first, and never overwrite
//! user edits. Unmatched rows are left untouched and stay visible.

use std::collections::BTreeMap;
use std::fmt;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::model::{CategorySource, Row};

/// Supported match engine for a [`Rule`]. Only regex matching exists in Phase 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMatchType {
    Regex,
}

/// Text field(s) a rule matches against (`DATA_MODEL.md` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleField {
    #[serde(rename = "payee")]
    Payee,
    #[serde(rename = "description")]
    Description,
    #[serde(rename = "payee+description")]
    PayeeAndDescription,
}

/// Pattern and target text for a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleMatch {
    #[serde(rename = "type")]
    pub kind: RuleMatchType,
    pub pattern: String,
    pub on: RuleField,
}

/// Origin of a rule; user rules outrank community and builtin rules (`RECONCILIATION.md` §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSource {
    #[default]
    User,
    Community,
    Builtin,
}

impl RuleSource {
    fn rank(self) -> u8 {
        match self {
            Self::User => 0,
            Self::Community => 1,
            Self::Builtin => 2,
        }
    }
}

/// Local provider/category rule (`DATA_MODEL.md` §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub rule_id: String,
    #[serde(rename = "match")]
    pub matcher: RuleMatch,
    pub name: String,
    pub label: String,
    pub category: String,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub source: RuleSource,
}

/// Invalid rule definitions fail enrichment loudly instead of silently skipping rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnrichmentError {
    EmptyPattern {
        rule_id: String,
    },
    InvalidPattern {
        rule_id: String,
        pattern: String,
        message: String,
    },
}

impl fmt::Display for EnrichmentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPattern { rule_id } => {
                write!(formatter, "rule {rule_id}: match pattern must not be empty")
            }
            Self::InvalidPattern {
                rule_id,
                pattern,
                message,
            } => write!(
                formatter,
                "rule {rule_id}: invalid match pattern `{pattern}`: {message}"
            ),
        }
    }
}

impl std::error::Error for EnrichmentError {}

/// Counts from one enrichment pass, keyed by rule id for deterministic reporting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichmentReport {
    pub matched: usize,
    pub unmatched: usize,
    pub by_rule: BTreeMap<String, usize>,
}

struct CompiledRule<'a> {
    rule: &'a Rule,
    regex: Regex,
}

fn compile_rules(rules: &[Rule]) -> Result<Vec<CompiledRule<'_>>, EnrichmentError> {
    let mut ordered: Vec<&Rule> = rules.iter().collect();
    ordered.sort_by(|left, right| {
        left.source
            .rank()
            .cmp(&right.source.rank())
            .then_with(|| right.priority.cmp(&left.priority))
    });
    let mut compiled = Vec::with_capacity(ordered.len());
    for rule in ordered {
        let pattern = rule.matcher.pattern.trim();
        if pattern.is_empty() {
            return Err(EnrichmentError::EmptyPattern {
                rule_id: rule.rule_id.clone(),
            });
        }
        let source = format!(r"(?i)\b(?:{pattern})\b");
        let regex = Regex::new(&source).map_err(|error| EnrichmentError::InvalidPattern {
            rule_id: rule.rule_id.clone(),
            pattern: rule.matcher.pattern.clone(),
            message: error.to_string(),
        })?;
        compiled.push(CompiledRule { rule, regex });
    }
    Ok(compiled)
}

fn matching_text<'a>(row: &'a Row, field: RuleField) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    match field {
        RuleField::Payee => Cow::Borrowed(row.payee.as_deref().unwrap_or("")),
        RuleField::Description => Cow::Borrowed(row.description.as_str()),
        RuleField::PayeeAndDescription => {
            match row.payee.as_deref().filter(|payee| !payee.is_empty()) {
                Some(payee) => Cow::Owned(format!("{payee} {}", row.description)),
                None => Cow::Borrowed(row.description.as_str()),
            }
        }
    }
}

/// Apply ordered rules to surviving rows (`RECONCILIATION.md` §10).
///
/// Matching is case-insensitive with word boundaries. Rules are ordered user first (then
/// community, builtin), higher `priority` first, original order last; the first match wins.
/// Rows marked `edited` or already carrying a `user` category are never overwritten. A matched
/// rule fills `payee` (from `name`), `label`, and `category` (`category_source: rule`) when the
/// corresponding rule field is non-empty.
pub fn enrich(rows: &mut [Row], rules: &[Rule]) -> Result<EnrichmentReport, EnrichmentError> {
    let compiled = compile_rules(rules)?;
    let mut report = EnrichmentReport::default();
    if compiled.is_empty() {
        report.unmatched = rows
            .iter()
            .filter(|row| !row.edited && row.category_source != CategorySource::User)
            .count();
        return Ok(report);
    }
    for row in rows.iter_mut() {
        if row.edited || row.category_source == CategorySource::User {
            continue;
        }
        let mut matched = false;
        for candidate in &compiled {
            let text = matching_text(row, candidate.rule.matcher.on);
            if !candidate.regex.is_match(&text) {
                continue;
            }
            let rule = candidate.rule;
            if !rule.name.is_empty() {
                row.payee = Some(rule.name.clone());
            }
            if !rule.label.is_empty() {
                row.label = rule.label.clone();
            }
            if !rule.category.is_empty() {
                row.category = rule.category.clone();
                row.category_source = CategorySource::Rule;
            }
            *report.by_rule.entry(rule.rule_id.clone()).or_insert(0) += 1;
            report.matched += 1;
            matched = true;
            break;
        }
        if !matched {
            report.unmatched += 1;
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Disposition, Row, SourceKind, SourceStatus};

    fn row(description: &str, payee: Option<&str>) -> Row {
        Row {
            id: "row-enrich".into(),
            schema_version: 1,
            date: "2026-06-02".into(),
            amount_minor: -100,
            sign_inferred: true,
            currency: "INR".into(),
            description: description.into(),
            payee: payee.map(str::to_string),
            refs: vec![],
            source: "HDFC".into(),
            source_kind: SourceKind::Bank,
            source_file_id: "input-1".into(),
            source_file_label: None,
            adapter: "test@1.0.0".into(),
            account_key: Some("opaque".into()),
            account_id: None,
            account_label: "Test".into(),
            balance_after_minor: None,
            source_status: SourceStatus::Success,
            disposition: Disposition::Posted,
            evidence: vec![],
            warnings: vec![],
            label: String::new(),
            category: String::new(),
            category_source: CategorySource::None,
            merchant_hint: None,
            hint_source: None,
            session_id: "session-test".into(),
            edited: false,
        }
    }

    fn rule(
        rule_id: &str,
        pattern: &str,
        on: RuleField,
        name: &str,
        label: &str,
        category: &str,
        priority: i32,
    ) -> Rule {
        Rule {
            rule_id: rule_id.into(),
            matcher: RuleMatch {
                kind: RuleMatchType::Regex,
                pattern: pattern.into(),
                on,
            },
            name: name.into(),
            label: label.into(),
            category: category.into(),
            priority,
            source: RuleSource::User,
        }
    }

    #[test]
    fn rules_match_in_order_with_word_boundaries() {
        let rules = [
            rule(
                "generic",
                "SHOP",
                RuleField::Description,
                "Generic Shop",
                "Shopping",
                "Shopping",
                1,
            ),
            rule(
                "specific",
                "EXAMPLE SHOP",
                RuleField::PayeeAndDescription,
                "Example Shop",
                "Example",
                "Groceries",
                10,
            ),
        ];
        let mut rows = [
            row("UPI-EXAMPLE SHOP-123", Some("Example Shop")),
            row("UPI-SHOPPING-123", Some("Shopping Place")),
        ];
        let report = enrich(&mut rows, &rules).unwrap();
        assert_eq!(report.matched, 1);
        assert_eq!(report.unmatched, 1);
        assert_eq!(report.by_rule["specific"], 1);
        assert_eq!(rows[0].payee.as_deref(), Some("Example Shop"));
        assert_eq!(rows[0].label, "Example");
        assert_eq!(rows[0].category, "Groceries");
        assert_eq!(rows[0].category_source, CategorySource::Rule);
        assert_eq!(rows[1].label, "");
        assert_eq!(rows[1].category_source, CategorySource::None);
    }

    #[test]
    fn user_rules_outrank_community_even_with_lower_priority() {
        let mut user = rule(
            "user-low",
            "SYNTH",
            RuleField::Description,
            "User name",
            "",
            "User",
            0,
        );
        user.source = RuleSource::User;
        let mut community = rule(
            "community-high",
            "SYNTH",
            RuleField::Description,
            "Community name",
            "",
            "Community",
            100,
        );
        community.source = RuleSource::Community;
        let mut rows = [row("SYNTH", None)];
        enrich(&mut rows, &[community, user]).unwrap();
        assert_eq!(rows[0].category, "User");
        assert_eq!(rows[0].label, "");
        assert_eq!(rows[0].category_source, CategorySource::Rule);
    }

    #[test]
    fn never_overwrites_user_edits_or_user_category() {
        let rules = [rule(
            "shop",
            "SHOP",
            RuleField::Description,
            "Example Shop",
            "Example",
            "Groceries",
            1,
        )];
        let mut edited = row("UPI-SHOP", None);
        edited.edited = true;
        edited.label = "Manual".into();
        edited.category = "Manual category".into();
        edited.category_source = CategorySource::Rule;
        let mut user = row("UPI-SHOP", None);
        user.category = "My category".into();
        user.category_source = CategorySource::User;
        let mut rows = [edited, user];
        let report = enrich(&mut rows, &rules).unwrap();
        assert_eq!(report.matched, 0);
        assert_eq!(rows[0].label, "Manual");
        assert_eq!(rows[0].category, "Manual category");
        assert_eq!(rows[1].category, "My category");
        assert_eq!(rows[1].category_source, CategorySource::User);
    }

    #[test]
    fn invalid_patterns_fail_loudly() {
        let rules = [rule("bad", "(", RuleField::Description, "", "", "", 0)];
        let mut rows = [row("anything", None)];
        let error = enrich(&mut rows, &rules).unwrap_err();
        assert!(matches!(error, EnrichmentError::InvalidPattern { .. }));
        assert!(error.to_string().contains("rule bad"));

        let empty = [rule("empty", " ", RuleField::Description, "", "", "", 0)];
        assert!(matches!(
            enrich(&mut rows, &empty),
            Err(EnrichmentError::EmptyPattern { .. })
        ));
    }

    #[test]
    fn rule_deserializes_from_data_model_shape() {
        let value = serde_json::json!({
            "rule_id": "rule-1",
            "match": {
                "type": "regex",
                "pattern": "BLINKIT",
                "on": "payee+description"
            },
            "name": "Blinkit",
            "label": "Groceries",
            "category": "Groceries",
            "priority": 10,
            "source": "user"
        });
        let parsed: Rule = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.matcher.on, RuleField::PayeeAndDescription);
        assert_eq!(parsed.priority, 10);
        assert_eq!(parsed.source, RuleSource::User);

        let unknown = serde_json::json!({
            "rule_id": "rule-1",
            "match": { "type": "regex", "pattern": "x", "on": "payee", "extra": 1 },
            "name": "",
            "label": "",
            "category": ""
        });
        assert!(serde_json::from_value::<Rule>(unknown).is_err());
    }
}
