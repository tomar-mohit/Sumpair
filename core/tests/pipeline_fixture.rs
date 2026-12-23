use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};
use sumpair_core::account::AccountKeyDeriver;
use sumpair_core::adapter::FileFormat;
use sumpair_core::export::{ExportOptions, ProvenanceLevel};
use sumpair_core::filter::DateWindow;
use sumpair_core::model::{Disposition, EvidenceKind, EvidenceRule, SourceKind};
use sumpair_core::pipeline::{PipelineInput, PipelineOptions, run_pipeline};
use sumpair_core::reconcile::ReconcileConfig;

fn fixture(relative: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(relative);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn source_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[test]
fn pipeline_parses_reconciles_filters_and_exports_committed_fixtures() {
    let csv = fixture("generic_csv/sample.csv");
    let hdfc = fixture("hdfc_savings/sample.pdf");
    let icici = fixture("icici_savings/sample.pdf");
    let inputs = [
        PipelineInput {
            format: FileFormat::Csv,
            bytes: &csv,
            password: None,
            source_file_label: Some("Generic CSV sample".into()),
            account_label: "CSV account".into(),
        },
        PipelineInput {
            format: FileFormat::Pdf,
            bytes: &hdfc,
            password: None,
            source_file_label: Some("HDFC sample".into()),
            account_label: "HDFC account".into(),
        },
        PipelineInput {
            format: FileFormat::Pdf,
            bytes: &icici,
            password: None,
            source_file_label: Some("ICICI sample".into()),
            account_label: "ICICI account".into(),
        },
    ];
    let options = PipelineOptions {
        session_id: "session-pipeline".into(),
        account_keys: AccountKeyDeriver::new([11u8; 32]),
        reconcile: ReconcileConfig::default(),
    };

    let output = run_pipeline(&inputs, &options).unwrap();
    assert_eq!(output, run_pipeline(&inputs, &options).unwrap());

    let summaries: Vec<(&str, &str, SourceKind, &str, usize)> = output
        .inputs
        .iter()
        .map(|input| {
            (
                input.source_file_id.as_str(),
                input.source.as_str(),
                input.source_kind,
                input.adapter.as_str(),
                input.rows,
            )
        })
        .collect();
    assert_eq!(
        summaries,
        vec![
            (
                "input-1",
                "Generic CSV",
                SourceKind::Generic,
                "generic_csv@1.0.0",
                3
            ),
            (
                "input-2",
                "HDFC",
                SourceKind::Bank,
                "hdfc_savings_pdf@1.0.0",
                7
            ),
            (
                "input-3",
                "ICICI",
                SourceKind::Bank,
                "icici_savings_pdf@1.0.0",
                4
            ),
        ]
    );
    assert_eq!(output.warnings.len(), 1);
    assert!(output.warnings[0].starts_with("input-1: pairing_disabled:"));

    let expected_hashes = BTreeMap::from([
        ("input-1".to_string(), source_sha256(&csv)),
        ("input-2".to_string(), source_sha256(&hdfc)),
        ("input-3".to_string(), source_sha256(&icici)),
    ]);
    assert_eq!(output.source_file_hashes, expected_hashes);

    assert_eq!(output.reconciliation.rows.len(), 14);
    assert_eq!(output.reconciliation.rows_in(), 14);
    assert!(output.reconciliation.consumed.is_empty());
    assert!(output.reconciliation.dropped.is_empty());
    assert!(
        output
            .reconciliation
            .rows
            .iter()
            .all(|row| row.session_id == "session-pipeline")
    );
    assert!(
        output
            .reconciliation
            .rows
            .iter()
            .filter(|row| row.source_kind == SourceKind::Generic)
            .all(|row| row.account_key.is_none())
    );
    assert!(
        output
            .reconciliation
            .rows
            .iter()
            .filter(|row| row.source_kind == SourceKind::Bank)
            .all(|row| row.account_key.is_some())
    );

    let json = output.export_json().unwrap();
    assert!(!json.contains("account_key"));
    assert!(!json.contains("SECRET"));
    for forbidden in ["sample.csv", "sample.pdf", "fixtures", "generic_csv/sample"] {
        assert!(!json.contains(forbidden), "export leaked {forbidden}");
    }
    let value: Value = serde_json::from_str(&json).unwrap();
    let objects = value.as_array().unwrap();
    assert_eq!(objects.len(), 14);
    assert!(
        objects
            .iter()
            .all(|object| object["source_file_sha256"].is_string())
    );
    assert!(
        objects
            .iter()
            .any(|object| object["source_file_sha256"] == expected_hashes["input-2"])
    );

    let ids_json = output
        .export_json_with(&ExportOptions {
            provenance: ProvenanceLevel::Ids,
            ..ExportOptions::default()
        })
        .unwrap();
    assert!(!ids_json.contains("source_file_sha256"));
    assert!(!ids_json.contains("Generic CSV sample"));
    let csv_export = output.export_csv().unwrap();
    assert!(
        csv_export
            .lines()
            .next()
            .unwrap()
            .starts_with("id,schema_version,session_id,date,")
    );
    assert_eq!(csv_export.lines().count(), 15);
    assert!(!csv_export.contains("account_key"));

    let mut windowed_options = options.clone();
    windowed_options.reconcile.date_window =
        Some(DateWindow::new(Some("2026-06-02".into()), Some("2026-06-11".into())).unwrap());
    let windowed = run_pipeline(&inputs, &windowed_options).unwrap();
    assert_eq!(windowed.reconciliation.rows_in(), 14);
    assert_eq!(windowed.reconciliation.rows.len(), 10);
    assert!(windowed.reconciliation.consumed.is_empty());
    assert_eq!(windowed.reconciliation.dropped.len(), 4);
    assert!(
        windowed
            .reconciliation
            .rows
            .iter()
            .all(|row| ("2026-06-02"..="2026-06-11").contains(&row.date.as_str()))
    );
    assert!(
        windowed
            .reconciliation
            .rows
            .windows(2)
            .all(|pair| (&pair[0].date, &pair[0].id) <= (&pair[1].date, &pair[1].id))
    );
    let mut outside: Vec<&str> = windowed
        .reconciliation
        .dropped
        .iter()
        .map(|row| {
            assert_eq!(row.disposition, Disposition::Dropped);
            let record = row.evidence.last().unwrap();
            assert_eq!(record.kind, EvidenceKind::Filter);
            assert_eq!(record.rule, EvidenceRule::DateWindow);
            assert_eq!(record.related_ids, vec![row.id.clone()]);
            assert!(record.detail.contains("2026-06-02..=2026-06-11"));
            row.date.as_str()
        })
        .collect();
    outside.sort();
    assert_eq!(
        outside,
        vec!["2026-06-12", "2026-06-15", "2026-06-20", "2026-06-28"]
    );
    let windowed_json: Value = serde_json::from_str(&windowed.export_json().unwrap()).unwrap();
    assert_eq!(windowed_json.as_array().unwrap().len(), 10);
}
