use std::path::PathBuf;

use sumpair_core::account::AccountKeyDeriver;
use sumpair_core::adapter::{
    AdapterInput, AdapterRegistry, FileFormat, ParseOptions, SourceAdapter,
};
use sumpair_core::adapters::{GenericCsvAdapter, HdfcSavingsPdfAdapter, IciciSavingsPdfAdapter};
use sumpair_core::extract::{PdfExtractBackend, PdfTextExtractor};
use sumpair_core::model::{Disposition, RefType, SourceKind, TypedRef};
use sumpair_core::normalize::{IntegrityReport, verify_integrity};

fn fixture_path(source: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(source)
        .join("sample.pdf")
}

fn options() -> ParseOptions {
    ParseOptions {
        session_id: "session-pdf-fixture".into(),
        source_file_id: "input-pdf".into(),
        source_file_label: Some("Statement sample".into()),
        account_label: "Statement account".into(),
        account_keys: AccountKeyDeriver::new([9u8; 32]),
    }
}

fn extract(source: &str) -> String {
    let bytes = std::fs::read(fixture_path(source)).expect("committed PDF fixture");
    PdfExtractBackend
        .extract_text(&bytes, None)
        .expect("fixture PDF has text")
}

#[test]
fn parses_committed_hdfc_savings_fixture() {
    let text = extract("hdfc_savings");
    let options = options();
    let adapter = HdfcSavingsPdfAdapter;
    let input = AdapterInput {
        format: FileFormat::Pdf,
        text: &text,
    };
    assert!(adapter.detect(&input) >= 0.9);

    let parsed = adapter.parse(&input, &options).expect("fixture parses");
    let expected_key = options
        .account_keys
        .derive("HDFC", "0000")
        .expect("masked identifier derives")
        .as_str()
        .to_string();

    assert_eq!(parsed.source, "HDFC");
    assert_eq!(parsed.source_kind, SourceKind::Bank);
    assert_eq!(parsed.account.institution, "HDFC");
    assert_eq!(parsed.account.currency, "INR");
    assert_eq!(parsed.account.display_name, "Statement account");
    assert_eq!(parsed.meta.source_file_id, "input-pdf");
    assert_eq!(
        parsed.meta.source_file_label.as_deref(),
        Some("Statement sample")
    );
    assert_eq!(parsed.meta.opening_balance_minor, Some(10_000_000));
    assert_eq!(parsed.meta.closing_balance_minor, Some(10_221_150));
    assert_eq!(
        parsed.meta.period,
        Some(["2026-06-01".to_string(), "2026-06-30".to_string()])
    );
    assert_eq!(parsed.meta.adapter_version, "hdfc_savings_pdf@1.0.0");
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);

    let dates: Vec<&str> = parsed.rows.iter().map(|row| row.date.as_str()).collect();
    assert_eq!(
        dates,
        vec![
            "2026-06-02",
            "2026-06-03",
            "2026-06-05",
            "2026-06-09",
            "2026-06-12",
            "2026-06-20",
            "2026-06-28",
        ]
    );
    let amounts: Vec<i64> = parsed.rows.iter().map(|row| row.amount_minor).collect();
    assert_eq!(
        amounts,
        vec![
            -25_000, -120_000, 500_000, -49_900, 25_000, -100_000, -8_950
        ]
    );
    let balances: Vec<Option<i64>> = parsed
        .rows
        .iter()
        .map(|row| row.balance_after_minor)
        .collect();
    assert_eq!(
        balances,
        vec![
            Some(9_975_000),
            Some(9_855_000),
            Some(10_355_000),
            Some(10_305_100),
            Some(10_330_100),
            Some(10_230_100),
            Some(10_221_150),
        ]
    );
    let descriptions: Vec<&str> = parsed
        .rows
        .iter()
        .map(|row| row.description.as_str())
        .collect();
    assert_eq!(
        descriptions,
        vec![
            "UPI-SYNTHPAY-SYNTHETIC MERCHANT-synthetic@example",
            "UPI-SYNTHPAY-LONG SYNTHETIC MERCHANT DESCRIPTION THAT WRAPS ONTO A SECOND LINE-synthetic@example",
            "NEFT CR-SYNTHBANK-SYNTHETIC PAYROLL-JUN 2026",
            "POS 400000XXXX0000 SYNTHETIC STORE",
            "UPI-SYNTHPAY-REVERSAL-synthetic@example",
            "UPI-SYNTHWALLET-TOPUP-SYNTHETIC WALLET",
            "ACH D- SYNTHINSURE-PREMIUM",
        ]
    );

    for (index, row) in parsed.rows.iter().enumerate() {
        assert!(row.sign_inferred);
        assert_eq!(row.disposition, Disposition::Posted);
        assert!(row.warnings.is_empty());
        assert_eq!(row.source_kind, SourceKind::Bank);
        assert_eq!(row.adapter, "hdfc_savings_pdf@1.0.0");
        assert_eq!(row.account_key.as_deref(), Some(expected_key.as_str()));
        assert_eq!(row.account_label, "Statement account");
        assert_eq!(row.session_id, "session-pdf-fixture");
        assert_eq!(row.source_file_id, "input-pdf");
        assert!(!row.id.is_empty());
        assert_eq!(
            row.refs,
            vec![TypedRef {
                kind: RefType::BankRef,
                value: format!("SYNTHREF{:04}", index + 1),
            }]
        );
    }

    let reparsed = adapter.parse(&input, &options).expect("reparse");
    let ids: Vec<&str> = parsed.rows.iter().map(|row| row.id.as_str()).collect();
    let ids_again: Vec<&str> = reparsed.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ids_again);

    let mut rows = parsed.rows.clone();
    let report = verify_integrity(&mut rows, Some(10_000_000), Some(10_221_150));
    assert_eq!(report, IntegrityReport::default());
}

#[test]
fn parses_committed_icici_savings_fixture() {
    let text = extract("icici_savings");
    let options = options();
    let adapter = IciciSavingsPdfAdapter;
    let input = AdapterInput {
        format: FileFormat::Pdf,
        text: &text,
    };
    assert!(adapter.detect(&input) >= 0.9);

    let parsed = adapter.parse(&input, &options).expect("fixture parses");
    let expected_key = options
        .account_keys
        .derive("ICICI", "0000")
        .expect("masked identifier derives")
        .as_str()
        .to_string();

    assert_eq!(parsed.source, "ICICI");
    assert_eq!(parsed.source_kind, SourceKind::Bank);
    assert_eq!(parsed.account.institution, "ICICI");
    assert_eq!(parsed.account.currency, "INR");
    assert_eq!(parsed.meta.opening_balance_minor, Some(5_000_000));
    assert_eq!(parsed.meta.closing_balance_minor, Some(5_399_950));
    assert_eq!(
        parsed.meta.period,
        Some(["2026-06-01".to_string(), "2026-06-30".to_string()])
    );
    assert_eq!(parsed.meta.adapter_version, "icici_savings_pdf@1.0.0");
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);

    let dates: Vec<&str> = parsed.rows.iter().map(|row| row.date.as_str()).collect();
    assert_eq!(
        dates,
        vec!["2026-06-04", "2026-06-06", "2026-06-10", "2026-06-15"]
    );
    let amounts: Vec<i64> = parsed.rows.iter().map(|row| row.amount_minor).collect();
    assert_eq!(amounts, vec![-75_000, 800_000, -125_050, -200_000]);
    let balances: Vec<Option<i64>> = parsed
        .rows
        .iter()
        .map(|row| row.balance_after_minor)
        .collect();
    assert_eq!(
        balances,
        vec![
            Some(4_925_000),
            Some(5_725_000),
            Some(5_599_950),
            Some(5_399_950),
        ]
    );
    let descriptions: Vec<&str> = parsed
        .rows
        .iter()
        .map(|row| row.description.as_str())
        .collect();
    assert_eq!(
        descriptions,
        vec![
            "UPI/SYNTHPAY/synthetic@example/PAY",
            "NEFT/SYNTHBANK/SYNTHETIC SALARY/JUN",
            "POS/SYNTHETIC STORE/XXXX0000",
            "IMPS/SYNTHBANK/SYNTHETIC TRANSFER/SYNTHREF0014",
        ]
    );

    for row in &parsed.rows {
        assert!(row.sign_inferred);
        assert_eq!(row.disposition, Disposition::Posted);
        assert!(row.warnings.is_empty());
        assert_eq!(row.source_kind, SourceKind::Bank);
        assert_eq!(row.adapter, "icici_savings_pdf@1.0.0");
        assert_eq!(row.account_key.as_deref(), Some(expected_key.as_str()));
        assert_eq!(row.account_label, "Statement account");
        assert!(row.refs.is_empty());
        assert!(!row.id.is_empty());
    }

    let reparsed = adapter.parse(&input, &options).expect("reparse");
    let ids: Vec<&str> = parsed.rows.iter().map(|row| row.id.as_str()).collect();
    let ids_again: Vec<&str> = reparsed.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ids_again);

    let mut rows = parsed.rows.clone();
    let report = verify_integrity(&mut rows, Some(5_000_000), Some(5_399_950));
    assert_eq!(report, IntegrityReport::default());
}

#[test]
fn registry_selects_matching_pdf_adapter() {
    let mut registry = AdapterRegistry::new();
    registry.register(Box::new(GenericCsvAdapter::default()));
    registry.register(Box::new(HdfcSavingsPdfAdapter));
    registry.register(Box::new(IciciSavingsPdfAdapter));

    let hdfc = extract("hdfc_savings");
    let hdfc_input = AdapterInput {
        format: FileFormat::Pdf,
        text: &hdfc,
    };
    assert_eq!(
        registry.best_match(&hdfc_input).unwrap().0.name(),
        "hdfc_savings_pdf"
    );

    let icici = extract("icici_savings");
    let icici_input = AdapterInput {
        format: FileFormat::Pdf,
        text: &icici,
    };
    assert_eq!(
        registry.best_match(&icici_input).unwrap().0.name(),
        "icici_savings_pdf"
    );
}
