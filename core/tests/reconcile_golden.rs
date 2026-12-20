use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sumpair_core::model::{
    CategorySource, Confidence, Disposition, EvidenceKind, EvidenceRule, Row, SourceKind,
    SourceStatus, TypedRef,
};
use sumpair_core::reconcile::{
    CardStatementSummary, ReconcileConfig, ReconcileInput, ReconcileOutput, reconcile,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct InputRow {
    id: String,
    date: String,
    amount_minor: i64,
    source: String,
    source_kind: SourceKind,
    account: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    payee: Option<String>,
    #[serde(default)]
    refs: Vec<TypedRef>,
    #[serde(default = "default_currency")]
    currency: String,
    #[serde(default)]
    source_file_id: Option<String>,
    #[serde(default = "default_sign_inferred")]
    sign_inferred: bool,
    #[serde(default = "default_source_status")]
    source_status: SourceStatus,
    #[serde(default = "default_disposition")]
    disposition: Disposition,
    #[serde(default)]
    warnings: Vec<String>,
}

fn default_currency() -> String {
    "INR".to_string()
}

fn default_sign_inferred() -> bool {
    true
}

fn default_source_status() -> SourceStatus {
    SourceStatus::Success
}

fn default_disposition() -> Disposition {
    Disposition::Posted
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Scenario {
    config: ReconcileConfig,
    rows: Vec<InputRow>,
    card_statements: Vec<CardStatementSummary>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenProjection {
    rows_in: usize,
    rows: Vec<GoldenRow>,
    consumed: Vec<GoldenRow>,
    dropped: Vec<GoldenRow>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenRow {
    id: String,
    date: String,
    amount_minor: i64,
    sign_inferred: bool,
    currency: String,
    disposition: Disposition,
    warnings: Vec<String>,
    evidence: Vec<GoldenEvidence>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenEvidence {
    kind: EvidenceKind,
    rule: EvidenceRule,
    related_ids: Vec<String>,
    confidence: Confidence,
}

fn build_row(input: InputRow) -> Row {
    let source_file_id = input
        .source_file_id
        .unwrap_or_else(|| format!("file-{}", input.id));
    Row {
        id: input.id,
        schema_version: 1,
        date: input.date,
        amount_minor: input.amount_minor,
        sign_inferred: input.sign_inferred,
        currency: input.currency,
        description: input.description,
        payee: input.payee,
        refs: input.refs,
        source: input.source,
        source_kind: input.source_kind,
        source_file_id,
        source_file_label: None,
        adapter: "fixture@1.0.0".to_string(),
        account_key: Some(input.account.clone()),
        account_id: None,
        account_label: format!("{} account", input.account),
        balance_after_minor: None,
        source_status: input.source_status,
        disposition: input.disposition,
        evidence: Vec::new(),
        warnings: input.warnings,
        label: String::new(),
        category: String::new(),
        category_source: CategorySource::None,
        merchant_hint: None,
        hint_source: None,
        session_id: "session-golden".to_string(),
        edited: false,
    }
}

fn golden_row(row: &Row) -> GoldenRow {
    GoldenRow {
        id: row.id.clone(),
        date: row.date.clone(),
        amount_minor: row.amount_minor,
        sign_inferred: row.sign_inferred,
        currency: row.currency.clone(),
        disposition: row.disposition,
        warnings: row.warnings.clone(),
        evidence: row
            .evidence
            .iter()
            .map(|record| GoldenEvidence {
                kind: record.kind,
                rule: record.rule,
                related_ids: record.related_ids.clone(),
                confidence: record.confidence,
            })
            .collect(),
    }
}

fn project(output: &ReconcileOutput) -> GoldenProjection {
    GoldenProjection {
        rows_in: output.rows_in(),
        rows: output.rows.iter().map(golden_row).collect(),
        consumed: output.consumed.iter().map(golden_row).collect(),
        dropped: output.dropped.iter().map(golden_row).collect(),
    }
}

fn load_json<T: for<'de> Deserialize<'de>>(path: &Path) -> T {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

#[test]
fn golden_reconcile_fixtures_match() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/reconcile");
    let mut scenarios: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap_or_else(|error| panic!("read {}: {error}", root.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            path.is_dir().then_some(path)
        })
        .collect();
    scenarios.sort();
    assert!(
        scenarios.len() >= 10,
        "expected reconciliation golden scenarios under {}",
        root.display()
    );

    for directory in scenarios {
        let scenario: Scenario = load_json(&directory.join("input.json"));
        let expected: GoldenProjection = load_json(&directory.join("expected.json"));
        let rows_in = scenario.rows.len();
        let input = ReconcileInput {
            rows: scenario.rows.into_iter().map(build_row).collect(),
            card_statements: scenario.card_statements,
        };
        let config = scenario.config;
        let output = reconcile(input.clone(), &config);
        let repeated = reconcile(input, &config);

        assert_eq!(
            output,
            repeated,
            "reconciliation must be deterministic for {}",
            directory.display()
        );
        assert_eq!(
            output.rows_in(),
            rows_in,
            "row accounting failed for {}",
            directory.display()
        );
        assert_eq!(
            output.rows_in(),
            output.surviving() + output.consumed.len() + output.dropped.len()
        );
        for removed in output.consumed.iter().chain(output.dropped.iter()) {
            assert!(
                !removed.evidence.is_empty(),
                "removed row {} in {} must carry evidence",
                removed.id,
                directory.display()
            );
        }
        for row in output
            .rows
            .iter()
            .chain(output.consumed.iter())
            .chain(output.dropped.iter())
        {
            for record in &row.evidence {
                assert!(!record.detail.is_empty());
                assert_eq!(record.engine_version, config.engine_version);
                assert_eq!(record.rule_version, config.rule_version);
                assert!(
                    !record.detail.contains("account_key"),
                    "evidence detail must stay human-readable"
                );
            }
        }
        assert!(
            output
                .rows
                .windows(2)
                .all(|pair| (&pair[0].date, &pair[0].id) <= (&pair[1].date, &pair[1].id)),
            "surviving rows must be stably sorted in {}",
            directory.display()
        );
        assert_eq!(
            project(&output),
            expected,
            "golden mismatch for {}",
            directory.display()
        );
    }
}
