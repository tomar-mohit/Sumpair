use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};
use sumpair_core::adapter::FileFormat;
use sumpair_core::coverage::CoverageGap;
use sumpair_core::enrich::{Rule, RuleField, RuleMatch, RuleMatchType, RuleSource};
use sumpair_core::export::ProvenanceLevel;
use sumpair_core::model::{CategorySource, Disposition, Row, SourceKind, SourceStatus};
use sumpair_core::reconcile::ReconcileConfig;
use sumpair_core::service::{
    ExportLedgerRequest, ImportFile, ImportRequest, LedgerExportFormat, Service, ServiceError,
};
use sumpair_core::store::{
    Account, AccountKind, MemoryStore, RowEdit, SessionInput, SessionRecord, SessionStats,
    SessionStatus, Store, StoreError,
};
use sumpair_core::targets::TargetOptions;

fn fixture(relative: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(relative);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn deterministic_service() -> Service {
    Service::new(Box::new(MemoryStore::with_install_salt([42u8; 32]))).unwrap()
}

fn csv_import(session_id: &str, bytes: &[u8], label: &str) -> ImportRequest {
    ImportRequest {
        session_id: session_id.to_string(),
        created_at: "2026-12-25T00:00:00Z".to_string(),
        app_version: "test-app".to_string(),
        notes: "imported in test".to_string(),
        inputs: vec![ImportFile {
            format: FileFormat::Csv,
            bytes: bytes.to_vec(),
            password: None,
            source_file_label: Some(label.to_string()),
            account_label: "CSV account".to_string(),
        }],
        reconcile: ReconcileConfig::default(),
    }
}

fn shop_rule(category: &str) -> Rule {
    Rule {
        rule_id: "shop-rule".to_string(),
        matcher: RuleMatch {
            kind: RuleMatchType::Regex,
            pattern: "SYNTHETIC SHOP".to_string(),
            on: RuleField::Description,
        },
        name: "Synthetic Shop".to_string(),
        label: "Synthetic Shop".to_string(),
        category: category.to_string(),
        priority: 10,
        source: RuleSource::User,
    }
}

fn json_request() -> ExportLedgerRequest {
    ExportLedgerRequest {
        format: LedgerExportFormat::Json,
        provenance: ProvenanceLevel::Full,
        target_options: TargetOptions::default(),
    }
}

fn synthetic_row(id: &str, account_key: &str, account_label: &str) -> Row {
    Row {
        id: id.to_string(),
        schema_version: 1,
        date: "2026-02-01".to_string(),
        amount_minor: -5000,
        sign_inferred: true,
        currency: "INR".to_string(),
        description: format!("DESC-{id}"),
        payee: None,
        refs: Vec::new(),
        source: "Synthetic Bank".to_string(),
        source_kind: SourceKind::Bank,
        source_file_id: "input-1".to_string(),
        source_file_label: None,
        adapter: "generic_csv@1.0.0".to_string(),
        account_key: Some(account_key.to_string()),
        account_id: None,
        account_label: account_label.to_string(),
        balance_after_minor: None,
        source_status: SourceStatus::Success,
        disposition: Disposition::Posted,
        evidence: Vec::new(),
        warnings: Vec::new(),
        label: String::new(),
        category: String::new(),
        category_source: CategorySource::None,
        merchant_hint: None,
        hint_source: None,
        session_id: "s-gap".to_string(),
        edited: false,
    }
}

#[test]
fn import_persists_redacted_session_and_rejects_empty_duplicate_or_invalid_input() {
    let mut service = deterministic_service();
    let csv = fixture("generic_csv/sample.csv");
    let mut request = csv_import("s1", &csv, "Synthetic CSV");
    request.inputs[0].password = Some("SECRET-PASSWORD".to_string());
    let debug_request = format!("{request:?}");
    assert!(!debug_request.contains("SECRET-PASSWORD"));
    assert!(debug_request.contains("<redacted>"));

    let view = service.import(request).unwrap();
    assert_eq!(view.session.session_id, "s1");
    assert_eq!(view.session.status, SessionStatus::Imported);
    assert_eq!(view.session.rows_in, 3);
    assert_eq!(view.session.rows_out, 3);
    assert_eq!(view.session.inputs.len(), 1);
    assert_eq!(view.session.inputs[0].id, "input-1");
    assert_eq!(
        view.session.inputs[0].label.as_deref(),
        Some("Synthetic CSV")
    );
    assert_eq!(view.session.inputs[0].adapter, "generic_csv@1.0.0");
    assert_eq!(view.session.inputs[0].sha256, sha256_hex(&csv));
    assert_eq!(view.session.stats.merged, 0);
    assert_eq!(view.session.stats.reversed_pairs, 0);
    assert_eq!(view.session.stats.warnings, view.session.warnings.len());
    assert_eq!(view.rows.len(), 3);
    assert!(
        view.rows
            .iter()
            .all(|row| row.session_id == "s1" && row.account_key.is_none())
    );
    assert_eq!(service.list_sessions().unwrap(), vec![view.session.clone()]);

    let serialized = serde_json::to_string(&view).unwrap();
    assert!(!serialized.contains("\"account_key\""));
    assert!(!serialized.contains("SECRET-PASSWORD"));
    assert!(!serialized.contains("sample.csv"));
    let view_json: Value = serde_json::from_str(&serialized).unwrap();
    for row in view_json["rows"].as_array().unwrap() {
        assert!(row.get("account_key").is_none());
    }
    // The fixed pairing-disabled warning is the only place the term may appear, as text.
    assert!(
        view.session
            .warnings
            .iter()
            .all(|warning| !warning.contains("SECRET-PASSWORD"))
    );

    // Duplicate session ids fail before pipeline execution and do not overwrite.
    let duplicate = service.import(csv_import("s1", &csv, "Other label"));
    assert!(matches!(
        duplicate,
        Err(ServiceError::Store(StoreError::SessionExists { .. }))
    ));
    assert_eq!(service.list_sessions().unwrap().len(), 1);

    // Empty imports are rejected without touching the store.
    let empty = ImportRequest {
        inputs: Vec::new(),
        ..csv_import("s-empty", &csv, "Unused")
    };
    assert!(matches!(service.import(empty), Err(ServiceError::NoInputs)));
    assert!(matches!(
        service.get_session("s-empty"),
        Err(ServiceError::Store(StoreError::SessionNotFound { .. }))
    ));

    // Invalid UTF-8 and unsupported formats fail closed and store nothing.
    let bad_utf8 = ImportRequest {
        session_id: "s-bad-utf8".to_string(),
        inputs: vec![ImportFile {
            format: FileFormat::Csv,
            bytes: vec![0xFF, 0xFE],
            password: None,
            source_file_label: None,
            account_label: "CSV account".to_string(),
        }],
        ..csv_import("unused", &csv, "Unused")
    };
    assert!(matches!(
        service.import(bad_utf8),
        Err(ServiceError::Pipeline(_))
    ));
    let xlsx = ImportRequest {
        session_id: "s-xlsx".to_string(),
        inputs: vec![ImportFile {
            format: FileFormat::Xlsx,
            bytes: b"not an xlsx".to_vec(),
            password: None,
            source_file_label: None,
            account_label: "CSV account".to_string(),
        }],
        ..csv_import("unused", &csv, "Unused")
    };
    assert!(matches!(
        service.import(xlsx),
        Err(ServiceError::Pipeline(_))
    ));
    assert_eq!(service.list_sessions().unwrap().len(), 1);
}

#[test]
fn stored_rules_apply_on_import_and_invalid_rules_block_import() {
    let mut service = deterministic_service();
    let csv = fixture("generic_csv/sample.csv");
    service.put_rule(shop_rule("Groceries")).unwrap();
    assert_eq!(service.list_rules().unwrap().len(), 1);

    let first = service.import(csv_import("s1", &csv, "S1")).unwrap();
    let shop = first
        .rows
        .iter()
        .find(|row| row.description.contains("SYNTHETIC SHOP"))
        .unwrap();
    assert_eq!(shop.label, "Synthetic Shop");
    assert_eq!(shop.category, "Groceries");
    assert_eq!(shop.category_source, CategorySource::Rule);

    let mut updated = service.list_rules().unwrap().remove(0);
    updated.category = "Supermarket".to_string();
    service.put_rule(updated).unwrap();
    let second = service.import(csv_import("s2", &csv, "S2")).unwrap();
    let shop = second
        .rows
        .iter()
        .find(|row| row.description.contains("SYNTHETIC SHOP"))
        .unwrap();
    assert_eq!(shop.category, "Supermarket");

    service.delete_rule("shop-rule").unwrap();
    assert!(service.list_rules().unwrap().is_empty());
    let third = service.import(csv_import("s3", &csv, "S3")).unwrap();
    let shop = third
        .rows
        .iter()
        .find(|row| row.description.contains("SYNTHETIC SHOP"))
        .unwrap();
    assert_eq!(shop.category, "");

    let mut invalid = shop_rule("Broken");
    invalid.matcher.pattern = "(".to_string();
    service.put_rule(invalid).unwrap();
    assert!(matches!(
        service.import(csv_import("s-invalid", &csv, "S4")),
        Err(ServiceError::Pipeline(_))
    ));
    assert!(matches!(
        service.get_session("s-invalid"),
        Err(ServiceError::Store(StoreError::SessionNotFound { .. }))
    ));
    assert_eq!(service.list_sessions().unwrap().len(), 3);
}

#[test]
fn ledger_commit_order_edits_and_per_session_hashes() {
    let mut service = deterministic_service();
    let lf = fixture("generic_csv/sample.csv");
    let lf_text = String::from_utf8(lf.clone()).unwrap();
    let crlf = lf_text.replace('\n', "\r\n").into_bytes();
    assert_ne!(lf, crlf);
    let hash_lf = sha256_hex(&lf);
    let hash_crlf = sha256_hex(&crlf);

    let view_s1 = service.import(csv_import("s1", &lf, "S1")).unwrap();
    service.import(csv_import("s2", &crlf, "S2")).unwrap();
    assert!(service.ledger_rows().unwrap().is_empty());
    let empty_export = service.export_ledger(json_request()).unwrap();
    let empty_json: Value = serde_json::from_str(&empty_export).unwrap();
    assert_eq!(empty_json.as_array().unwrap().len(), 0);

    assert!(matches!(
        service.set_session_status("s1", SessionStatus::Committed),
        Err(ServiceError::Store(StoreError::InvalidTransition { .. }))
    ));
    service
        .set_session_status("s1", SessionStatus::Reviewed)
        .unwrap();
    let committed = service
        .set_session_status("s1", SessionStatus::Committed)
        .unwrap();
    assert_eq!(committed.status, SessionStatus::Committed);
    assert_eq!(
        service
            .list_sessions()
            .unwrap()
            .iter()
            .map(|s| (s.session_id.as_str(), s.status))
            .collect::<Vec<_>>(),
        vec![
            ("s1", SessionStatus::Committed),
            ("s2", SessionStatus::Imported)
        ]
    );

    let ledger = service.ledger_rows().unwrap();
    assert_eq!(ledger.len(), 3);
    assert!(ledger.iter().all(|row| row.session_id == "s1"));
    assert!(ledger.iter().all(|row| row.account_key.is_none()));
    let edited_row_id = ledger[0].id.clone();
    service
        .apply_edit(RowEdit {
            edit_id: "edit-1".to_string(),
            row_id: edited_row_id.clone(),
            label: Some("Edited label".to_string()),
            category: Some("Custom".to_string()),
            payee: Some("Edited payee".to_string()),
        })
        .unwrap();
    assert_eq!(service.list_edits().unwrap().len(), 1);
    assert!(service.orphaned_edits().unwrap().is_empty());
    let edited_session = service.get_session("s1").unwrap();
    let edited = edited_session
        .rows
        .iter()
        .find(|row| row.id == edited_row_id)
        .unwrap();
    assert_eq!(edited.label, "Edited label");
    assert_eq!(edited.category, "Custom");
    assert_eq!(edited.category_source, CategorySource::User);
    assert_eq!(edited.payee.as_deref(), Some("Edited payee"));
    assert!(edited.edited);

    let export_s1 = service.export_ledger(json_request()).unwrap();
    let json_s1: Value = serde_json::from_str(&export_s1).unwrap();
    let rows_s1 = json_s1.as_array().unwrap();
    assert_eq!(rows_s1.len(), 3);
    for row in rows_s1 {
        assert_eq!(row["engine_version"], view_s1.session.engine_version);
        assert_eq!(row["rule_version"], view_s1.session.rule_version);
        assert_eq!(row["source_file_sha256"], hash_lf);
        assert!(row.get("account_key").is_none());
    }
    assert!(export_s1.contains("Edited label"));
    assert!(!export_s1.contains("\"account_key\""));
    assert!(!export_s1.contains("secret"));

    let ids_export = service
        .export_ledger(ExportLedgerRequest {
            provenance: ProvenanceLevel::Ids,
            ..json_request()
        })
        .unwrap();
    assert!(!ids_export.contains("source_file_sha256"));
    assert!(ids_export.contains("Edited label"));
    for format in [
        LedgerExportFormat::Csv,
        LedgerExportFormat::Hledger,
        LedgerExportFormat::Firefly,
        LedgerExportFormat::Actual,
    ] {
        let rendered = service
            .export_ledger(ExportLedgerRequest {
                format,
                ..json_request()
            })
            .unwrap();
        assert!(!rendered.is_empty(), "{format:?} export was empty");
    }

    // Committing s2 later makes its rows win the id union, and hash lookup follows session s2
    // even though both sessions name their input `input-1`.
    service
        .set_session_status("s2", SessionStatus::Reviewed)
        .unwrap();
    service
        .set_session_status("s2", SessionStatus::Committed)
        .unwrap();
    let ledger = service.ledger_rows().unwrap();
    assert_eq!(ledger.len(), 3);
    assert!(ledger.iter().all(|row| row.session_id == "s2"));
    assert_eq!(
        ledger
            .iter()
            .find(|row| row.id == edited_row_id)
            .unwrap()
            .label,
        "Edited label"
    );
    let export_s2 = service.export_ledger(json_request()).unwrap();
    let json_s2: Value = serde_json::from_str(&export_s2).unwrap();
    for row in json_s2.as_array().unwrap() {
        assert_eq!(row["source_file_sha256"], hash_crlf);
    }
    assert!(!export_s2.contains(&hash_lf));

    // Moving s1 to the end of commit order flips the winner and the input hash back.
    service
        .set_session_status("s1", SessionStatus::Undone)
        .unwrap();
    service
        .set_session_status("s1", SessionStatus::Reviewed)
        .unwrap();
    service
        .set_session_status("s1", SessionStatus::Committed)
        .unwrap();
    let ledger = service.ledger_rows().unwrap();
    assert!(ledger.iter().all(|row| row.session_id == "s1"));
    let export_s1_again = service.export_ledger(json_request()).unwrap();
    assert!(export_s1_again.contains(&hash_lf));
    assert!(!export_s1_again.contains(&hash_crlf));

    service.delete_session("s2").unwrap();
    assert_eq!(service.list_sessions().unwrap().len(), 1);
    assert!(service.orphaned_edits().unwrap().is_empty());
    service.delete_session("s1").unwrap();
    assert!(service.ledger_rows().unwrap().is_empty());
    assert_eq!(service.orphaned_edits().unwrap().len(), 1);
}

#[test]
fn summary_maps_coverage_gaps_without_leaking_account_keys() {
    let mut store = MemoryStore::with_install_salt([9u8; 32]);
    store
        .put_account(Account {
            account_id: "acct-1".to_string(),
            display_name: "My Savings".to_string(),
            kind: AccountKind::BankSavings,
            institution: "Synthetic Bank".to_string(),
            currency: "INR".to_string(),
        })
        .unwrap();
    store.link_account_key("acct-1", "SECRET-GAP-KEY").unwrap();
    let record = SessionRecord {
        session_id: "s-gap".to_string(),
        created_at: "2026-12-25T00:00:00Z".to_string(),
        app_version: "test-app".to_string(),
        engine_version: "test-engine".to_string(),
        rule_version: "test-rules".to_string(),
        inputs: vec![SessionInput {
            id: "input-1".to_string(),
            label: Some("Synthetic statement".to_string()),
            adapter: "generic_csv@1.0.0".to_string(),
            sha256: "abc123".to_string(),
        }],
        rows_in: 2,
        rows_out: 2,
        stats: SessionStats::default(),
        coverage_gaps: vec![
            CoverageGap {
                account_key: "SECRET-GAP-KEY".to_string(),
                missing: vec!["2026-02-01/2026-02-28".to_string()],
            },
            CoverageGap {
                account_key: "OTHER-SECRET-KEY".to_string(),
                missing: vec!["2026-03-01/2026-03-31".to_string()],
            },
        ],
        warnings: Vec::new(),
        status: SessionStatus::Imported,
        notes: String::new(),
    };
    store
        .create_session(
            record,
            vec![
                synthetic_row("r1", "SECRET-GAP-KEY", "Row savings"),
                synthetic_row("r2", "OTHER-SECRET-KEY", "Wallet row"),
            ],
        )
        .unwrap();

    let service = Service::new(Box::new(store)).unwrap();
    let view = service.get_session("s-gap").unwrap();
    assert_eq!(view.session.coverage_gaps.len(), 2);
    assert_eq!(
        view.session.coverage_gaps[0].account_id.as_deref(),
        Some("acct-1")
    );
    assert_eq!(view.session.coverage_gaps[0].account_label, "My Savings");
    assert_eq!(
        view.session.coverage_gaps[0].missing,
        vec!["2026-02-01/2026-02-28"]
    );
    assert_eq!(view.session.coverage_gaps[1].account_id, None);
    assert_eq!(view.session.coverage_gaps[1].account_label, "Wallet row");
    assert!(view.rows.iter().all(|row| row.account_key.is_none()));

    let serialized_view = serde_json::to_string(&view).unwrap();
    assert!(!serialized_view.contains("SECRET-GAP-KEY"));
    assert!(!serialized_view.contains("OTHER-SECRET-KEY"));
    assert!(!serialized_view.contains("account_key"));
    let summaries = service.list_sessions().unwrap();
    assert_eq!(summaries.len(), 1);
    let serialized_summary = serde_json::to_string(&summaries).unwrap();
    assert!(!serialized_summary.contains("SECRET-GAP-KEY"));
    assert!(!serialized_summary.contains("OTHER-SECRET-KEY"));
    assert!(!serialized_summary.contains("account_key"));
}
