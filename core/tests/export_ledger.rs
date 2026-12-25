use std::collections::BTreeMap;

use serde_json::Value;
use sumpair_core::export::{
    ExportOptions, ProvenanceLevel, export_csv, export_csv_with, export_json, export_json_with,
};
use sumpair_core::model::{
    CategorySource, Confidence, Disposition, Evidence, EvidenceKind, EvidenceRule, RefType, Row,
    SourceKind, SourceStatus, TypedRef,
};
use sumpair_core::reconcile::{ReconcileConfig, ReconcileInput, reconcile};
use sumpair_core::{ENGINE_VERSION, RULE_VERSION};

fn sample_row(
    id: &str,
    date: &str,
    amount_minor: i64,
    disposition: Disposition,
    source_kind: SourceKind,
) -> Row {
    Row {
        id: id.to_string(),
        schema_version: 1,
        date: date.to_string(),
        amount_minor,
        sign_inferred: true,
        currency: "INR".to_string(),
        description: format!("DESC-{id}"),
        payee: Some("Synthetic Shop".to_string()),
        refs: vec![TypedRef {
            kind: RefType::Utr,
            value: "REF-ONLY-VALUE".to_string(),
        }],
        source: "HDFC".to_string(),
        source_kind,
        source_file_id: "input-1".to_string(),
        source_file_label: Some("Synthetic HDFC Jan".to_string()),
        adapter: "hdfc_savings_pdf@1.0.0".to_string(),
        account_key: Some("SECRET-ACCOUNT-KEY".to_string()),
        account_id: Some("acct-1".to_string()),
        account_label: "Synthetic account".to_string(),
        balance_after_minor: Some(100000),
        source_status: SourceStatus::Success,
        disposition,
        evidence: Vec::new(),
        warnings: Vec::new(),
        label: "Shop label".to_string(),
        category: "Groceries".to_string(),
        category_source: CategorySource::Rule,
        merchant_hint: Some("Example hint".to_string()),
        hint_source: Some("PHONEPE".to_string()),
        session_id: "session-a".to_string(),
        edited: false,
    }
}

fn evidence(
    kind: EvidenceKind,
    rule: EvidenceRule,
    related_ids: &[&str],
    detail: &str,
) -> Evidence {
    Evidence {
        kind,
        rule,
        related_ids: related_ids.iter().map(|id| (*id).to_string()).collect(),
        detail: detail.to_string(),
        confidence: Confidence::High,
        engine_version: ENGINE_VERSION.to_string(),
        rule_version: RULE_VERSION.to_string(),
    }
}

fn export_rows() -> Vec<Row> {
    let mut own = sample_row(
        "A1",
        "2026-08-18",
        -15000,
        Disposition::OwnTransfer,
        SourceKind::Bank,
    );
    own.payee = Some("SELF TRANSFER".to_string());
    own.balance_after_minor = Some(85000);
    own.evidence = vec![evidence(
        EvidenceKind::OwnTransfer,
        EvidenceRule::OwnTransferRef,
        &["A1", "A2"],
        "DETAIL-ONLY own transfer",
    )];

    let mut card = sample_row(
        "C1",
        "2026-08-18",
        -25000,
        Disposition::CardSettlement,
        SourceKind::Card,
    );
    card.payee = None;
    card.account_id = None;
    card.label.clear();
    card.category.clear();
    card.category_source = CategorySource::None;
    card.source_file_id = "input-2".to_string();
    card.source_file_label = None;
    card.evidence = vec![evidence(
        EvidenceKind::CardSettlement,
        EvidenceRule::SettlementMarkerAmount,
        &["C1", "CARD-STATEMENT"],
        "DETAIL-ONLY card settlement",
    )];

    let mut posted = sample_row(
        "B2",
        "2026-08-19",
        -50000,
        Disposition::Posted,
        SourceKind::Bank,
    );
    posted.source_file_label = Some("Sanitized label".to_string());
    posted.edited = true;
    posted.evidence = vec![evidence(
        EvidenceKind::MergeWrapper,
        EvidenceRule::Exact,
        &["W2", "B2"],
        "DETAIL-ONLY exact merge",
    )];

    let mut warning = sample_row(
        "W1",
        "2026-08-20",
        12345,
        Disposition::Warning,
        SourceKind::Bank,
    );
    warning.sign_inferred = false;
    warning.warnings = vec![
        "sign unknown; row kept for review".to_string(),
        "second warning".to_string(),
    ];

    let merged = sample_row(
        "MERGED-ROW",
        "2026-08-17",
        -1000,
        Disposition::Merged,
        SourceKind::Wrapper,
    );
    let dropped = sample_row(
        "DROPPED-ROW",
        "2026-08-16",
        1000,
        Disposition::Dropped,
        SourceKind::Bank,
    );

    vec![merged, posted, warning, dropped, own, card]
}

fn source_hashes() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("input-1".to_string(), "a".repeat(64)),
        ("input-2".to_string(), "b".repeat(64)),
    ])
}

#[test]
fn json_full_default_projects_survivors_and_round_trips() {
    let rows = export_rows();
    let exported = export_json(&rows).unwrap();
    assert!(!exported.contains("SECRET-ACCOUNT-KEY"));
    assert!(!exported.contains("account_key"));
    assert!(!exported.contains("MERGED-ROW"));
    assert!(!exported.contains("DROPPED-ROW"));
    assert!(!exported.contains("DETAIL-ONLY merged"));
    assert!(!exported.contains("DETAIL-ONLY dedupe"));

    let value: Value = serde_json::from_str(&exported).unwrap();
    let objects = value.as_array().unwrap();
    assert_eq!(objects.len(), 4);
    let ids: Vec<&str> = objects
        .iter()
        .map(|object| object["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["A1", "C1", "B2", "W1"]);
    for object in objects {
        assert!(object.get("account_key").is_none());
        assert_eq!(object["engine_version"], ENGINE_VERSION);
        assert_eq!(object["rule_version"], RULE_VERSION);
        assert!(object.get("refs").is_some());
        assert_eq!(object["source_file_sha256"], Value::Null);
    }

    let card = &objects[1];
    assert_eq!(card["payee"], Value::Null);
    assert_eq!(card["account_id"], Value::Null);
    assert_eq!(card["category_source"], "none");
    let posted = &objects[2];
    assert_eq!(posted["amount_minor"], -50000);
    assert_eq!(posted["session_id"], "session-a");
    assert_eq!(posted["source_file_label"], "Sanitized label");
    assert_eq!(posted["refs"][0]["value"], "REF-ONLY-VALUE");
    assert_eq!(posted["evidence"][0]["detail"], "DETAIL-ONLY exact merge");
    assert_eq!(posted["evidence"][0]["kind"], "merge_wrapper");
    assert_eq!(posted["evidence"][0]["rule"], "exact");
    assert_eq!(posted["evidence"][0]["related_ids"][0], "W2");
    assert_eq!(posted["edited"], true);
    let warning = &objects[3];
    assert_eq!(warning["sign_inferred"], false);
    assert_eq!(warning["amount_minor"], 12345);
    assert_eq!(warning["warnings"].as_array().unwrap().len(), 2);

    let round_tripped: Vec<Row> = serde_json::from_str(&exported).unwrap();
    assert_eq!(round_tripped.len(), 4);
    let mut expected: BTreeMap<String, Row> = rows
        .into_iter()
        .filter(|row| row.disposition.is_surviving())
        .map(|mut row| {
            row.account_key = None;
            (row.id.clone(), row)
        })
        .collect();
    for row in round_tripped {
        let original = expected
            .remove(&row.id)
            .unwrap_or_else(|| panic!("unexpected exported row {}", row.id));
        assert_eq!(row, original);
    }
    assert!(expected.is_empty());
}

#[test]
fn json_ids_and_custom_options_respect_provenance() {
    let rows = export_rows();
    let options = ExportOptions {
        provenance: ProvenanceLevel::Ids,
        engine_version: "engine-test".to_string(),
        rule_version: "rule-test".to_string(),
        source_file_hashes: source_hashes(),
        source_file_hashes_by_session: Default::default(),
    };
    let exported = export_json_with(&rows, &options).unwrap();
    assert!(!exported.contains("SECRET-ACCOUNT-KEY"));
    assert!(!exported.contains("REF-ONLY-VALUE"));
    assert!(!exported.contains("DETAIL-ONLY"));
    let value: Value = serde_json::from_str(&exported).unwrap();
    let objects = value.as_array().unwrap();
    assert_eq!(objects.len(), 4);
    for object in objects {
        for key in [
            "account_key",
            "refs",
            "source_file_id",
            "source_file_label",
            "source_file_sha256",
            "detail",
            "balance_after_minor",
            "source_status",
            "merchant_hint",
            "hint_source",
            "edited",
        ] {
            assert!(object.get(key).is_none(), "unexpected key {key}");
        }
        assert_eq!(object["engine_version"], "engine-test");
        assert_eq!(object["rule_version"], "rule-test");
        assert!(object["evidence"].is_array());
        assert!(object["warnings"].is_array());
    }
    let posted = objects.iter().find(|object| object["id"] == "B2").unwrap();
    assert_eq!(posted["evidence"][0]["kind"], "merge_wrapper");
    assert_eq!(posted["evidence"][0]["rule"], "exact");
    assert_eq!(
        posted["evidence"][0]["related_ids"],
        serde_json::json!(["W2", "B2"])
    );
    assert_eq!(posted["evidence"][0]["confidence"], "high");

    let full_options = ExportOptions {
        provenance: ProvenanceLevel::Full,
        engine_version: "engine-test".to_string(),
        rule_version: "rule-test".to_string(),
        source_file_hashes: source_hashes(),
        source_file_hashes_by_session: Default::default(),
    };
    let full = export_json_with(&rows, &full_options).unwrap();
    assert!(full.contains("DETAIL-ONLY exact merge"));
    let full_value: Value = serde_json::from_str(&full).unwrap();
    let full_posted = full_value
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["id"] == "B2")
        .unwrap();
    assert_eq!(full_posted["source_file_sha256"], "a".repeat(64));
    assert_eq!(full_posted["source_file_id"], "input-1");
    assert_eq!(full_posted["source_file_label"], "Sanitized label");
}

#[test]
fn csv_exports_lossy_projection_in_stable_order() {
    let rows = export_rows();
    let exported = export_csv(&rows).unwrap();
    assert!(exported.ends_with('\n'));
    assert!(!exported.contains('\r'));
    assert!(!exported.contains("SECRET-ACCOUNT-KEY"));
    assert!(!exported.contains("DETAIL-ONLY"));
    assert!(!exported.contains("REF-ONLY-VALUE"));
    assert!(!exported.contains("MERGED-ROW"));
    assert!(!exported.contains("DROPPED-ROW"));

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(exported.as_bytes());
    let headers = reader.headers().unwrap().clone();
    assert_eq!(
        headers,
        csv::StringRecord::from(vec![
            "id",
            "schema_version",
            "session_id",
            "date",
            "amount_minor",
            "sign_inferred",
            "currency",
            "description",
            "payee",
            "label",
            "category",
            "category_source",
            "source",
            "source_kind",
            "account_id",
            "account_label",
            "disposition",
            "warnings",
            "adapter",
            "engine_version",
            "rule_version",
            "evidence_kinds",
            "evidence_rules",
            "evidence_related_ids",
        ])
    );
    let records: Vec<csv::StringRecord> = reader.records().map(Result::unwrap).collect();
    assert_eq!(records.len(), 4);
    let ids: Vec<&str> = records
        .iter()
        .map(|record| record.get(0).unwrap())
        .collect();
    assert_eq!(ids, ["A1", "C1", "B2", "W1"]);

    let card = &records[1];
    assert_eq!(card.get(8), Some(""));
    assert_eq!(card.get(11), Some("none"));
    assert_eq!(card.get(14), Some(""));
    assert_eq!(card.get(16), Some("card_settlement"));
    let posted = &records[2];
    assert_eq!(posted.get(3), Some("2026-08-19"));
    assert_eq!(posted.get(4), Some("-50000"));
    assert_eq!(posted.get(7), Some("DESC-B2"));
    assert_eq!(posted.get(16), Some("posted"));
    assert_eq!(posted.get(19), Some(ENGINE_VERSION));
    assert_eq!(posted.get(20), Some(RULE_VERSION));
    assert_eq!(posted.get(21), Some("merge_wrapper"));
    assert_eq!(posted.get(22), Some("exact"));
    assert_eq!(posted.get(23), Some("W2|B2"));
    let warning = &records[3];
    assert_eq!(warning.get(5), Some("false"));
    assert_eq!(warning.get(4), Some("12345"));
    assert_eq!(
        warning.get(17),
        Some("sign unknown; row kept for review | second warning")
    );

    let options = ExportOptions {
        engine_version: "engine-test".to_string(),
        rule_version: "rule-test".to_string(),
        ..ExportOptions::default()
    };
    let custom = export_csv_with(&rows, &options).unwrap();
    let mut custom_reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(custom.as_bytes());
    let first = custom_reader.records().next().unwrap().unwrap();
    assert_eq!(first.get(19), Some("engine-test"));
    assert_eq!(first.get(20), Some("rule-test"));
}

#[test]
fn per_session_input_hashes_override_flat_hash_map() {
    let mut rows = export_rows();
    let mut other = rows.iter().find(|row| row.id == "B2").unwrap().clone();
    other.id = "OTHER-SESSION-ROW".to_string();
    other.session_id = "session-b".to_string();
    other.source_file_id = "input-1".to_string();
    rows.push(other);
    let options = ExportOptions {
        source_file_hashes: BTreeMap::from([
            ("input-1".to_string(), "flat-1".to_string()),
            ("input-2".to_string(), "flat-2".to_string()),
        ]),
        source_file_hashes_by_session: BTreeMap::from([(
            "session-a".to_string(),
            BTreeMap::from([
                ("input-1".to_string(), "sess-1".to_string()),
                ("input-2".to_string(), "sess-2".to_string()),
            ]),
        )]),
        ..ExportOptions::default()
    };
    let exported = export_json_with(&rows, &options).unwrap();
    let value: Value = serde_json::from_str(&exported).unwrap();
    let objects = value.as_array().unwrap();
    let row_a1 = objects.iter().find(|row| row["id"] == "A1").unwrap();
    assert_eq!(row_a1["source_file_sha256"], "sess-1");
    let row_c1 = objects.iter().find(|row| row["id"] == "C1").unwrap();
    assert_eq!(row_c1["source_file_sha256"], "sess-2");
    let row_other = objects
        .iter()
        .find(|row| row["id"] == "OTHER-SESSION-ROW")
        .unwrap();
    assert_eq!(row_other["source_file_sha256"], "flat-1");
}

#[test]
fn empty_exports_stay_well_formed() {
    assert_eq!(export_json(&[]).unwrap(), "[]");
    let csv = export_csv(&[]).unwrap();
    let mut lines = csv.lines();
    assert_eq!(lines.next().unwrap().split(',').count(), 24);
    assert!(lines.next().is_none());
}

#[test]
fn reconcile_output_exports_only_surviving_rows() {
    let mut bank = sample_row(
        "B1",
        "2026-08-18",
        -100000,
        Disposition::Posted,
        SourceKind::Bank,
    );
    let mut wrapper = sample_row(
        "W1",
        "2026-08-18",
        -100000,
        Disposition::Posted,
        SourceKind::Wrapper,
    );
    bank.refs.clear();
    wrapper.refs.clear();
    let input = ReconcileInput {
        rows: vec![bank, wrapper],
        card_statements: Vec::new(),
    };
    let output = reconcile(input, &ReconcileConfig::default());
    assert_eq!(output.rows.len(), 1);
    assert_eq!(output.consumed.len(), 1);
    assert!(output.dropped.is_empty());
    let mut all_rows = output.rows.clone();
    all_rows.extend(output.consumed);
    all_rows.extend(output.dropped);

    let exported = export_json(&all_rows).unwrap();
    let value: Value = serde_json::from_str(&exported).unwrap();
    let objects = value.as_array().unwrap();
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0]["id"], "B1");
    assert_eq!(objects[0]["disposition"], "posted");
    assert_eq!(objects[0]["evidence"][0]["kind"], "merge_wrapper");
    assert!(!exported.contains("SECRET-ACCOUNT-KEY"));

    let csv = export_csv(&all_rows).unwrap();
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(csv.as_bytes());
    let records: Vec<csv::StringRecord> = reader.records().map(Result::unwrap).collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].get(0), Some("B1"));
    assert_eq!(records[0].get(21), Some("merge_wrapper"));
    assert_eq!(records[0].get(22), Some("exact"));
    assert_eq!(records[0].get(23), Some("W1|B1"));
}
