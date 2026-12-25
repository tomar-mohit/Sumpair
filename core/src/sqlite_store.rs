//! SQLite persistence backend behind [`Store`] (D-015, D-021, D-029).
//!
//! This backend is feature-gated (`sqlite`) so the core library stays portable and WASM-friendly
//! by default. It persists sessions, rows, append-only edits, accounts/account-key links, rules,
//! the install salt, and committed-session ledger order in a single local SQLite database.
//!
//! Privacy invariants:
//! - raw filenames/paths, PDF passwords, and statement bytes never enter the database;
//! - `account_key` values are internal opaque metadata and never appear in error messages;
//! - migrations are versioned and applied transactionally on open.
//!
//! Encryption/at-rest protection and encrypted backup (D-014) remain future work; this module
//! only provides the durable local store behind the existing `Store` contract.

use std::fmt;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::enrich::Rule;
use crate::model::Row;
use crate::store::{
    Account, AccountKind, RowEdit, SessionInput, SessionRecord, SessionStats, SessionStatus, Store,
    StoreError, allowed_transition, apply_edits,
};

const META_INSTALL_SALT: &str = "install_salt";

/// Ordered schema migrations; append only (never rewrite an applied migration).
const MIGRATIONS: &[(u32, &str)] = &[(
    1,
    r#"
    CREATE TABLE meta (
        key TEXT PRIMARY KEY,
        value BLOB NOT NULL
    );

    CREATE TABLE sessions (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id TEXT NOT NULL UNIQUE,
        created_at TEXT NOT NULL,
        app_version TEXT NOT NULL,
        engine_version TEXT NOT NULL,
        rule_version TEXT NOT NULL,
        rows_in INTEGER NOT NULL,
        rows_out INTEGER NOT NULL,
        stats_json TEXT NOT NULL,
        coverage_gaps_json TEXT NOT NULL,
        warnings_json TEXT NOT NULL,
        status TEXT NOT NULL,
        notes TEXT NOT NULL
    );

    CREATE TABLE session_inputs (
        session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
        id TEXT NOT NULL,
        label TEXT,
        adapter TEXT NOT NULL,
        sha256 TEXT NOT NULL,
        position INTEGER NOT NULL,
        PRIMARY KEY (session_id, id)
    );

    CREATE TABLE session_rows (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
        row_id TEXT NOT NULL,
        position INTEGER NOT NULL,
        row_json TEXT NOT NULL
    );
    CREATE INDEX session_rows_by_session ON session_rows(session_id, position);
    CREATE INDEX session_rows_by_row_id ON session_rows(row_id);

    CREATE TABLE edits (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        edit_id TEXT NOT NULL UNIQUE,
        row_id TEXT NOT NULL,
        label TEXT,
        category TEXT,
        payee TEXT
    );

    CREATE TABLE accounts (
        account_id TEXT PRIMARY KEY,
        display_name TEXT NOT NULL,
        kind TEXT NOT NULL,
        institution TEXT NOT NULL,
        currency TEXT NOT NULL
    );

    CREATE TABLE account_keys (
        account_key TEXT PRIMARY KEY,
        account_id TEXT NOT NULL REFERENCES accounts(account_id) ON DELETE CASCADE
    );
    CREATE INDEX account_keys_by_account_id ON account_keys(account_id);

    CREATE TABLE rules (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        rule_id TEXT NOT NULL UNIQUE,
        rule_json TEXT NOT NULL
    );

    CREATE TABLE committed_order (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id TEXT NOT NULL UNIQUE REFERENCES sessions(session_id) ON DELETE CASCADE
    );
    "#,
)];

fn storage(error: impl fmt::Display) -> StoreError {
    StoreError::Storage {
        message: error.to_string(),
    }
}

fn stored_data() -> StoreError {
    StoreError::Storage {
        message: "stored data is corrupt or unsupported".to_string(),
    }
}

fn parse_stored_status(value: &str) -> Result<SessionStatus, StoreError> {
    SessionStatus::parse(value).ok_or_else(stored_data)
}

fn parse_stored_kind(value: &str) -> Result<AccountKind, StoreError> {
    AccountKind::parse(value).ok_or_else(stored_data)
}

fn encode_json<T: Serialize>(value: &T) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(storage)
}

fn decode_json<T: DeserializeOwned>(value: &str) -> Result<T, StoreError> {
    serde_json::from_str(value).map_err(storage)
}

fn configure_and_migrate(connection: &mut Connection) -> Result<(), StoreError> {
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
        .map_err(storage)?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );",
        )
        .map_err(storage)?;
    let current: i64 = connection
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(storage)?;
    for (version, sql) in MIGRATIONS {
        if i64::from(*version) <= current {
            continue;
        }
        let transaction = connection.transaction().map_err(storage)?;
        transaction.execute_batch(sql).map_err(storage)?;
        transaction
            .execute(
                "INSERT INTO schema_migrations (version) VALUES (?1)",
                params![i64::from(*version)],
            )
            .map_err(storage)?;
        transaction.commit().map_err(storage)?;
    }
    Ok(())
}

struct SessionColumns {
    created_at: String,
    app_version: String,
    engine_version: String,
    rule_version: String,
    rows_in: i64,
    rows_out: i64,
    stats_json: String,
    coverage_gaps_json: String,
    warnings_json: String,
    status: String,
    notes: String,
}

fn read_session_head(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<SessionColumns>, StoreError> {
    connection
        .query_row(
            "SELECT created_at, app_version, engine_version, rule_version, rows_in, rows_out,
                    stats_json, coverage_gaps_json, warnings_json, status, notes
             FROM sessions WHERE session_id = ?1",
            params![session_id],
            |row| {
                Ok(SessionColumns {
                    created_at: row.get(0)?,
                    app_version: row.get(1)?,
                    engine_version: row.get(2)?,
                    rule_version: row.get(3)?,
                    rows_in: row.get(4)?,
                    rows_out: row.get(5)?,
                    stats_json: row.get(6)?,
                    coverage_gaps_json: row.get(7)?,
                    warnings_json: row.get(8)?,
                    status: row.get(9)?,
                    notes: row.get(10)?,
                })
            },
        )
        .optional()
        .map_err(storage)
}

fn read_session(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<SessionRecord>, StoreError> {
    let Some(head) = read_session_head(connection, session_id)? else {
        return Ok(None);
    };
    let mut statement = connection
        .prepare(
            "SELECT id, label, adapter, sha256
             FROM session_inputs WHERE session_id = ?1 ORDER BY position",
        )
        .map_err(storage)?;
    let mut inputs = Vec::new();
    let input_rows = statement
        .query_map(params![session_id], |row| {
            Ok(SessionInput {
                id: row.get(0)?,
                label: row.get(1)?,
                adapter: row.get(2)?,
                sha256: row.get(3)?,
            })
        })
        .map_err(storage)?;
    for input in input_rows {
        inputs.push(input.map_err(storage)?);
    }
    let rows_in = usize::try_from(head.rows_in).map_err(|_| stored_data())?;
    let rows_out = usize::try_from(head.rows_out).map_err(|_| stored_data())?;
    Ok(Some(SessionRecord {
        session_id: session_id.to_string(),
        created_at: head.created_at,
        app_version: head.app_version,
        engine_version: head.engine_version,
        rule_version: head.rule_version,
        inputs,
        rows_in,
        rows_out,
        stats: decode_json::<SessionStats>(&head.stats_json)?,
        coverage_gaps: decode_json(&head.coverage_gaps_json)?,
        warnings: decode_json(&head.warnings_json)?,
        status: parse_stored_status(&head.status)?,
        notes: head.notes,
    }))
}

fn read_session_rows(connection: &Connection, session_id: &str) -> Result<Vec<Row>, StoreError> {
    let mut statement = connection
        .prepare("SELECT row_json FROM session_rows WHERE session_id = ?1 ORDER BY position")
        .map_err(storage)?;
    let rows = statement
        .query_map(params![session_id], |row| row.get::<_, String>(0))
        .map_err(storage)?;
    let mut decoded = Vec::new();
    for text in rows {
        let text = text.map_err(storage)?;
        decoded.push(decode_json::<Row>(&text)?);
    }
    Ok(decoded)
}

fn read_edit_columns(row: &rusqlite::Row<'_>) -> rusqlite::Result<RowEdit> {
    Ok(RowEdit {
        edit_id: row.get(0)?,
        row_id: row.get(1)?,
        label: row.get(2)?,
        category: row.get(3)?,
        payee: row.get(4)?,
    })
}

fn read_edits(connection: &Connection) -> Result<Vec<RowEdit>, StoreError> {
    let mut statement = connection
        .prepare("SELECT edit_id, row_id, label, category, payee FROM edits ORDER BY seq")
        .map_err(storage)?;
    let rows = statement
        .query_map([], read_edit_columns)
        .map_err(storage)?;
    let mut edits = Vec::new();
    for edit in rows {
        edits.push(edit.map_err(storage)?);
    }
    Ok(edits)
}

fn session_exists(connection: &Connection, session_id: &str) -> Result<bool, StoreError> {
    let exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE session_id = ?1)",
            params![session_id],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(exists != 0)
}

fn row_exists(connection: &Connection, row_id: &str) -> Result<bool, StoreError> {
    let exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM session_rows WHERE row_id = ?1)",
            params![row_id],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(exists != 0)
}

/// SQLite-backed [`Store`] (D-015, D-029).
///
/// Holds one local connection; callers serialize access through `&mut self` / [`crate::service::Service`].
pub struct SqliteStore {
    connection: Connection,
}

impl SqliteStore {
    /// Open (creating/migrating if needed) a local SQLite database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let mut connection = Connection::open(path).map_err(storage)?;
        configure_and_migrate(&mut connection)?;
        Ok(Self { connection })
    }

    /// Open an ephemeral in-memory SQLite database (tests/scratch use; no persistence).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let mut connection = Connection::open_in_memory().map_err(storage)?;
        configure_and_migrate(&mut connection)?;
        Ok(Self { connection })
    }
}

impl fmt::Debug for SqliteStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SqliteStore")
            .field("connection", &"<open>")
            .finish()
    }
}

impl Store for SqliteStore {
    fn install_salt(&self) -> Result<Option<[u8; 32]>, StoreError> {
        let value: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![META_INSTALL_SALT],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        match value {
            None => Ok(None),
            Some(bytes) => {
                let salt: [u8; 32] = bytes.try_into().map_err(|_| stored_data())?;
                Ok(Some(salt))
            }
        }
    }

    fn set_install_salt(&mut self, salt: [u8; 32]) -> Result<(), StoreError> {
        self.connection
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![META_INSTALL_SALT, salt.as_slice()],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn create_session(&mut self, record: SessionRecord, rows: Vec<Row>) -> Result<(), StoreError> {
        let transaction = self.connection.transaction().map_err(storage)?;
        if session_exists(&transaction, &record.session_id)? {
            return Err(StoreError::SessionExists {
                session_id: record.session_id,
            });
        }
        if record.status != SessionStatus::Imported {
            return Err(StoreError::InvalidInitialStatus {
                status: record.status,
            });
        }
        let stats_json = encode_json(&record.stats)?;
        let coverage_gaps_json = encode_json(&record.coverage_gaps)?;
        let warnings_json = encode_json(&record.warnings)?;
        let rows_in = i64::try_from(record.rows_in).map_err(|_| stored_data())?;
        let rows_out = i64::try_from(record.rows_out).map_err(|_| stored_data())?;
        transaction
            .execute(
                "INSERT INTO sessions (
                    session_id, created_at, app_version, engine_version, rule_version,
                    rows_in, rows_out, stats_json, coverage_gaps_json, warnings_json,
                    status, notes
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    record.session_id,
                    record.created_at,
                    record.app_version,
                    record.engine_version,
                    record.rule_version,
                    rows_in,
                    rows_out,
                    stats_json,
                    coverage_gaps_json,
                    warnings_json,
                    record.status.as_str(),
                    record.notes,
                ],
            )
            .map_err(storage)?;
        for (position, input) in record.inputs.iter().enumerate() {
            let position = i64::try_from(position).map_err(|_| stored_data())?;
            transaction
                .execute(
                    "INSERT INTO session_inputs (session_id, id, label, adapter, sha256, position)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        record.session_id,
                        input.id,
                        input.label,
                        input.adapter,
                        input.sha256,
                        position,
                    ],
                )
                .map_err(storage)?;
        }
        for (position, row) in rows.iter().enumerate() {
            let position = i64::try_from(position).map_err(|_| stored_data())?;
            let row_json = encode_json(row)?;
            transaction
                .execute(
                    "INSERT INTO session_rows (session_id, row_id, position, row_json)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![record.session_id, row.id, position, row_json],
                )
                .map_err(storage)?;
        }
        transaction.commit().map_err(storage)?;
        Ok(())
    }

    fn session(&self, session_id: &str) -> Result<Option<SessionRecord>, StoreError> {
        read_session(&self.connection, session_id)
    }

    fn session_rows(&self, session_id: &str) -> Result<Option<Vec<Row>>, StoreError> {
        if !session_exists(&self.connection, session_id)? {
            return Ok(None);
        }
        let mut rows = read_session_rows(&self.connection, session_id)?;
        let edits = read_edits(&self.connection)?;
        apply_edits(&mut rows, &edits);
        Ok(Some(rows))
    }

    fn list_sessions(&self) -> Result<Vec<SessionRecord>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT session_id FROM sessions ORDER BY seq")
            .map_err(storage)?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage)?;
        let mut sessions = Vec::new();
        for id in ids {
            let id = id.map_err(storage)?;
            let session = read_session(&self.connection, &id)?.ok_or_else(stored_data)?;
            sessions.push(session);
        }
        Ok(sessions)
    }

    fn transition_session(
        &mut self,
        session_id: &str,
        to: SessionStatus,
    ) -> Result<SessionRecord, StoreError> {
        let transaction = self.connection.transaction().map_err(storage)?;
        let Some(head) = read_session_head(&transaction, session_id)? else {
            return Err(StoreError::SessionNotFound {
                session_id: session_id.to_string(),
            });
        };
        let from = parse_stored_status(&head.status)?;
        if from == to {
            let record = read_session(&transaction, session_id)?.ok_or_else(stored_data)?;
            transaction.commit().map_err(storage)?;
            return Ok(record);
        }
        if !allowed_transition(from, to) {
            return Err(StoreError::InvalidTransition {
                session_id: session_id.to_string(),
                from,
                to,
            });
        }
        transaction
            .execute(
                "UPDATE sessions SET status = ?1 WHERE session_id = ?2",
                params![to.as_str(), session_id],
            )
            .map_err(storage)?;
        if to == SessionStatus::Committed {
            transaction
                .execute(
                    "INSERT OR IGNORE INTO committed_order (session_id) VALUES (?1)",
                    params![session_id],
                )
                .map_err(storage)?;
        } else if from == SessionStatus::Committed {
            transaction
                .execute(
                    "DELETE FROM committed_order WHERE session_id = ?1",
                    params![session_id],
                )
                .map_err(storage)?;
        }
        let record = read_session(&transaction, session_id)?.ok_or_else(stored_data)?;
        transaction.commit().map_err(storage)?;
        Ok(record)
    }

    fn delete_session(&mut self, session_id: &str) -> Result<(), StoreError> {
        let transaction = self.connection.transaction().map_err(storage)?;
        if !session_exists(&transaction, session_id)? {
            return Err(StoreError::SessionNotFound {
                session_id: session_id.to_string(),
            });
        }
        transaction
            .execute(
                "DELETE FROM session_rows WHERE session_id = ?1",
                params![session_id],
            )
            .map_err(storage)?;
        transaction
            .execute(
                "DELETE FROM session_inputs WHERE session_id = ?1",
                params![session_id],
            )
            .map_err(storage)?;
        transaction
            .execute(
                "DELETE FROM committed_order WHERE session_id = ?1",
                params![session_id],
            )
            .map_err(storage)?;
        transaction
            .execute(
                "DELETE FROM sessions WHERE session_id = ?1",
                params![session_id],
            )
            .map_err(storage)?;
        transaction.commit().map_err(storage)?;
        Ok(())
    }

    fn committed_session_ids(&self) -> Result<Vec<String>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT committed_order.session_id
                 FROM committed_order
                 JOIN sessions ON sessions.session_id = committed_order.session_id
                 WHERE sessions.status = 'committed'
                 ORDER BY committed_order.seq",
            )
            .map_err(storage)?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage)?;
        let mut committed = Vec::new();
        for id in ids {
            committed.push(id.map_err(storage)?);
        }
        Ok(committed)
    }

    fn ledger_rows(&self) -> Result<Vec<Row>, StoreError> {
        let mut by_id: std::collections::BTreeMap<String, Row> = std::collections::BTreeMap::new();
        for session_id in self.committed_session_ids()? {
            for row in read_session_rows(&self.connection, &session_id)? {
                if row.disposition.is_surviving() {
                    by_id.insert(row.id.clone(), row);
                }
            }
        }
        let mut rows: Vec<Row> = by_id.into_values().collect();
        let edits = read_edits(&self.connection)?;
        apply_edits(&mut rows, &edits);
        rows.sort_by(|left, right| {
            left.date
                .cmp(&right.date)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(rows)
    }

    fn put_edit(&mut self, edit: RowEdit) -> Result<(), StoreError> {
        let duplicate: i64 = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM edits WHERE edit_id = ?1)",
                params![edit.edit_id],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if duplicate != 0 {
            return Err(StoreError::DuplicateEdit {
                edit_id: edit.edit_id,
            });
        }
        if edit.is_empty() {
            return Err(StoreError::EmptyEdit {
                edit_id: edit.edit_id,
            });
        }
        if !row_exists(&self.connection, &edit.row_id)? {
            return Err(StoreError::RowNotFound {
                row_id: edit.row_id,
            });
        }
        self.connection
            .execute(
                "INSERT INTO edits (edit_id, row_id, label, category, payee)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    edit.edit_id,
                    edit.row_id,
                    edit.label,
                    edit.category,
                    edit.payee
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn list_edits(&self) -> Result<Vec<RowEdit>, StoreError> {
        read_edits(&self.connection)
    }

    fn orphaned_edits(&self) -> Result<Vec<RowEdit>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT edit_id, row_id, label, category, payee
                 FROM edits
                 WHERE NOT EXISTS (
                     SELECT 1 FROM session_rows WHERE session_rows.row_id = edits.row_id
                 )
                 ORDER BY seq",
            )
            .map_err(storage)?;
        let rows = statement
            .query_map([], read_edit_columns)
            .map_err(storage)?;
        let mut edits = Vec::new();
        for edit in rows {
            edits.push(edit.map_err(storage)?);
        }
        Ok(edits)
    }

    fn put_account(&mut self, account: Account) -> Result<(), StoreError> {
        self.connection
            .execute(
                "INSERT INTO accounts (account_id, display_name, kind, institution, currency)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account_id) DO UPDATE SET
                    display_name = excluded.display_name,
                    kind = excluded.kind,
                    institution = excluded.institution,
                    currency = excluded.currency",
                params![
                    account.account_id,
                    account.display_name,
                    account.kind.as_str(),
                    account.institution,
                    account.currency,
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT account_id, display_name, kind, institution, currency
                 FROM accounts ORDER BY account_id",
            )
            .map_err(storage)?;
        let rows = statement
            .query_map([], |row| {
                let kind: String = row.get(2)?;
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    kind,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(storage)?;
        let mut accounts = Vec::new();
        for row in rows {
            let (account_id, display_name, kind, institution, currency) = row.map_err(storage)?;
            accounts.push(Account {
                account_id,
                display_name,
                kind: parse_stored_kind(&kind)?,
                institution,
                currency,
            });
        }
        Ok(accounts)
    }

    fn link_account_key(&mut self, account_id: &str, account_key: &str) -> Result<(), StoreError> {
        let transaction = self.connection.transaction().map_err(storage)?;
        let account_exists: i64 = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM accounts WHERE account_id = ?1)",
                params![account_id],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if account_exists == 0 {
            return Err(StoreError::AccountNotFound {
                account_id: account_id.to_string(),
            });
        }
        let existing: Option<String> = transaction
            .query_row(
                "SELECT account_id FROM account_keys WHERE account_key = ?1",
                params![account_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        if let Some(existing) = existing {
            if existing == account_id {
                transaction.commit().map_err(storage)?;
                return Ok(());
            }
            return Err(StoreError::AccountKeyConflict);
        }
        transaction
            .execute(
                "INSERT INTO account_keys (account_key, account_id) VALUES (?1, ?2)",
                params![account_key, account_id],
            )
            .map_err(storage)?;
        transaction.commit().map_err(storage)?;
        Ok(())
    }

    fn account_id_for_key(&self, account_key: &str) -> Result<Option<String>, StoreError> {
        self.connection
            .query_row(
                "SELECT account_id FROM account_keys WHERE account_key = ?1",
                params![account_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)
    }

    fn account_keys_for_id(&self, account_id: &str) -> Result<Vec<String>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT account_key FROM account_keys
                 WHERE account_id = ?1 ORDER BY account_key",
            )
            .map_err(storage)?;
        let rows = statement
            .query_map(params![account_id], |row| row.get::<_, String>(0))
            .map_err(storage)?;
        let mut keys = Vec::new();
        for key in rows {
            keys.push(key.map_err(storage)?);
        }
        Ok(keys)
    }

    fn put_rule(&mut self, rule: Rule) -> Result<(), StoreError> {
        let rule_json = encode_json(&rule)?;
        self.connection
            .execute(
                "INSERT INTO rules (rule_id, rule_json) VALUES (?1, ?2)
                 ON CONFLICT(rule_id) DO UPDATE SET rule_json = excluded.rule_json",
                params![rule.rule_id, rule_json],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn delete_rule(&mut self, rule_id: &str) -> Result<(), StoreError> {
        let deleted = self
            .connection
            .execute("DELETE FROM rules WHERE rule_id = ?1", params![rule_id])
            .map_err(storage)?;
        if deleted == 0 {
            return Err(StoreError::RuleNotFound {
                rule_id: rule_id.to_string(),
            });
        }
        Ok(())
    }

    fn list_rules(&self) -> Result<Vec<Rule>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT rule_json FROM rules ORDER BY seq")
            .map_err(storage)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage)?;
        let mut rules = Vec::new();
        for text in rows {
            let text = text.map_err(storage)?;
            rules.push(decode_json::<Rule>(&text)?);
        }
        Ok(rules)
    }
}
