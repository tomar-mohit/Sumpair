use serde_json::Value;
use sumpair_core::model::{
    CategorySource, Confidence, Disposition, Evidence, EvidenceKind, EvidenceRule, Row, SourceKind,
    SourceStatus,
};
use sumpair_core::targets::{
    TargetError, TargetFormat, TargetOptions, export_actual_with, export_firefly_with,
    export_hledger_with, export_target_with,
};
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
        payee: Some(format!("Payee {id}")),
        refs: Vec::new(),
        source: "HDFC".to_string(),
        source_kind,
        source_file_id: "input-1".to_string(),
        source_file_label: Some("SECRET-FILE-LABEL".to_string()),
        adapter: "hdfc_savings_pdf@1.0.0".to_string(),
        account_key: Some("SECRET-ACCOUNT-KEY".to_string()),
        account_id: None,
        account_label: "Synthetic savings".to_string(),
        balance_after_minor: Some(100000),
        source_status: SourceStatus::Success,
        disposition,
        evidence: Vec::new(),
        warnings: Vec::new(),
        label: String::new(),
        category: String::new(),
        category_source: CategorySource::None,
        merchant_hint: None,
        hint_source: None,
        session_id: "session-a".to_string(),
        edited: false,
    }
}

fn evidence(kind: EvidenceKind, rule: EvidenceRule, related_ids: &[&str]) -> Evidence {
    Evidence {
        kind,
        rule,
        related_ids: related_ids.iter().map(|id| (*id).to_string()).collect(),
        detail: "DETAIL-ONLY secret context".to_string(),
        confidence: Confidence::High,
        engine_version: ENGINE_VERSION.to_string(),
        rule_version: RULE_VERSION.to_string(),
    }
}

fn export_rows() -> Vec<Row> {
    let mut posted_out = sample_row(
        "B1",
        "2026-08-18",
        -15000,
        Disposition::Posted,
        SourceKind::Bank,
    );
    posted_out.account_id = Some("acct-1".to_string());
    posted_out.payee = Some("Synthetic Shop".to_string());
    posted_out.category = "Groceries".to_string();
    posted_out.category_source = CategorySource::Rule;
    posted_out.evidence = vec![evidence(
        EvidenceKind::MergeWrapper,
        EvidenceRule::Exact,
        &["W0", "B1"],
    )];

    let mut posted_in = sample_row(
        "B2",
        "2026-08-19",
        500000,
        Disposition::Posted,
        SourceKind::Bank,
    );
    posted_in.payee = Some("Synthetic Employer".to_string());
    posted_in.category = "Salary".to_string();

    let mut own = sample_row(
        "T1",
        "2026-08-20",
        -25000,
        Disposition::OwnTransfer,
        SourceKind::Bank,
    );
    own.payee = Some("Self Transfer".to_string());
    own.category = "Groceries".to_string();
    own.evidence = vec![evidence(
        EvidenceKind::OwnTransfer,
        EvidenceRule::OwnTransferRef,
        &["T1", "T2"],
    )];

    let mut settle = sample_row(
        "S1",
        "2026-08-21",
        -100000,
        Disposition::CardSettlement,
        SourceKind::Card,
    );
    settle.payee = Some("Card Bill".to_string());
    settle.category = "Bills".to_string();
    settle.evidence = vec![evidence(
        EvidenceKind::CardSettlement,
        EvidenceRule::SettlementMarkerAmount,
        &["S1", "CARD-STATEMENT"],
    )];

    let mut pending_sign = sample_row(
        "P1",
        "2026-08-22",
        12345,
        Disposition::Warning,
        SourceKind::Bank,
    );
    pending_sign.sign_inferred = false;
    pending_sign.payee = Some("Pending Co".to_string());
    pending_sign.category = "Groceries".to_string();
    pending_sign.warnings = vec!["sign unknown; row kept for review".to_string()];

    let mut unmatched = sample_row(
        "U1",
        "2026-08-23",
        -5000,
        Disposition::Unmatched,
        SourceKind::Bank,
    );
    unmatched.payee = Some("Unknown Shop".to_string());
    unmatched.category = "Groceries".to_string();

    let merged = sample_row(
        "MERGED-ROW",
        "2026-08-16",
        -1000,
        Disposition::Merged,
        SourceKind::Wrapper,
    );
    let dropped = sample_row(
        "DROPPED-ROW",
        "2026-08-17",
        1000,
        Disposition::Dropped,
        SourceKind::Bank,
    );

    vec![
        merged,
        posted_out,
        posted_in,
        own,
        settle,
        pending_sign,
        unmatched,
        dropped,
    ]
}

fn hledger_options() -> TargetOptions {
    let mut options = TargetOptions::default();
    options
        .accounts
        .insert("acct-1".to_string(), "Assets:Custom:Bank".to_string());
    options
        .categories
        .insert("Groceries".to_string(), "Expenses:Food".to_string());
    options.engine_version = "engine-test".to_string();
    options.rule_version = "rule-test".to_string();
    options
}

fn category_options() -> TargetOptions {
    let mut options = TargetOptions::default();
    options
        .accounts
        .insert("acct-1".to_string(), "Assets:Custom:Bank".to_string());
    options
        .categories
        .insert("Groceries".to_string(), "Food".to_string());
    options.engine_version = "engine-test".to_string();
    options.rule_version = "rule-test".to_string();
    options
}

#[test]
fn hledger_balances_postings_and_keeps_transfers_out_of_income_expense() {
    let rows = export_rows();
    let journal = export_hledger_with(&rows, &hledger_options()).unwrap();
    assert!(!journal.contains("SECRET-ACCOUNT-KEY"));
    assert!(!journal.contains("SECRET-FILE-LABEL"));
    assert!(!journal.contains("DETAIL-ONLY"));
    assert!(!journal.contains("MERGED-ROW"));
    assert!(!journal.contains("DROPPED-ROW"));

    let lines: Vec<&str> = journal.lines().collect();
    assert_eq!(lines.len(), 18);
    let blocks: Vec<&[&str]> = lines.chunks(3).collect();
    assert_eq!(blocks.len(), 6);

    assert!(blocks[0][0].starts_with("2026-08-18 Synthetic Shop  ; "));
    assert!(blocks[0][0].contains("id:B1"));
    assert!(blocks[0][0].contains("session:session-a"));
    assert!(blocks[0][0].contains("source:HDFC"));
    assert!(blocks[0][0].contains("disposition:posted"));
    assert!(blocks[0][0].contains("engine:engine-test"));
    assert!(blocks[0][0].contains("rules:rule-test"));
    assert!(blocks[0][0].contains("evidence:merge_wrapper/exact/W0|B1"));
    assert_eq!(blocks[0][1], "    Assets:Custom:Bank    -150.00 INR");
    assert_eq!(blocks[0][2], "    Expenses:Food    150.00 INR");

    assert!(blocks[1][0].starts_with("2026-08-19 Synthetic Employer"));
    assert_eq!(
        blocks[1][1],
        "    Assets:HDFC:Synthetic savings    5000.00 INR"
    );
    assert_eq!(blocks[1][2], "    Income:Salary    -5000.00 INR");

    assert!(blocks[2][0].starts_with("2026-08-20 Self Transfer"));
    assert!(blocks[2][0].contains("disposition:own_transfer"));
    assert_eq!(
        blocks[2][1],
        "    Assets:HDFC:Synthetic savings    -250.00 INR"
    );
    assert_eq!(blocks[2][2], "    Equity:Transfers    250.00 INR");

    assert!(blocks[3][0].starts_with("2026-08-21 Card Bill"));
    assert!(blocks[3][0].contains("disposition:card_settlement"));
    assert_eq!(
        blocks[3][1],
        "    Assets:HDFC:Synthetic savings    -1000.00 INR"
    );
    assert_eq!(blocks[3][2], "    Equity:CardSettlements    1000.00 INR");

    assert!(blocks[4][0].starts_with("2026-08-22 Pending Co"));
    assert!(blocks[4][0].contains("disposition:warning"));
    assert!(blocks[4][0].contains("pending-review:"));
    assert!(blocks[4][0].contains("sign-unknown:"));
    assert_eq!(
        blocks[4][1],
        "    Assets:HDFC:Synthetic savings    123.45 INR"
    );
    assert_eq!(blocks[4][2], "    Equity:PendingReview    -123.45 INR");

    assert!(blocks[5][0].starts_with("2026-08-23 Unknown Shop"));
    assert!(blocks[5][0].contains("disposition:unmatched"));
    assert!(blocks[5][0].contains("pending-review:"));
    assert!(!blocks[5][0].contains("sign-unknown:"));
    assert_eq!(
        blocks[5][1],
        "    Assets:HDFC:Synthetic savings    -50.00 INR"
    );
    assert_eq!(blocks[5][2], "    Expenses:Food    50.00 INR");

    for block in &blocks[2..5] {
        let postings = format!("{}\n{}", block[1], block[2]);
        assert!(
            !postings.contains("Expenses:") && !postings.contains("Income:"),
            "non-spend row landed in income/expense: {postings}"
        );
    }
}

#[test]
fn firefly_maps_types_accounts_categories_and_pending_flags() {
    let rows = export_rows();
    let exported = export_firefly_with(&rows, &category_options()).unwrap();
    for forbidden in [
        "SECRET-ACCOUNT-KEY",
        "SECRET-FILE-LABEL",
        "DETAIL-ONLY",
        "MERGED-ROW",
        "DROPPED-ROW",
    ] {
        assert!(!exported.contains(forbidden), "leaked {forbidden}");
    }

    let value: Value = serde_json::from_str(&exported).unwrap();
    let groups = value.as_array().unwrap();
    assert_eq!(groups.len(), 6);
    let by_id = |id: &str| -> &Value {
        groups
            .iter()
            .map(|group| {
                let transactions = group["transactions"].as_array().unwrap();
                assert_eq!(transactions.len(), 1);
                &transactions[0]
            })
            .find(|transaction| transaction["external_id"] == id)
            .unwrap_or_else(|| panic!("missing transaction {id}"))
    };
    let ids: Vec<&str> = groups
        .iter()
        .map(|group| group["transactions"][0]["external_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["B1", "B2", "T1", "S1", "P1", "U1"]);

    let out = by_id("B1");
    assert_eq!(out["type"], "withdrawal");
    assert_eq!(out["amount"], "-150.00");
    assert_eq!(out["currency_code"], "INR");
    assert_eq!(out["description"], "Synthetic Shop");
    assert_eq!(out["source_name"], "Assets:Custom:Bank");
    assert_eq!(out["destination_name"], "Expenses:Uncategorized");
    assert_eq!(out["category_name"], "Food");
    assert_eq!(out["external_id"], "B1");
    let tags = out["tags"].as_array().unwrap();
    assert!(tags.iter().any(|tag| tag == "sumpair"));
    assert!(tags.iter().any(|tag| tag == "id:B1"));
    assert!(tags.iter().any(|tag| tag == "session:session-a"));
    assert!(tags.iter().any(|tag| tag == "source:HDFC"));
    assert!(tags.iter().any(|tag| tag == "disposition:posted"));
    assert!(tags.iter().any(|tag| tag == "engine:engine-test"));
    assert!(tags.iter().any(|tag| tag == "rules:rule-test"));
    assert!(
        tags.iter()
            .any(|tag| tag == "evidence:merge_wrapper/exact/W0|B1")
    );
    assert!(out["notes"].as_str().unwrap().contains("id:B1"));

    let income = by_id("B2");
    assert_eq!(income["type"], "deposit");
    assert_eq!(income["amount"], "5000.00");
    assert_eq!(income["source_name"], "Income:Uncategorized");
    assert_eq!(income["destination_name"], "Assets:HDFC:Synthetic savings");
    assert_eq!(income["category_name"], "Salary");

    let transfer = by_id("T1");
    assert_eq!(transfer["type"], "transfer");
    assert_eq!(transfer["source_name"], "Assets:HDFC:Synthetic savings");
    assert_eq!(transfer["destination_name"], "Equity:Transfers");
    assert!(transfer.get("category_name").is_none());

    let settlement = by_id("S1");
    assert_eq!(settlement["type"], "transfer");
    assert_eq!(settlement["destination_name"], "Equity:CardSettlements");
    assert!(settlement.get("category_name").is_none());

    let pending_sign = by_id("P1");
    assert_eq!(pending_sign["type"], "transfer");
    assert_eq!(pending_sign["source_name"], "Equity:PendingReview");
    assert_eq!(
        pending_sign["destination_name"],
        "Assets:HDFC:Synthetic savings"
    );
    assert_eq!(pending_sign["amount"], "123.45");
    assert!(pending_sign.get("category_name").is_none());
    let pending_tags = pending_sign["tags"].as_array().unwrap();
    assert!(pending_tags.iter().any(|tag| tag == "pending-review:"));
    assert!(pending_tags.iter().any(|tag| tag == "sign-unknown:"));
    assert!(
        pending_sign["notes"]
            .as_str()
            .unwrap()
            .contains("warning:sign unknown row kept for review")
    );

    let unmatched = by_id("U1");
    assert_eq!(unmatched["type"], "withdrawal");
    assert_eq!(unmatched["category_name"], "Food");
    let unmatched_tags = unmatched["tags"].as_array().unwrap();
    assert!(unmatched_tags.iter().any(|tag| tag == "pending-review:"));
    assert!(!unmatched_tags.iter().any(|tag| tag == "sign-unknown:"));
}

#[test]
fn actual_maps_transactions_in_minor_units_with_review_state() {
    let rows = export_rows();
    let exported = export_actual_with(&rows, &category_options()).unwrap();
    for forbidden in [
        "SECRET-ACCOUNT-KEY",
        "SECRET-FILE-LABEL",
        "DETAIL-ONLY",
        "MERGED-ROW",
        "DROPPED-ROW",
    ] {
        assert!(!exported.contains(forbidden), "leaked {forbidden}");
    }

    let value: Value = serde_json::from_str(&exported).unwrap();
    let transactions = value.as_array().unwrap();
    assert_eq!(transactions.len(), 6);
    let ids: Vec<&str> = transactions
        .iter()
        .map(|transaction| transaction["imported_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["B1", "B2", "T1", "S1", "P1", "U1"]);
    let by_id = |id: &str| -> &Value {
        transactions
            .iter()
            .find(|transaction| transaction["imported_id"] == id)
            .unwrap_or_else(|| panic!("missing transaction {id}"))
    };

    let out = by_id("B1");
    assert_eq!(out["account"], "Assets:Custom:Bank");
    assert_eq!(out["date"], "2026-08-18");
    assert_eq!(out["payee"], "Synthetic Shop");
    assert_eq!(out["category"], "Food");
    assert_eq!(out["amount"], -15000);
    assert_eq!(out["cleared"], true);
    assert_eq!(out["imported_id"], "B1");
    let notes = out["notes"].as_str().unwrap();
    assert!(notes.contains("id:B1"));
    assert!(notes.contains("disposition:posted"));
    assert!(notes.contains("engine:engine-test"));
    assert!(notes.contains("rules:rule-test"));

    let income = by_id("B2");
    assert_eq!(income["amount"], 500000);
    assert_eq!(income["category"], "Salary");
    assert_eq!(income["cleared"], true);

    let transfer = by_id("T1");
    assert_eq!(transfer["category"], Value::Null);
    assert_eq!(transfer["amount"], -25000);
    assert_eq!(transfer["cleared"], true);
    assert!(
        transfer["notes"]
            .as_str()
            .unwrap()
            .contains("disposition:own_transfer")
    );

    let settlement = by_id("S1");
    assert_eq!(settlement["category"], Value::Null);
    assert_eq!(settlement["amount"], -100000);
    assert_eq!(settlement["cleared"], true);

    let pending_sign = by_id("P1");
    assert_eq!(pending_sign["category"], Value::Null);
    assert_eq!(pending_sign["amount"], 12345);
    assert_eq!(pending_sign["cleared"], false);
    let pending_notes = pending_sign["notes"].as_str().unwrap();
    assert!(pending_notes.contains("pending-review:"));
    assert!(pending_notes.contains("sign-unknown:"));
    assert!(pending_notes.contains("warning:sign unknown row kept for review"));

    let unmatched = by_id("U1");
    assert_eq!(unmatched["category"], "Food");
    assert_eq!(unmatched["amount"], -5000);
    assert_eq!(unmatched["cleared"], false);
    assert!(
        unmatched["notes"]
            .as_str()
            .unwrap()
            .contains("disposition:unmatched")
    );
}

#[test]
fn unknown_currency_fails_loudly_for_decimal_targets() {
    let mut rows = export_rows();
    rows[1].currency = "XYZ".to_string();
    let error = export_hledger_with(&rows, &TargetOptions::default()).unwrap_err();
    assert!(matches!(
        error,
        TargetError::UnknownCurrencyExponent { ref currency } if currency == "XYZ"
    ));
    assert!(error.to_string().contains("XYZ"));
    assert!(export_firefly_with(&rows, &TargetOptions::default()).is_err());
    assert!(export_actual_with(&rows, &TargetOptions::default()).is_ok());
}

#[test]
fn target_options_deserialize_with_defaults_and_reject_unknown_fields() {
    let parsed: TargetOptions =
        serde_json::from_str(r#"{"categories":{"Groceries":"Food"}}"#).unwrap();
    assert_eq!(parsed.categories.get("Groceries").unwrap(), "Food");
    assert_eq!(parsed.transfer_account, "Equity:Transfers");
    assert_eq!(parsed.currency_exponents.get("INR"), Some(&2));
    assert!(serde_json::from_str::<TargetOptions>(r#"{"unknown":true}"#).is_err());

    assert_eq!(TargetFormat::parse("hledger"), Some(TargetFormat::Hledger));
    assert_eq!(
        TargetFormat::parse("firefly_iii"),
        Some(TargetFormat::Firefly)
    );
    assert_eq!(TargetFormat::parse("actual"), Some(TargetFormat::Actual));
    assert_eq!(TargetFormat::parse("ofx"), None);
    let default =
        export_target_with(TargetFormat::Hledger, &[], &TargetOptions::default()).unwrap();
    assert!(default.is_empty());
}
