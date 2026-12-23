use sumpair_core::filter::DateWindow;
use sumpair_core::model::{
    CategorySource, Confidence, Disposition, EvidenceKind, EvidenceRule, RefType, Row, SourceKind,
    SourceStatus, TypedRef,
};
use sumpair_core::reconcile::{
    CardStatementSummary, ReconcileConfig, ReconcileInput, ReconcileOutput, reconcile,
};

fn base_row(
    id: &str,
    date: &str,
    amount: i64,
    source: &str,
    kind: SourceKind,
    account: &str,
) -> Row {
    Row {
        id: id.to_string(),
        schema_version: 1,
        date: date.to_string(),
        amount_minor: amount,
        sign_inferred: true,
        currency: "INR".to_string(),
        description: format!("transaction {id}"),
        payee: None,
        refs: Vec::new(),
        source: source.to_string(),
        source_kind: kind,
        source_file_id: format!("file-{id}"),
        source_file_label: None,
        adapter: "test@1.0.0".to_string(),
        account_key: Some(account.to_string()),
        account_id: None,
        account_label: format!("{account} label"),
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
        session_id: "session-1".to_string(),
        edited: false,
    }
}

fn desc(mut row: Row, value: &str) -> Row {
    row.description = value.to_string();
    row
}

trait RowExt {
    fn reference(self, kind: RefType, value: &str) -> Row;
    fn file(self, value: &str) -> Row;
    fn status(self, value: SourceStatus) -> Row;
    fn into_payee(self, value: &str) -> Row;
}

impl RowExt for Row {
    fn reference(mut self, kind: RefType, value: &str) -> Row {
        self.refs.push(TypedRef {
            kind,
            value: value.to_string(),
        });
        self
    }

    fn file(mut self, value: &str) -> Row {
        self.source_file_id = value.to_string();
        self
    }

    fn status(mut self, value: SourceStatus) -> Row {
        self.source_status = value;
        self
    }

    fn into_payee(mut self, value: &str) -> Row {
        self.payee = Some(value.to_string());
        self
    }
}

fn no_account(mut row: Row) -> Row {
    row.account_key = None;
    row.account_id = None;
    row
}

fn card_summary(
    account_key: &str,
    issuer: &str,
    total_minor: i64,
    due_date: &str,
    row_ids: &[&str],
) -> CardStatementSummary {
    CardStatementSummary {
        account_key: account_key.to_string(),
        issuer: issuer.to_string(),
        currency: "INR".to_string(),
        total_minor,
        due_date: due_date.to_string(),
        row_ids: row_ids.iter().map(|id| (*id).to_string()).collect(),
        payment_refs: Vec::new(),
    }
}

fn run(
    rows: Vec<Row>,
    cards: Vec<CardStatementSummary>,
    config: &ReconcileConfig,
) -> ReconcileOutput {
    let rows_in = rows.len();
    let output = reconcile(
        ReconcileInput {
            rows,
            card_statements: cards,
        },
        config,
    );
    assert_eq!(output.rows_in(), rows_in, "row accounting must hold");
    assert_eq!(
        output.rows_in(),
        output.surviving() + output.consumed.len() + output.dropped.len()
    );
    for removed in output.consumed.iter().chain(output.dropped.iter()) {
        assert!(
            !removed.evidence.is_empty(),
            "removed row {} must carry evidence",
            removed.id
        );
    }
    output
}

fn find<'a>(output: &'a ReconcileOutput, id: &str) -> Option<&'a Row> {
    output
        .rows
        .iter()
        .chain(output.consumed.iter())
        .chain(output.dropped.iter())
        .find(|row| row.id == id)
}

fn has_rule(row: &Row, rule: EvidenceRule) -> bool {
    row.evidence.iter().any(|evidence| evidence.rule == rule)
}

#[test]
fn merge_wrapper_uses_ref_then_exact_and_bank_before_card() {
    let rows = vec![
        desc(
            base_row(
                "B1",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "UPI SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "W1",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "UPI SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "B2",
                "2026-08-18",
                -50_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "CARD SHOP PAYMENT",
        ),
        desc(
            base_row(
                "W2",
                "2026-08-19",
                -50_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "CARD SHOP PAYMENT",
        ),
        desc(
            base_row(
                "C2",
                "2026-08-18",
                -50_000,
                "HDFC_CARD",
                SourceKind::Card,
                "card-a",
            ),
            "CARD SHOP PAYMENT",
        ),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());

    assert_eq!(output.consumed.len(), 2);
    let b1 = find(&output, "B1").unwrap();
    let b2 = find(&output, "B2").unwrap();
    let c2 = find(&output, "C2").unwrap();
    assert!(has_rule(b1, EvidenceRule::Ref));
    assert!(has_rule(b2, EvidenceRule::Exact));
    assert!(
        !has_rule(c2, EvidenceRule::Exact),
        "bank target claims before card"
    );
    assert_eq!(b1.disposition, Disposition::Posted);
    assert_eq!(b2.disposition, Disposition::Posted);
    assert_eq!(
        find(&output, "W1").unwrap().disposition,
        Disposition::Merged
    );
    assert_eq!(
        find(&output, "W2").unwrap().disposition,
        Disposition::Merged
    );
}

#[test]
fn wrapper_merges_into_card_when_bank_row_is_absent() {
    let rows = vec![
        desc(
            base_row(
                "C1",
                "2026-08-18",
                -100_000,
                "HDFC_CARD",
                SourceKind::Card,
                "card-a",
            ),
            "CARD SPEND",
        ),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "CARD SPEND",
        ),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());
    assert_eq!(output.consumed.len(), 1);
    let card = find(&output, "C1").unwrap();
    assert_eq!(card.disposition, Disposition::Posted);
    assert!(has_rule(card, EvidenceRule::Exact));
    assert_eq!(find(&output, "W").unwrap().disposition, Disposition::Merged);
}

#[test]
fn discount_tiers_merge_lower_bank_charge_into_wrapper_face_value() {
    let config = ReconcileConfig {
        discount_markers: vec!["OFFER".into()],
        ..ReconcileConfig::default()
    };

    let marker_and_name = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -90_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP X OFFER PAYMENT",
        ),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "PAYMENT",
        )
        .into_payee("SHOP X"),
    ];
    let output = run(marker_and_name, Vec::new(), &config);
    assert!(has_rule(
        find(&output, "B").unwrap(),
        EvidenceRule::DiscountMarkerName
    ));

    let marker_only = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -90_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "OFFER PAYMENT",
        ),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "PAYMENT",
        )
        .into_payee("OTHER SHOP"),
    ];
    let output = run(marker_only, Vec::new(), &config);
    assert!(has_rule(
        find(&output, "B").unwrap(),
        EvidenceRule::DiscountMarker
    ));

    let name_only = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -90_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP X PAYMENT",
        ),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "PAYMENT",
        )
        .into_payee("SHOP X"),
    ];
    let output = run(name_only, Vec::new(), &config);
    assert!(has_rule(
        find(&output, "B").unwrap(),
        EvidenceRule::DiscountName
    ));
}

#[test]
fn guard_ref_conflict_blocks_exact_merge_and_surfaces_wrapper() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "SHOP PAYMENT",
        )
        .reference(RefType::Utr, "222222222222"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());

    assert!(output.consumed.is_empty());
    let wrapper = find(&output, "W").unwrap();
    assert_eq!(wrapper.disposition, Disposition::Unmatched);
    assert!(!wrapper.warnings.is_empty());
    assert_eq!(find(&output, "B").unwrap().disposition, Disposition::Posted);
}

#[test]
fn guard_load_claim_reserves_bank_topup_and_own_transfer_pairs_it() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "WALLET TOPUP",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "V",
                "2026-08-18",
                100_000,
                "WALLET",
                SourceKind::Generic,
                "wallet-b",
            ),
            "RECEIVED",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet-a",
            ),
            "SHOP PAYMENT",
        )
        .reference(RefType::Utr, "222222222222"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());

    assert!(output.consumed.is_empty());
    let bank = find(&output, "B").unwrap();
    let wallet = find(&output, "V").unwrap();
    assert_eq!(bank.disposition, Disposition::OwnTransfer);
    assert_eq!(wallet.disposition, Disposition::OwnTransfer);
    assert!(has_rule(bank, EvidenceRule::OwnTransferRef));
    assert!(!has_rule(bank, EvidenceRule::Exact));
    assert_eq!(
        find(&output, "W").unwrap().disposition,
        Disposition::Unmatched
    );
}

#[test]
fn reversed_wrapper_payment_does_not_survive_as_spend() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "V",
                "2026-08-19",
                100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "REV- SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet-a",
            ),
            "SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());

    assert!(output.rows.is_empty(), "no phantom spend may survive");
    assert_eq!(output.consumed.len(), 1);
    assert_eq!(output.dropped.len(), 2);
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::Dropped);
    assert!(has_rule(bank, EvidenceRule::Ref));
    assert!(has_rule(bank, EvidenceRule::ReversalRef));
}

#[test]
fn ref_less_topup_narration_reserve_blocks_wrapper_merge() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "WALLET TOPUP NO REF",
        ),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet-a",
            ),
            "SHOP PAYMENT",
        ),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());

    assert!(output.consumed.is_empty());
    assert_eq!(
        find(&output, "W").unwrap().disposition,
        Disposition::Unmatched
    );
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::Warning);
    assert!(
        bank.warnings
            .iter()
            .any(|warning| warning.contains("unpaired own-transfer"))
    );
}

#[test]
fn settlement_target_reserve_blocks_wrapper_and_bank_is_classified() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-04",
                -500_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "CRED CARD BILL PAYMENT",
        ),
        desc(
            base_row(
                "W",
                "2026-08-04",
                -500_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet-a",
            ),
            "SHOP PAYMENT",
        ),
        desc(
            base_row(
                "C1",
                "2026-07-01",
                -500_000,
                "HDFC_CARD",
                SourceKind::Card,
                "card-a",
            ),
            "CARD SPEND",
        ),
    ];
    let cards = vec![card_summary(
        "card-a",
        "HDFC CARD",
        500_000,
        "2026-08-05",
        &["C1"],
    )];
    let output = run(rows, cards, &ReconcileConfig::default());

    assert!(output.consumed.is_empty());
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::CardSettlement);
    assert!(has_rule(bank, EvidenceRule::SettlementMarkerAmount));
    let wrapper = find(&output, "W").unwrap();
    assert_eq!(wrapper.disposition, Disposition::Unmatched);
    assert!(!wrapper.warnings.is_empty());
    let card = find(&output, "C1").unwrap();
    assert_eq!(card.disposition, Disposition::Posted);
}

#[test]
fn settlement_tiers_ref_issuer_and_marker() {
    let card_row = desc(
        base_row(
            "C1",
            "2026-07-01",
            -500_000,
            "HDFC_CARD",
            SourceKind::Card,
            "card-a",
        ),
        "CARD SPEND",
    );

    let mut summary = card_summary("card-a", "HDFC CARD", 500_000, "2026-08-05", &["C1"]);
    summary.payment_refs.push(TypedRef {
        kind: RefType::Utr,
        value: "333333333333".into(),
    });
    let rows = vec![
        card_row.clone(),
        desc(
            base_row(
                "B",
                "2026-08-04",
                -500_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "PAYMENT",
        )
        .reference(RefType::Utr, "333333333333"),
    ];
    let output = run(rows, vec![summary], &ReconcileConfig::default());
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::CardSettlement);
    assert!(has_rule(bank, EvidenceRule::SettlementRef));

    let rows = vec![
        card_row.clone(),
        desc(
            base_row(
                "B",
                "2026-08-04",
                -500_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "HDFC CARD BILL PAYMENT",
        ),
    ];
    let cards = vec![card_summary(
        "card-a",
        "HDFC CARD",
        500_000,
        "2026-08-05",
        &["C1"],
    )];
    let output = run(rows, cards, &ReconcileConfig::default());
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::CardSettlement);
    assert!(has_rule(bank, EvidenceRule::SettlementIssuerAmount));

    let rows = vec![
        card_row,
        desc(
            base_row(
                "B",
                "2026-08-04",
                -500_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "CRED PAYMENT",
        ),
    ];
    let cards = vec![card_summary(
        "other-card",
        "OTHER BANK",
        500_000,
        "2026-08-05",
        &[],
    )];
    let output = run(rows, cards, &ReconcileConfig::default());
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::CardSettlement);
    assert!(has_rule(bank, EvidenceRule::SettlementMarkerAmount));
}

#[test]
fn settlement_ambiguity_and_missing_card_statement_warn() {
    let bank = desc(
        base_row(
            "B",
            "2026-08-04",
            -500_000,
            "HDFC",
            SourceKind::Bank,
            "bank-a",
        ),
        "CRED PAYMENT",
    );
    let summaries = vec![
        card_summary("card-a", "BANK A", 500_000, "2026-08-05", &["C1"]),
        card_summary("card-b", "BANK B", 500_000, "2026-08-05", &["C2"]),
    ];
    let output = run(vec![bank.clone()], summaries, &ReconcileConfig::default());
    let row = find(&output, "B").unwrap();
    assert_eq!(row.disposition, Disposition::Warning);
    assert!(
        row.warnings
            .iter()
            .any(|warning| warning.contains("multiple"))
    );

    let output = run(vec![bank], Vec::new(), &ReconcileConfig::default());
    let row = find(&output, "B").unwrap();
    assert_eq!(row.disposition, Disposition::Warning);
    assert!(
        row.warnings
            .iter()
            .any(|warning| warning.contains("card statement"))
    );
}

#[test]
fn settlement_partial_sums_multiple_debits_to_total() {
    let rows = vec![
        desc(
            base_row(
                "C1",
                "2026-07-01",
                -500_000,
                "HDFC_CARD",
                SourceKind::Card,
                "card-a",
            ),
            "CARD SPEND",
        ),
        desc(
            base_row(
                "B1",
                "2026-08-04",
                -200_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "CRED PAYMENT",
        ),
        desc(
            base_row(
                "B2",
                "2026-08-05",
                -300_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "CRED PAYMENT",
        ),
    ];
    let cards = vec![card_summary(
        "card-a",
        "HDFC CARD",
        500_000,
        "2026-08-05",
        &["C1"],
    )];
    let output = run(rows, cards, &ReconcileConfig::default());

    for id in ["B1", "B2"] {
        let row = find(&output, id).unwrap();
        assert_eq!(row.disposition, Disposition::CardSettlement);
        assert!(has_rule(row, EvidenceRule::SettlementPartial));
    }
    assert_eq!(
        find(&output, "C1").unwrap().disposition,
        Disposition::Posted
    );
}

#[test]
fn reversals_drop_full_pair_and_warn_on_lone_or_partial() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -50_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "UPI SHOP",
        )
        .reference(RefType::Utr, "444444444444"),
        desc(
            base_row(
                "V",
                "2026-08-19",
                50_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "REV- UPI SHOP",
        )
        .reference(RefType::Utr, "444444444444"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());
    assert!(output.rows.is_empty());
    assert_eq!(output.dropped.len(), 2);
    for id in ["B", "V"] {
        let row = find(&output, id).unwrap();
        assert_eq!(row.disposition, Disposition::Dropped);
        assert!(has_rule(row, EvidenceRule::ReversalRef));
    }

    let lone = desc(
        base_row(
            "V",
            "2026-08-19",
            50_000,
            "HDFC",
            SourceKind::Bank,
            "bank-a",
        ),
        "REV- NO MATCH",
    );
    let output = run(vec![lone], Vec::new(), &ReconcileConfig::default());
    let row = find(&output, "V").unwrap();
    assert_eq!(row.disposition, Disposition::Warning);
    assert!(
        row.warnings
            .iter()
            .any(|warning| warning.contains("no matching original"))
    );

    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "UPI SHOP",
        )
        .reference(RefType::Utr, "555555555555"),
        desc(
            base_row(
                "V",
                "2026-08-19",
                40_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "REV- PARTIAL UPI SHOP",
        )
        .reference(RefType::Utr, "555555555555"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());
    assert!(output.dropped.is_empty());
    for id in ["B", "V"] {
        let row = find(&output, id).unwrap();
        assert_eq!(row.disposition, Disposition::Warning);
        assert!(
            row.warnings
                .iter()
                .any(|warning| warning.contains("partial reversal"))
        );
    }
}

#[test]
fn own_transfers_pair_by_ref_and_by_amount_date() {
    let config = ReconcileConfig {
        own_names: vec!["JOHN DOE".into(), "JANE DOE".into()],
        ..ReconcileConfig::default()
    };
    let rows = vec![
        desc(
            base_row(
                "A1",
                "2026-08-18",
                -200_000,
                "BANK_A",
                SourceKind::Bank,
                "acct-a",
            ),
            "NEFT JOHN DOE LOAD",
        )
        .reference(RefType::Utr, "666666666666"),
        desc(
            base_row(
                "A2",
                "2026-08-18",
                200_000,
                "WALLET_B",
                SourceKind::Generic,
                "acct-b",
            ),
            "WALLET TOPUP",
        )
        .reference(RefType::Utr, "666666666666"),
        desc(
            base_row(
                "B1",
                "2026-08-18",
                -150_000,
                "BANK_A",
                SourceKind::Bank,
                "acct-a",
            ),
            "NEFT JANE DOE",
        ),
        desc(
            base_row(
                "B2",
                "2026-08-19",
                150_000,
                "BANK_B",
                SourceKind::Bank,
                "acct-b",
            ),
            "NEFT JANE DOE",
        ),
    ];
    let output = run(rows, Vec::new(), &config);

    let a1 = find(&output, "A1").unwrap();
    let a2 = find(&output, "A2").unwrap();
    assert_eq!(a1.disposition, Disposition::OwnTransfer);
    assert_eq!(a2.disposition, Disposition::OwnTransfer);
    assert!(has_rule(a1, EvidenceRule::OwnTransferRef));

    let b1 = find(&output, "B1").unwrap();
    let b2 = find(&output, "B2").unwrap();
    assert_eq!(b1.disposition, Disposition::OwnTransfer);
    assert_eq!(b2.disposition, Disposition::OwnTransfer);
    assert!(has_rule(b1, EvidenceRule::OwnTransferAmountDate));
}

#[test]
fn own_transfer_requires_distinct_account_identity_and_warns_unpaired() {
    let config = ReconcileConfig {
        own_names: vec!["JANE DOE".into()],
        ..ReconcileConfig::default()
    };
    let rows = vec![
        desc(
            base_row(
                "A",
                "2026-08-18",
                -150_000,
                "BANK_A",
                SourceKind::Bank,
                "acct-a",
            ),
            "NEFT JANE DOE",
        ),
        desc(
            base_row(
                "B",
                "2026-08-18",
                150_000,
                "BANK_A",
                SourceKind::Bank,
                "acct-a",
            ),
            "NEFT JANE DOE",
        ),
        no_account(desc(
            base_row(
                "C",
                "2026-08-18",
                -90_000,
                "BANK_A",
                SourceKind::Bank,
                "label",
            ),
            "NEFT JANE DOE",
        )),
    ];
    let output = run(rows, Vec::new(), &config);

    for id in ["A", "B", "C"] {
        let row = find(&output, id).unwrap();
        assert_ne!(row.disposition, Disposition::OwnTransfer);
        assert_eq!(row.disposition, Disposition::Warning);
        assert!(
            row.warnings
                .iter()
                .any(|warning| warning.contains("unpaired own-transfer"))
        );
    }
}

#[test]
fn dedupe_txn_status_manual_and_overlap_are_one_to_one() {
    let txn_rows = vec![
        desc(
            base_row(
                "R1",
                "2026-08-18",
                -100_000,
                "CRED",
                SourceKind::Wrapper,
                "wallet",
            ),
            "PAYMENT",
        )
        .reference(RefType::ProviderTxnId, "TX1")
        .file("export-1")
        .status(SourceStatus::Success),
        desc(
            base_row(
                "R2",
                "2026-08-18",
                -100_000,
                "CRED",
                SourceKind::Wrapper,
                "wallet",
            ),
            "PAYMENT",
        )
        .reference(RefType::ProviderTxnId, "TX1")
        .file("export-2")
        .status(SourceStatus::Failed),
    ];
    let output = run(txn_rows, Vec::new(), &ReconcileConfig::default());
    let survivor = find(&output, "R1").unwrap();
    assert_eq!(survivor.source_status, SourceStatus::Success);
    let dropped = find(&output, "R2").unwrap();
    assert_eq!(dropped.disposition, Disposition::Dropped);
    assert!(has_rule(dropped, EvidenceRule::DedupeTxn));

    let rows = vec![
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "CRED",
                SourceKind::Wrapper,
                "wallet",
            ),
            "PAYMENT",
        )
        .file("cred-export"),
        desc(
            base_row(
                "M",
                "2026-08-18",
                -100_000,
                "MANUAL",
                SourceKind::Manual,
                "manual",
            ),
            "manual entry",
        )
        .file("manual-1"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());
    assert_eq!(
        find(&output, "W").unwrap().disposition,
        Disposition::Unmatched
    );
    let dropped = find(&output, "M").unwrap();
    assert_eq!(dropped.disposition, Disposition::Dropped);
    assert!(has_rule(dropped, EvidenceRule::DedupeDateAmount));

    let rows = vec![
        desc(
            base_row(
                "X",
                "2026-08-18",
                -10_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP",
        )
        .file("export-1"),
        desc(
            base_row(
                "Y1",
                "2026-08-18",
                -10_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP",
        )
        .file("export-2"),
        desc(
            base_row(
                "Y2",
                "2026-08-18",
                -10_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "SHOP",
        )
        .file("export-2"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());
    assert_eq!(output.dropped.len(), 1);
    assert_eq!(output.rows.len(), 2);
    let mut survivors: Vec<&str> = output.rows.iter().map(|row| row.id.as_str()).collect();
    survivors.sort();
    assert_eq!(survivors, vec!["X", "Y2"]);
}

#[test]
fn cross_currency_sign_unknown_and_lineage_evidence_fields() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "UPI SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "UPI SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
    ];
    let mut usd = rows.clone();
    usd[1].currency = "USD".into();
    let output = run(usd, Vec::new(), &ReconcileConfig::default());
    assert!(output.consumed.is_empty());
    assert_eq!(
        find(&output, "W").unwrap().disposition,
        Disposition::Unmatched
    );

    let mut unsigned = rows;
    unsigned[1].sign_inferred = false;
    let output = run(unsigned, Vec::new(), &ReconcileConfig::default());
    assert!(output.consumed.is_empty());
    let wrapper = find(&output, "W").unwrap();
    assert_eq!(wrapper.disposition, Disposition::Warning);
    assert!(!wrapper.warnings.is_empty());
}

#[test]
fn output_evidence_records_engine_and_rule_versions() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-08-18",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "UPI SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
        desc(
            base_row(
                "W",
                "2026-08-18",
                -100_000,
                "WALLET",
                SourceKind::Wrapper,
                "wallet",
            ),
            "UPI SHOP PAYMENT",
        )
        .reference(RefType::Utr, "111111111111"),
    ];
    let output = run(rows, Vec::new(), &ReconcileConfig::default());
    let bank = find(&output, "B").unwrap();
    let record = bank.evidence.first().unwrap();
    assert_eq!(record.kind, EvidenceKind::MergeWrapper);
    assert_eq!(record.confidence, Confidence::High);
    assert_eq!(record.engine_version, "0.0.0");
    assert_eq!(record.rule_version, "2026-01");
    assert_eq!(record.related_ids.len(), 2);
    assert!(!record.detail.is_empty());
}

#[test]
fn date_window_filters_after_pairing_and_records_filter_evidence() {
    let rows = vec![
        desc(
            base_row(
                "B",
                "2026-06-30",
                -100_000,
                "HDFC",
                SourceKind::Bank,
                "bank-a",
            ),
            "UPI JANE DOE TRANSFER",
        ),
        desc(
            base_row(
                "I",
                "2026-07-01",
                100_000,
                "ICICI",
                SourceKind::Bank,
                "bank-b",
            ),
            "UPI JANE DOE TRANSFER",
        ),
    ];
    let config = ReconcileConfig {
        own_names: vec!["JANE DOE".into()],
        date_window: Some(
            DateWindow::new(Some("2026-06-01".into()), Some("2026-06-30".into())).unwrap(),
        ),
        ..ReconcileConfig::default()
    };
    let output = run(rows, Vec::new(), &config);

    assert_eq!(output.rows_in(), 2);
    assert_eq!(output.rows.len(), 1);
    assert!(output.consumed.is_empty());
    assert_eq!(output.dropped.len(), 1);
    let bank = find(&output, "B").unwrap();
    assert_eq!(bank.disposition, Disposition::OwnTransfer);
    let outside = &output.dropped[0];
    assert_eq!(outside.id, "I");
    assert_eq!(outside.disposition, Disposition::Dropped);
    let record = outside.evidence.last().unwrap();
    assert_eq!(record.kind, EvidenceKind::Filter);
    assert_eq!(record.rule, EvidenceRule::DateWindow);
    assert_eq!(record.related_ids, vec!["I"]);
    assert_eq!(
        record.detail,
        "outside requested date window (2026-06-01..=2026-06-30)"
    );
    assert_eq!(record.engine_version, config.engine_version);
    assert_eq!(record.rule_version, config.rule_version);
}
