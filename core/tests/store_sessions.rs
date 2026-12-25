use sumpair_core::coverage::CoverageGap;
use sumpair_core::enrich::Rule;
use sumpair_core::model::{
    CategorySource, Confidence, Disposition, Evidence, EvidenceKind, EvidenceRule, Row, SourceKind,
    SourceStatus,
};
use sumpair_core::store::{
    Account, AccountKind, MemoryStore, RowEdit, SessionInput, SessionRecord, SessionStats,
    SessionStatus, Store, StoreError,
};

fn row(id: &str, date: &str, session_id: &str, disposition: Disposition) -> Row {
    Row {
        id: id.to_string(),
        schema_version: 1,
        date: date.to_string(),
        amount_minor: -15000,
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
        account_key: Some("SECRET-ACCOUNT-KEY".to_string()),
        account_id: None,
        account_label: "Synthetic account".to_string(),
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
        session_id: session_id.to_string(),
        edited: false,
    }
}

fn reversal(row: Row) -> Row {
    let mut row = row;
    row.evidence.push(Evidence {
        kind: EvidenceKind::Reversal,
        rule: EvidenceRule::ReversalRef,
        related_ids: vec!["other".to_string()],
        detail: String::new(),
        confidence: Confidence::High,
        engine_version: "test".to_string(),
        rule_version: "test".to_string(),
    });
    row
}

fn record(session_id: &str, status: SessionStatus) -> SessionRecord {
    SessionRecord {
        session_id: session_id.to_string(),
        created_at: "2026-12-25T00:00:00Z".to_string(),
        app_version: "test-app".to_string(),
        engine_version: "test-engine".to_string(),
        rule_version: "test-rules".to_string(),
        inputs: vec![SessionInput {
            id: "input-1".to_string(),
            label: Some("Sanitized label".to_string()),
            adapter: "generic_csv@1.0.0".to_string(),
            sha256: "abc123".to_string(),
        }],
        rows_in: 1,
        rows_out: 1,
        stats: SessionStats::default(),
        coverage_gaps: Vec::new(),
        warnings: Vec::new(),
        status,
        notes: String::new(),
    }
}

fn account(id: &str, name: &str) -> Account {
    Account {
        account_id: id.to_string(),
        display_name: name.to_string(),
        kind: AccountKind::BankSavings,
        institution: "Synthetic Bank".to_string(),
        currency: "INR".to_string(),
    }
}

fn rule(id: &str, category: &str) -> Rule {
    Rule {
        rule_id: id.to_string(),
        matcher: sumpair_core::enrich::RuleMatch {
            kind: sumpair_core::enrich::RuleMatchType::Regex,
            pattern: "SYNTHETIC SHOP".to_string(),
            on: sumpair_core::enrich::RuleField::Description,
        },
        name: "Shop".to_string(),
        label: "Shop".to_string(),
        category: category.to_string(),
        priority: 10,
        source: sumpair_core::enrich::RuleSource::User,
    }
}

#[test]
fn session_lifecycle_enforces_transitions_and_commit_order() {
    let mut store = MemoryStore::new();
    assert_eq!(store.install_salt().unwrap(), None);
    store.set_install_salt([7u8; 32]).unwrap();
    assert_eq!(store.install_salt().unwrap(), Some([7u8; 32]));

    assert!(matches!(
        store.create_session(record("s0", SessionStatus::Reviewed), Vec::new()),
        Err(StoreError::InvalidInitialStatus {
            status: SessionStatus::Reviewed
        })
    ));
    store
        .create_session(
            record("s1", SessionStatus::Imported),
            vec![row("r1", "2026-01-02", "s1", Disposition::Posted)],
        )
        .unwrap();
    assert!(matches!(
        store.create_session(record("s1", SessionStatus::Imported), Vec::new()),
        Err(StoreError::SessionExists { .. })
    ));

    assert!(matches!(
        store.transition_session("s1", SessionStatus::Committed),
        Err(StoreError::InvalidTransition {
            from: SessionStatus::Imported,
            to: SessionStatus::Committed,
            ..
        })
    ));
    assert!(store.committed_session_ids().unwrap().is_empty());
    assert_eq!(
        store
            .transition_session("s1", SessionStatus::Reviewed)
            .unwrap()
            .status,
        SessionStatus::Reviewed
    );
    // Repeating the current status is an idempotent read.
    assert_eq!(
        store
            .transition_session("s1", SessionStatus::Reviewed)
            .unwrap()
            .status,
        SessionStatus::Reviewed
    );
    assert_eq!(
        store
            .transition_session("s1", SessionStatus::Committed)
            .unwrap()
            .status,
        SessionStatus::Committed
    );
    assert_eq!(store.committed_session_ids().unwrap(), vec!["s1"]);
    assert!(matches!(
        store.transition_session("s1", SessionStatus::Reviewed),
        Err(StoreError::InvalidTransition {
            from: SessionStatus::Committed,
            to: SessionStatus::Reviewed,
            ..
        })
    ));
    assert_eq!(
        store
            .transition_session("s1", SessionStatus::Undone)
            .unwrap()
            .status,
        SessionStatus::Undone
    );
    assert!(store.committed_session_ids().unwrap().is_empty());
    assert_eq!(store.ledger_rows().unwrap().len(), 0);
    assert!(matches!(
        store.transition_session("s1", SessionStatus::Imported),
        Err(StoreError::InvalidTransition {
            from: SessionStatus::Undone,
            to: SessionStatus::Imported,
            ..
        })
    ));
    store.delete_session("s1").unwrap();
    assert!(matches!(
        store.delete_session("s1"),
        Err(StoreError::SessionNotFound { .. })
    ));
    assert!(matches!(
        store.transition_session("missing", SessionStatus::Reviewed),
        Err(StoreError::SessionNotFound { .. })
    ));
}

#[test]
fn ledger_unions_committed_sessions_by_commit_order_with_dedupe() {
    let mut store = MemoryStore::new();
    store
        .create_session(
            record("s1", SessionStatus::Imported),
            vec![
                row("r1", "2026-01-02", "s1", Disposition::Posted),
                row("r2", "2026-01-01", "s1", Disposition::Posted),
                row("r-merged", "2026-01-01", "s1", Disposition::Merged),
                reversal(row("r-dropped", "2026-01-01", "s1", Disposition::Dropped)),
                reversal(row("r-dropped-2", "2026-01-01", "s1", Disposition::Dropped)),
            ],
        )
        .unwrap();
    store
        .create_session(
            record("s2", SessionStatus::Imported),
            vec![
                row("r2", "2026-01-01", "s2", Disposition::Posted),
                row("r3", "2026-01-03", "s2", Disposition::Posted),
            ],
        )
        .unwrap();
    store
        .create_session(
            record("s3", SessionStatus::Imported),
            vec![row("r4", "2026-01-04", "s3", Disposition::Posted)],
        )
        .unwrap();

    assert_eq!(store.list_sessions().unwrap().len(), 3);
    assert!(store.ledger_rows().unwrap().is_empty());

    for session_id in ["s1", "s2"] {
        store
            .transition_session(session_id, SessionStatus::Reviewed)
            .unwrap();
        store
            .transition_session(session_id, SessionStatus::Committed)
            .unwrap();
    }
    assert_eq!(
        store.session("s1").unwrap().unwrap().status,
        SessionStatus::Committed
    );
    // r2 was first stored from s1; s2 committed later and its copy wins by id.
    let ledger = store.ledger_rows().unwrap();
    assert_eq!(
        ledger.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["r2", "r1", "r3"]
    );
    assert_eq!(ledger[0].session_id, "s2");
    assert_eq!(ledger[1].session_id, "s1");
    assert_eq!(ledger[2].session_id, "s2");
    assert_eq!(store.committed_session_ids().unwrap(), vec!["s1", "s2"]);

    // Undo/recommit moves s1 to the end of commit order, so its r2 copy wins again.
    store
        .transition_session("s1", SessionStatus::Undone)
        .unwrap();
    store
        .transition_session("s1", SessionStatus::Reviewed)
        .unwrap();
    store
        .transition_session("s1", SessionStatus::Committed)
        .unwrap();
    assert_eq!(store.committed_session_ids().unwrap(), vec!["s2", "s1"]);
    let ledger = store.ledger_rows().unwrap();
    let r2_row = ledger.iter().find(|r| r.id == "r2").unwrap();
    assert_eq!(r2_row.session_id, "s1");
    assert_eq!(r2_row.label, "");
    // s3 is still imported, so r4 never enters the ledger.
    assert!(ledger.iter().all(|r| r.id != "r4"));
}

#[test]
fn edits_overlay_by_row_id_and_survive_reimport_but_orphan_without_rows() {
    let mut store = MemoryStore::new();
    let mut original = row("r1", "2026-01-02", "s1", Disposition::Posted);
    original.payee = None;
    store
        .create_session(record("s1", SessionStatus::Imported), vec![original])
        .unwrap();

    let edit_one = RowEdit {
        edit_id: "e1".to_string(),
        row_id: "r1".to_string(),
        label: Some("Grocery run".to_string()),
        category: Some("Food".to_string()),
        payee: None,
    };
    store.put_edit(edit_one.clone()).unwrap();
    assert!(matches!(
        store.put_edit(edit_one),
        Err(StoreError::DuplicateEdit { .. })
    ));
    assert!(matches!(
        store.put_edit(RowEdit {
            edit_id: "e-empty".to_string(),
            row_id: "r1".to_string(),
            label: None,
            category: None,
            payee: None,
        }),
        Err(StoreError::EmptyEdit { .. })
    ));
    assert!(matches!(
        store.put_edit(RowEdit {
            edit_id: "e-missing".to_string(),
            row_id: "missing".to_string(),
            label: Some("x".to_string()),
            category: None,
            payee: None,
        }),
        Err(StoreError::RowNotFound { .. })
    ));
    store
        .put_edit(RowEdit {
            edit_id: "e2".to_string(),
            row_id: "r1".to_string(),
            label: None,
            category: Some("Rent".to_string()),
            payee: Some("Landlord".to_string()),
        })
        .unwrap();
    assert_eq!(
        store
            .list_edits()
            .unwrap()
            .iter()
            .map(|e| e.edit_id.as_str())
            .collect::<Vec<_>>(),
        vec!["e1", "e2"]
    );
    let edited = store.session_rows("s1").unwrap().unwrap();
    assert_eq!(edited[0].label, "Grocery run");
    assert_eq!(edited[0].category, "Rent");
    assert_eq!(edited[0].category_source, CategorySource::User);
    assert_eq!(edited[0].payee.as_deref(), Some("Landlord"));
    assert!(edited[0].edited);
    assert!(store.session_rows("missing").unwrap().is_none());

    // Uncommitted sessions do not expose edits through the ledger.
    assert!(store.ledger_rows().unwrap().is_empty());
    store
        .transition_session("s1", SessionStatus::Reviewed)
        .unwrap();
    store
        .transition_session("s1", SessionStatus::Committed)
        .unwrap();
    let ledger = store.ledger_rows().unwrap();
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].category, "Rent");

    // Deleting the session removes its rows but never deletes edits: they become orphaned.
    store.delete_session("s1").unwrap();
    assert!(store.ledger_rows().unwrap().is_empty());
    assert_eq!(store.orphaned_edits().unwrap().len(), 2);
    assert!(store.session_rows("s1").unwrap().is_none());

    // Re-importing the same stable row id re-applies the recorded edits and clears orphan state.
    store
        .create_session(
            record("s1-reimport", SessionStatus::Imported),
            vec![row("r1", "2026-01-02", "s1-reimport", Disposition::Posted)],
        )
        .unwrap();
    assert!(store.orphaned_edits().unwrap().is_empty());
    let reimported = store.session_rows("s1-reimport").unwrap().unwrap();
    assert_eq!(reimported[0].label, "Grocery run");
    assert_eq!(reimported[0].category, "Rent");
}

#[test]
fn accounts_keys_and_rules_stay_internal_and_deterministic() {
    let mut store = MemoryStore::new();
    store.put_account(account("acct-b", "Second")).unwrap();
    store.put_account(account("acct-a", "First")).unwrap();
    assert_eq!(
        store
            .list_accounts()
            .unwrap()
            .iter()
            .map(|a| a.account_id.as_str())
            .collect::<Vec<_>>(),
        vec!["acct-a", "acct-b"]
    );

    assert!(matches!(
        store.link_account_key("missing", "KEY-SECRET-1"),
        Err(StoreError::AccountNotFound { .. })
    ));
    store.link_account_key("acct-a", "KEY-SECRET-1").unwrap();
    store.link_account_key("acct-a", "KEY-SECRET-1").unwrap();
    assert_eq!(
        store.account_id_for_key("KEY-SECRET-1").unwrap().as_deref(),
        Some("acct-a")
    );
    assert_eq!(
        store.account_keys_for_id("acct-a").unwrap(),
        vec!["KEY-SECRET-1"]
    );
    let conflict = store
        .link_account_key("acct-b", "KEY-SECRET-1")
        .unwrap_err();
    assert_eq!(conflict, StoreError::AccountKeyConflict);
    assert!(!conflict.to_string().contains("KEY-SECRET-1"));
    assert!(!format!("{conflict:?}").contains("KEY-SECRET-1"));

    store.put_rule(rule("r1", "Groceries")).unwrap();
    store.put_rule(rule("r2", "Utilities")).unwrap();
    store.put_rule(rule("r1", "Supermarket")).unwrap();
    assert_eq!(
        store
            .list_rules()
            .unwrap()
            .iter()
            .map(|r| (r.rule_id.as_str(), r.category.as_str()))
            .collect::<Vec<_>>(),
        vec![("r1", "Supermarket"), ("r2", "Utilities")]
    );
    store.delete_rule("r1").unwrap();
    assert!(matches!(
        store.delete_rule("r1"),
        Err(StoreError::RuleNotFound { .. })
    ));
    assert_eq!(store.list_rules().unwrap().len(), 1);

    // Coverage gaps serialize as internal metadata; no Store error exposes a raw key.
    let record = SessionRecord {
        coverage_gaps: vec![CoverageGap {
            account_key: "KEY-SECRET-1".to_string(),
            missing: vec!["2026-02-01/2026-02-28".to_string()],
        }],
        ..record("s-gap", SessionStatus::Imported)
    };
    store.create_session(record, Vec::new()).unwrap();
    let salted = MemoryStore::with_install_salt([7u8; 32]);
    let debug = format!("{salted:?}");
    assert!(debug.contains("<redacted>"));
    assert!(!debug.contains("7, 7"));
}
