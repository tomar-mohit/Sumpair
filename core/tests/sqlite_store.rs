#![cfg(feature = "sqlite")]

use std::path::PathBuf;

use sumpair_core::coverage::CoverageGap;
use sumpair_core::enrich::Rule;
use sumpair_core::model::{
    CategorySource, Confidence, Disposition, Evidence, EvidenceKind, EvidenceRule, Row, SourceKind,
    SourceStatus,
};
use sumpair_core::sqlite_store::SqliteStore;
use sumpair_core::store::{
    Account, AccountKind, RowEdit, SessionInput, SessionRecord, SessionStats, SessionStatus, Store,
    StoreError,
};

fn temp_db(label: &str) -> PathBuf {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "sumpair-{label}-{}-{millis}.sqlite3",
        std::process::id()
    ))
}

fn remove_db(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("sqlite3-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite3-shm"));
}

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
        source_file_label: Some("Sanitized label".to_string()),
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
        notes: "test note".to_string(),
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
fn sqlite_store_persists_state_across_reopen() {
    let path = temp_db("persist");
    {
        let mut store = SqliteStore::open(&path).unwrap();
        store.set_install_salt([9u8; 32]).unwrap();
        store.put_account(account("acct-b", "Second")).unwrap();
        store.put_account(account("acct-a", "First")).unwrap();
        store
            .link_account_key("acct-a", "SECRET-ACCOUNT-KEY")
            .unwrap();
        store.put_rule(rule("r1", "Groceries")).unwrap();

        let mut session = record("s1", SessionStatus::Imported);
        session.inputs[0].label = Some("Sanitized label".to_string());
        session.warnings = vec!["coverage warning".to_string()];
        session.coverage_gaps = vec![CoverageGap {
            account_key: "SECRET-ACCOUNT-KEY".to_string(),
            missing: vec!["2026-02-01/2026-02-28".to_string()],
        }];
        session.stats = SessionStats {
            merged: 1,
            ..SessionStats::default()
        };
        store
            .create_session(
                session,
                vec![
                    row("r1", "2026-01-02", "s1", Disposition::Posted),
                    row("r2", "2026-01-01", "s1", Disposition::Merged),
                ],
            )
            .unwrap();
        store
            .put_edit(RowEdit {
                edit_id: "e1".to_string(),
                row_id: "r1".to_string(),
                label: Some("Grocery run".to_string()),
                category: Some("Food".to_string()),
                payee: None,
            })
            .unwrap();
        store
            .transition_session("s1", SessionStatus::Reviewed)
            .unwrap();
        store
            .transition_session("s1", SessionStatus::Committed)
            .unwrap();
    }

    {
        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.install_salt().unwrap(), Some([9u8; 32]));
        assert_eq!(
            store
                .list_accounts()
                .unwrap()
                .iter()
                .map(|item| item.account_id.as_str())
                .collect::<Vec<_>>(),
            vec!["acct-a", "acct-b"]
        );
        assert_eq!(
            store
                .account_id_for_key("SECRET-ACCOUNT-KEY")
                .unwrap()
                .as_deref(),
            Some("acct-a")
        );
        assert_eq!(
            store.account_keys_for_id("acct-a").unwrap(),
            vec!["SECRET-ACCOUNT-KEY"]
        );
        assert_eq!(
            store
                .list_rules()
                .unwrap()
                .iter()
                .map(|item| item.rule_id.as_str())
                .collect::<Vec<_>>(),
            vec!["r1"]
        );

        let sessions = store.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id, "s1");
        assert_eq!(sessions[0].status, SessionStatus::Committed);
        assert_eq!(sessions[0].inputs[0].sha256, "abc123");
        assert_eq!(sessions[0].stats.merged, 1);
        assert_eq!(sessions[0].warnings, vec!["coverage warning"]);
        assert_eq!(
            sessions[0].coverage_gaps[0].account_key,
            "SECRET-ACCOUNT-KEY"
        );
        assert_eq!(
            store.committed_session_ids().unwrap(),
            vec!["s1".to_string()]
        );

        assert_eq!(store.list_edits().unwrap().len(), 1);
        let ledger = store.ledger_rows().unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].id, "r1");
        assert_eq!(ledger[0].label, "Grocery run");
        assert_eq!(ledger[0].category, "Food");
        assert_eq!(ledger[0].category_source, CategorySource::User);

        // Reopen is idempotent: edits and status still apply, and another reopen does not rerun
        // migrations or duplicate rows.
        assert_eq!(store.session_rows("s1").unwrap().unwrap().len(), 2);
        let _ = store.transition_session("s1", SessionStatus::Committed);
        drop(store);
        let reopened = SqliteStore::open(&path).unwrap();
        assert_eq!(reopened.ledger_rows().unwrap().len(), 1);
    }

    remove_db(&path);
}

#[test]
fn sqlite_store_enforces_session_edit_and_ledger_contract() {
    let mut store = SqliteStore::open_in_memory().unwrap();
    assert!(matches!(
        store.create_session(record("s0", SessionStatus::Reviewed), Vec::new()),
        Err(StoreError::InvalidInitialStatus {
            status: SessionStatus::Reviewed
        })
    ));
    store
        .create_session(
            record("s1", SessionStatus::Imported),
            vec![
                row("r1", "2026-01-02", "s1", Disposition::Posted),
                row("r2", "2026-01-01", "s1", Disposition::Posted),
                row("r-merged", "2026-01-01", "s1", Disposition::Merged),
                reversal(row("r-dropped", "2026-01-01", "s1", Disposition::Dropped)),
            ],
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
    store
        .transition_session("s1", SessionStatus::Reviewed)
        .unwrap();
    // Same-status transition is an idempotent read.
    assert_eq!(
        store
            .transition_session("s1", SessionStatus::Reviewed)
            .unwrap()
            .status,
        SessionStatus::Reviewed
    );
    store
        .transition_session("s1", SessionStatus::Committed)
        .unwrap();
    assert_eq!(store.committed_session_ids().unwrap(), vec!["s1"]);
    assert_eq!(
        store
            .ledger_rows()
            .unwrap()
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["r2", "r1"]
    );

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
        .transition_session("s2", SessionStatus::Reviewed)
        .unwrap();
    store
        .transition_session("s2", SessionStatus::Committed)
        .unwrap();
    assert_eq!(store.committed_session_ids().unwrap(), vec!["s1", "s2"]);
    let ledger = store.ledger_rows().unwrap();
    assert_eq!(
        ledger
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["r2", "r1", "r3"]
    );
    assert_eq!(
        ledger
            .iter()
            .find(|item| item.id == "r2")
            .unwrap()
            .session_id,
        "s2"
    );
    // Undo/recommit appends s1 to commit order, so its r2 copy wins again.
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
    assert_eq!(
        ledger
            .iter()
            .find(|item| item.id == "r2")
            .unwrap()
            .session_id,
        "s1"
    );

    // Edit validation order: duplicate id, then empty edit, then unknown row.
    store
        .put_edit(RowEdit {
            edit_id: "e1".to_string(),
            row_id: "r1".to_string(),
            label: Some("Grocery run".to_string()),
            category: None,
            payee: None,
        })
        .unwrap();
    assert!(matches!(
        store.put_edit(RowEdit {
            edit_id: "e1".to_string(),
            row_id: "missing".to_string(),
            label: None,
            category: None,
            payee: None,
        }),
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
    let edited = store.session_rows("s1").unwrap().unwrap();
    let edited_row = edited.iter().find(|item| item.id == "r1").unwrap();
    assert_eq!(edited_row.label, "Grocery run");
    assert_eq!(edited_row.category, "Rent");
    assert_eq!(edited_row.payee.as_deref(), Some("Landlord"));

    // Deleting a session removes rows but keeps edits as orphaned; re-import re-applies them.
    store.delete_session("s1").unwrap();
    assert!(matches!(
        store.delete_session("s1"),
        Err(StoreError::SessionNotFound { .. })
    ));
    assert_eq!(store.orphaned_edits().unwrap().len(), 2);
    assert!(store.session_rows("s1").unwrap().is_none());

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
    assert_eq!(reimported[0].payee.as_deref(), Some("Landlord"));

    // Account/key/rule semantics and non-leaking errors match the store contract.
    assert!(matches!(
        store.link_account_key("missing", "KEY-SECRET-1"),
        Err(StoreError::AccountNotFound { .. })
    ));
    store.put_account(account("acct-a", "First")).unwrap();
    store.put_account(account("acct-b", "Second")).unwrap();
    store.link_account_key("acct-a", "KEY-SECRET-1").unwrap();
    store.link_account_key("acct-a", "KEY-SECRET-1").unwrap();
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
            .map(|item| (item.rule_id.as_str(), item.category.as_str()))
            .collect::<Vec<_>>(),
        vec![("r1", "Supermarket"), ("r2", "Utilities")]
    );
    store.delete_rule("r1").unwrap();
    assert!(matches!(
        store.delete_rule("r1"),
        Err(StoreError::RuleNotFound { .. })
    ));
    assert_eq!(store.list_rules().unwrap().len(), 1);
}

#[test]
fn sqlite_store_migrations_record_version_and_are_idempotent() {
    let path = temp_db("migrate");
    {
        let store = SqliteStore::open(&path).unwrap();
        drop(store);
    }
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        let versions: Vec<i64> = connection
            .prepare("SELECT version FROM schema_migrations ORDER BY version")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(versions, vec![1]);
    }
    let store = SqliteStore::open(&path).unwrap();
    drop(store);
    let connection = rusqlite::Connection::open(&path).unwrap();
    let versions: Vec<i64> = connection
        .prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(versions, vec![1]);
    remove_db(&path);
}
