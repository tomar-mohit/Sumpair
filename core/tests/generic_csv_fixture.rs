use std::path::PathBuf;

use sumpair_core::account::{AccountKeyDeriver, WARNING_PAIRING_DISABLED};
use sumpair_core::adapter::{AdapterInput, FileFormat, ParseOptions, SourceAdapter};
use sumpair_core::adapters::GenericCsvAdapter;
use sumpair_core::model::{CategorySource, Disposition, RefType, SourceKind, TypedRef};
use sumpair_core::normalize::{IntegrityIssue, IntegrityReport, verify_integrity};

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/generic_csv/sample.csv")
}

fn options() -> ParseOptions {
    ParseOptions {
        session_id: "session-fixture".into(),
        source_file_id: "input-1".into(),
        source_file_label: Some("Generic CSV sample".into()),
        account_label: "Test CSV account".into(),
        account_keys: AccountKeyDeriver::new([9u8; 32]),
    }
}

#[test]
fn parses_committed_generic_csv_fixture() {
    let text = std::fs::read_to_string(fixture_path()).expect("committed fixture");
    let adapter = GenericCsvAdapter::default();
    let input = AdapterInput {
        format: FileFormat::Csv,
        text: &text,
    };
    assert!(adapter.detect(&input) >= 0.9);

    let parsed = adapter.parse(&input, &options()).expect("fixture parses");
    assert_eq!(parsed.source, "Generic CSV");
    assert_eq!(parsed.source_kind, SourceKind::Generic);
    assert_eq!(parsed.account.display_name, "Test CSV account");
    assert_eq!(parsed.account.currency, "INR");
    assert_eq!(parsed.meta.source_file_id, "input-1");
    assert_eq!(
        parsed.meta.source_file_label.as_deref(),
        Some("Generic CSV sample")
    );
    assert_eq!(parsed.meta.adapter_version, "generic_csv@1.0.0");
    assert_eq!(parsed.warnings, vec![WARNING_PAIRING_DISABLED.to_string()]);
    assert_eq!(parsed.rows.len(), 3);

    let amounts: Vec<i64> = parsed.rows.iter().map(|row| row.amount_minor).collect();
    assert_eq!(amounts, vec![-15000, 500000, -65025]);
    let balances: Vec<Option<i64>> = parsed
        .rows
        .iter()
        .map(|row| row.balance_after_minor)
        .collect();
    assert_eq!(balances, vec![Some(985000), Some(1485000), Some(1419975)]);

    for row in &parsed.rows {
        assert!(row.sign_inferred);
        assert_eq!(row.disposition, Disposition::Posted);
        assert_eq!(row.source_kind, SourceKind::Generic);
        assert_eq!(row.session_id, "session-fixture");
        assert_eq!(row.source_file_id, "input-1");
        assert_eq!(row.adapter, "generic_csv@1.0.0");
        assert!(row.account_key.is_none());
        assert_eq!(row.account_label, "Test CSV account");
        assert_eq!(row.category_source, CategorySource::None);
        assert!(!row.id.is_empty());
        assert!(row.warnings.is_empty());
    }

    assert_eq!(parsed.rows[0].date, "2026-06-02");
    assert_eq!(parsed.rows[0].description, "SYNTHETIC SHOP, MARKET ROAD");
    assert_eq!(
        parsed.rows[0].refs,
        vec![TypedRef {
            kind: RefType::BankRef,
            value: "REF0001".into()
        }]
    );
    assert_eq!(parsed.rows[1].description, "SYNTHETIC SALARY");
    assert_eq!(parsed.rows[1].refs[0].value, "REF0002");

    let reparsed = adapter.parse(&input, &options()).expect("reparse");
    let ids: Vec<&str> = parsed.rows.iter().map(|row| row.id.as_str()).collect();
    let ids_again: Vec<&str> = reparsed.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ids_again);
}

#[test]
fn fixture_integrity_matches_spec_balances() {
    let text = std::fs::read_to_string(fixture_path()).expect("committed fixture");
    let adapter = GenericCsvAdapter::default();
    let input = AdapterInput {
        format: FileFormat::Csv,
        text: &text,
    };
    let parsed = adapter.parse(&input, &options()).expect("fixture parses");

    let mut rows = parsed.rows.clone();
    let report = verify_integrity(&mut rows, Some(1000000), Some(1419975));
    assert_eq!(report, IntegrityReport::default());
    assert!(rows.iter().all(|row| row.warnings.is_empty()));

    let mut rows = parsed.rows.clone();
    let report = verify_integrity(&mut rows, Some(1000000), Some(1419974));
    assert!(matches!(
        report.issues.as_slice(),
        [IntegrityIssue::StatementTotalMismatch { .. }]
    ));
}
