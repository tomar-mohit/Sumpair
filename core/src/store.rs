//! Local session store abstraction and in-memory backend (`docs/DATA_MODEL.md` §3–§6, D-015).
//!
//! The engine stays pure: persistence is reached only through the object-safe [`Store`] trait.
//! [`MemoryStore`] is the Phase 1 reference backend used to validate session lifecycle, edits,
//! account-key linking, rules, and the committed-session ledger union (D-021). SQLite lands behind
//! the same trait in Phase 2; shell-facing projections live in [`crate::service`].
//!
//! Privacy rules that every backend must uphold:
//! - raw filenames/paths never enter stored records (D-023);
//! - `account_key` values are internal metadata: never part of exports, evidence detail, logs, or
//!   error messages (D-017). [`StoreError::AccountKeyConflict`] deliberately does not carry the key.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::coverage::CoverageGap;
use crate::enrich::Rule;
use crate::model::{CategorySource, Row};

/// Import-session lifecycle (`DATA_MODEL.md` §3.1, D-021).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Imported,
    Reviewed,
    Committed,
    Undone,
}

impl SessionStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "imported" => Some(Self::Imported),
            "reviewed" => Some(Self::Reviewed),
            "committed" => Some(Self::Committed),
            "undone" => Some(Self::Undone),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Imported => "imported",
            Self::Reviewed => "reviewed",
            Self::Committed => "committed",
            Self::Undone => "undone",
        }
    }
}

/// One stored input reference: opaque `input-N` id, optional sanitized label, adapter, hash.
///
/// Raw filenames/paths are never stored (D-023).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInput {
    pub id: String,
    pub label: Option<String>,
    pub adapter: String,
    pub sha256: String,
}

/// Per-session decision counts (`DATA_MODEL.md` §3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStats {
    /// Rows merged into a surviving target (`consumed` rows).
    pub merged: usize,
    /// Full reversal pairs (two dropped rows per pair).
    pub reversed_pairs: usize,
    /// Surviving rows marked `own_transfer`.
    pub own_transfers: usize,
    /// Surviving rows left `unmatched`.
    pub unmatched: usize,
    /// Session-level warning count (same as `SessionRecord::warnings.len()`).
    pub warnings: usize,
}

/// Import-session metadata (`DATA_MODEL.md` §3); rows live beside it in the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub session_id: String,
    pub created_at: String,
    pub app_version: String,
    pub engine_version: String,
    pub rule_version: String,
    pub inputs: Vec<SessionInput>,
    pub rows_in: usize,
    pub rows_out: usize,
    pub stats: SessionStats,
    /// Missing statement periods per opaque account identity (internal metadata).
    pub coverage_gaps: Vec<CoverageGap>,
    /// Session-level warnings (input/coverage); never names an `account_key`.
    #[serde(default)]
    pub warnings: Vec<String>,
    pub status: SessionStatus,
    #[serde(default)]
    pub notes: String,
}

/// User-facing account entity (`DATA_MODEL.md` §4); never holds account/card numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub account_id: String,
    pub display_name: String,
    pub kind: AccountKind,
    pub institution: String,
    pub currency: String,
}

/// Account kind (`DATA_MODEL.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    BankSavings,
    BankCurrent,
    CreditCard,
    Wallet,
    Cash,
}

impl AccountKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "bank_savings" => Some(Self::BankSavings),
            "bank_current" => Some(Self::BankCurrent),
            "credit_card" => Some(Self::CreditCard),
            "wallet" => Some(Self::Wallet),
            "cash" => Some(Self::Cash),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BankSavings => "bank_savings",
            Self::BankCurrent => "bank_current",
            Self::CreditCard => "credit_card",
            Self::Wallet => "wallet",
            Self::Cash => "cash",
        }
    }
}

/// Append-only user override for one row id (`DATA_MODEL.md` §6 `edits` + audit trail).
///
/// Edits are keyed by stable row id so re-runs/re-imports and cross-session dedupe keep them.
/// `None` fields leave the corresponding row field untouched; edits apply in insertion order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowEdit {
    pub edit_id: String,
    pub row_id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub payee: Option<String>,
}

impl RowEdit {
    pub(crate) fn is_empty(&self) -> bool {
        self.label.is_none() && self.category.is_none() && self.payee.is_none()
    }
}

/// Store contract failures. Messages never include an `account_key`, raw filename, or file path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    SessionExists {
        session_id: String,
    },
    SessionNotFound {
        session_id: String,
    },
    InvalidInitialStatus {
        status: SessionStatus,
    },
    InvalidTransition {
        session_id: String,
        from: SessionStatus,
        to: SessionStatus,
    },
    RowNotFound {
        row_id: String,
    },
    DuplicateEdit {
        edit_id: String,
    },
    EmptyEdit {
        edit_id: String,
    },
    AccountNotFound {
        account_id: String,
    },
    /// Raised when a key is already linked to another account; the key itself is not revealed.
    AccountKeyConflict,
    RuleNotFound {
        rule_id: String,
    },
    /// Backend I/O/storage failure; messages must not contain `account_key` values or raw
    /// filenames/paths.
    Storage {
        message: String,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SessionExists { session_id } => {
                write!(formatter, "session {session_id} already exists")
            }
            Self::SessionNotFound { session_id } => {
                write!(formatter, "session {session_id} was not found")
            }
            Self::InvalidInitialStatus { status } => write!(
                formatter,
                "new session must start in `imported` status, not `{}`",
                status.as_str()
            ),
            Self::InvalidTransition {
                session_id,
                from,
                to,
            } => write!(
                formatter,
                "session {session_id} cannot move from `{}` to `{}`",
                from.as_str(),
                to.as_str()
            ),
            Self::RowNotFound { row_id } => write!(formatter, "row {row_id} was not found"),
            Self::DuplicateEdit { edit_id } => write!(formatter, "edit {edit_id} already exists"),
            Self::EmptyEdit { edit_id } => {
                write!(formatter, "edit {edit_id} does not change any field")
            }
            Self::AccountNotFound { account_id } => {
                write!(formatter, "account {account_id} was not found")
            }
            Self::AccountKeyConflict => {
                formatter.write_str("account key is already linked to another account")
            }
            Self::RuleNotFound { rule_id } => write!(formatter, "rule {rule_id} was not found"),
            Self::Storage { message } => write!(formatter, "storage error: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Persistence boundary behind [`crate::service::Service`].
///
/// Read/write methods are fallible so a future SQLite backend can report I/O failures without
/// changing the contract. Every implementation must preserve:
/// - sessions start `imported`; only `committed` sessions feed [`Store::ledger_rows`];
/// - the ledger is the committed-session union in commit order, deduped by row `id` (later
///   committed row wins in place); edits are overlaid by row id (D-021);
/// - session deletion removes its rows/evidence but never silently drops edits (orphaned edits
///   are surfaced through [`Store::orphaned_edits`]);
/// - `account_key` never appears in errors, and raw filenames never enter the store.
pub trait Store: Send {
    /// Per-install salt for opaque account keys (D-017); sensitive, never logged/exported.
    fn install_salt(&self) -> Result<Option<[u8; 32]>, StoreError>;
    /// Persist the per-install salt (called once when absent).
    fn set_install_salt(&mut self, salt: [u8; 32]) -> Result<(), StoreError>;

    fn create_session(&mut self, record: SessionRecord, rows: Vec<Row>) -> Result<(), StoreError>;
    fn session(&self, session_id: &str) -> Result<Option<SessionRecord>, StoreError>;
    /// Stored rows (all dispositions) with recorded edits applied, or `None` if unknown.
    fn session_rows(&self, session_id: &str) -> Result<Option<Vec<Row>>, StoreError>;
    /// Sessions in creation/insertion order.
    fn list_sessions(&self) -> Result<Vec<SessionRecord>, StoreError>;
    fn transition_session(
        &mut self,
        session_id: &str,
        to: SessionStatus,
    ) -> Result<SessionRecord, StoreError>;
    fn delete_session(&mut self, session_id: &str) -> Result<(), StoreError>;

    /// Committed session ids in commit order (the ledger union order).
    fn committed_session_ids(&self) -> Result<Vec<String>, StoreError>;
    /// Committed ledger: surviving rows, deduped by id, edits applied, sorted by `(date, id)`.
    fn ledger_rows(&self) -> Result<Vec<Row>, StoreError>;

    fn put_edit(&mut self, edit: RowEdit) -> Result<(), StoreError>;
    fn list_edits(&self) -> Result<Vec<RowEdit>, StoreError>;
    /// Edits whose `row_id` no longer matches any stored row; surfaced, never discarded.
    fn orphaned_edits(&self) -> Result<Vec<RowEdit>, StoreError>;

    fn put_account(&mut self, account: Account) -> Result<(), StoreError>;
    fn list_accounts(&self) -> Result<Vec<Account>, StoreError>;
    fn link_account_key(&mut self, account_id: &str, account_key: &str) -> Result<(), StoreError>;
    fn account_id_for_key(&self, account_key: &str) -> Result<Option<String>, StoreError>;
    fn account_keys_for_id(&self, account_id: &str) -> Result<Vec<String>, StoreError>;

    fn put_rule(&mut self, rule: Rule) -> Result<(), StoreError>;
    fn delete_rule(&mut self, rule_id: &str) -> Result<(), StoreError>;
    fn list_rules(&self) -> Result<Vec<Rule>, StoreError>;
}

struct StoredSession {
    record: SessionRecord,
    rows: Vec<Row>,
}

/// In-memory reference [`Store`] (Phase 1). No I/O, no persistence across processes.
pub struct MemoryStore {
    salt: Option<[u8; 32]>,
    sessions: BTreeMap<String, StoredSession>,
    session_order: Vec<String>,
    committed_order: Vec<String>,
    edits: Vec<RowEdit>,
    accounts: BTreeMap<String, Account>,
    account_keys: BTreeMap<String, String>,
    rules: Vec<Rule>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            salt: None,
            sessions: BTreeMap::new(),
            session_order: Vec::new(),
            committed_order: Vec::new(),
            edits: Vec::new(),
            accounts: BTreeMap::new(),
            account_keys: BTreeMap::new(),
            rules: Vec::new(),
        }
    }

    /// Deterministic store seeded with an install salt (tests, reproducible fixtures).
    pub fn with_install_salt(salt: [u8; 32]) -> Self {
        let mut store = Self::new();
        store.salt = Some(salt);
        store
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for MemoryStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MemoryStore")
            .field("salt", &self.salt.map(|_| "<redacted>"))
            .field("sessions", &self.sessions.len())
            .field("committed", &self.committed_order.len())
            .field("edits", &self.edits.len())
            .field("accounts", &self.accounts.len())
            .field("rules", &self.rules.len())
            .finish()
    }
}

pub(crate) fn allowed_transition(from: SessionStatus, to: SessionStatus) -> bool {
    matches!(
        (from, to),
        (SessionStatus::Imported, SessionStatus::Reviewed)
            | (SessionStatus::Imported, SessionStatus::Undone)
            | (SessionStatus::Reviewed, SessionStatus::Committed)
            | (SessionStatus::Reviewed, SessionStatus::Undone)
            | (SessionStatus::Committed, SessionStatus::Undone)
            | (SessionStatus::Undone, SessionStatus::Reviewed)
    )
}

fn apply_single_edit(row: &mut Row, edit: &RowEdit) {
    if let Some(label) = &edit.label {
        row.label = label.clone();
        row.edited = true;
    }
    if let Some(category) = &edit.category {
        row.category = category.clone();
        row.category_source = CategorySource::User;
        row.edited = true;
    }
    if let Some(payee) = &edit.payee {
        row.payee = Some(payee.clone());
        row.edited = true;
    }
}

pub(crate) fn apply_edits(rows: &mut [Row], edits: &[RowEdit]) {
    if edits.is_empty() {
        return;
    }
    let mut by_row: BTreeMap<&str, Vec<&RowEdit>> = BTreeMap::new();
    for edit in edits {
        by_row.entry(edit.row_id.as_str()).or_default().push(edit);
    }
    for row in rows {
        if let Some(row_edits) = by_row.get(row.id.as_str()) {
            for edit in row_edits {
                apply_single_edit(row, edit);
            }
        }
    }
}

impl Store for MemoryStore {
    fn install_salt(&self) -> Result<Option<[u8; 32]>, StoreError> {
        Ok(self.salt)
    }

    fn set_install_salt(&mut self, salt: [u8; 32]) -> Result<(), StoreError> {
        self.salt = Some(salt);
        Ok(())
    }

    fn create_session(&mut self, record: SessionRecord, rows: Vec<Row>) -> Result<(), StoreError> {
        if self.sessions.contains_key(&record.session_id) {
            return Err(StoreError::SessionExists {
                session_id: record.session_id,
            });
        }
        if record.status != SessionStatus::Imported {
            return Err(StoreError::InvalidInitialStatus {
                status: record.status,
            });
        }
        let session_id = record.session_id.clone();
        self.sessions
            .insert(session_id.clone(), StoredSession { record, rows });
        self.session_order.push(session_id);
        Ok(())
    }

    fn session(&self, session_id: &str) -> Result<Option<SessionRecord>, StoreError> {
        Ok(self
            .sessions
            .get(session_id)
            .map(|stored| stored.record.clone()))
    }

    fn session_rows(&self, session_id: &str) -> Result<Option<Vec<Row>>, StoreError> {
        let Some(stored) = self.sessions.get(session_id) else {
            return Ok(None);
        };
        let mut rows = stored.rows.clone();
        apply_edits(&mut rows, &self.edits);
        Ok(Some(rows))
    }

    fn list_sessions(&self) -> Result<Vec<SessionRecord>, StoreError> {
        Ok(self
            .session_order
            .iter()
            .filter_map(|session_id| self.sessions.get(session_id))
            .map(|stored| stored.record.clone())
            .collect())
    }

    fn transition_session(
        &mut self,
        session_id: &str,
        to: SessionStatus,
    ) -> Result<SessionRecord, StoreError> {
        let stored =
            self.sessions
                .get_mut(session_id)
                .ok_or_else(|| StoreError::SessionNotFound {
                    session_id: session_id.to_string(),
                })?;
        let from = stored.record.status;
        if from == to {
            return Ok(stored.record.clone());
        }
        if !allowed_transition(from, to) {
            return Err(StoreError::InvalidTransition {
                session_id: session_id.to_string(),
                from,
                to,
            });
        }
        stored.record.status = to;
        if to == SessionStatus::Committed && !self.committed_order.iter().any(|id| id == session_id)
        {
            self.committed_order.push(session_id.to_string());
        }
        if from == SessionStatus::Committed && to != SessionStatus::Committed {
            self.committed_order.retain(|id| id != session_id);
        }
        Ok(stored.record.clone())
    }

    fn delete_session(&mut self, session_id: &str) -> Result<(), StoreError> {
        if self.sessions.remove(session_id).is_none() {
            return Err(StoreError::SessionNotFound {
                session_id: session_id.to_string(),
            });
        }
        self.session_order.retain(|id| id != session_id);
        self.committed_order.retain(|id| id != session_id);
        Ok(())
    }

    fn committed_session_ids(&self) -> Result<Vec<String>, StoreError> {
        Ok(self.committed_order.clone())
    }

    fn ledger_rows(&self) -> Result<Vec<Row>, StoreError> {
        let mut by_id: BTreeMap<String, Row> = BTreeMap::new();
        for session_id in &self.committed_order {
            let Some(stored) = self.sessions.get(session_id) else {
                continue;
            };
            if stored.record.status != SessionStatus::Committed {
                continue;
            }
            for row in &stored.rows {
                if row.disposition.is_surviving() {
                    by_id.insert(row.id.clone(), row.clone());
                }
            }
        }
        let mut rows: Vec<Row> = by_id.into_values().collect();
        apply_edits(&mut rows, &self.edits);
        rows.sort_by(|left, right| {
            left.date
                .cmp(&right.date)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(rows)
    }

    fn put_edit(&mut self, edit: RowEdit) -> Result<(), StoreError> {
        if self
            .edits
            .iter()
            .any(|existing| existing.edit_id == edit.edit_id)
        {
            return Err(StoreError::DuplicateEdit {
                edit_id: edit.edit_id,
            });
        }
        if edit.is_empty() {
            return Err(StoreError::EmptyEdit {
                edit_id: edit.edit_id,
            });
        }
        let row_exists = self
            .sessions
            .values()
            .any(|stored| stored.rows.iter().any(|row| row.id == edit.row_id));
        if !row_exists {
            return Err(StoreError::RowNotFound {
                row_id: edit.row_id,
            });
        }
        self.edits.push(edit);
        Ok(())
    }

    fn list_edits(&self) -> Result<Vec<RowEdit>, StoreError> {
        Ok(self.edits.clone())
    }

    fn orphaned_edits(&self) -> Result<Vec<RowEdit>, StoreError> {
        let known_rows: BTreeSet<&str> = self
            .sessions
            .values()
            .flat_map(|stored| stored.rows.iter().map(|row| row.id.as_str()))
            .collect();
        Ok(self
            .edits
            .iter()
            .filter(|edit| !known_rows.contains(edit.row_id.as_str()))
            .cloned()
            .collect())
    }

    fn put_account(&mut self, account: Account) -> Result<(), StoreError> {
        self.accounts.insert(account.account_id.clone(), account);
        Ok(())
    }

    fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        Ok(self.accounts.values().cloned().collect())
    }

    fn link_account_key(&mut self, account_id: &str, account_key: &str) -> Result<(), StoreError> {
        if !self.accounts.contains_key(account_id) {
            return Err(StoreError::AccountNotFound {
                account_id: account_id.to_string(),
            });
        }
        if let Some(existing) = self.account_keys.get(account_key) {
            if existing == account_id {
                return Ok(());
            }
            return Err(StoreError::AccountKeyConflict);
        }
        self.account_keys
            .insert(account_key.to_string(), account_id.to_string());
        Ok(())
    }

    fn account_id_for_key(&self, account_key: &str) -> Result<Option<String>, StoreError> {
        Ok(self.account_keys.get(account_key).cloned())
    }

    fn account_keys_for_id(&self, account_id: &str) -> Result<Vec<String>, StoreError> {
        Ok(self
            .account_keys
            .iter()
            .filter(|(_, linked)| linked.as_str() == account_id)
            .map(|(key, _)| key.clone())
            .collect())
    }

    fn put_rule(&mut self, rule: Rule) -> Result<(), StoreError> {
        match self
            .rules
            .iter_mut()
            .find(|existing| existing.rule_id == rule.rule_id)
        {
            Some(existing) => *existing = rule,
            None => self.rules.push(rule),
        }
        Ok(())
    }

    fn delete_rule(&mut self, rule_id: &str) -> Result<(), StoreError> {
        let Some(position) = self.rules.iter().position(|rule| rule.rule_id == rule_id) else {
            return Err(StoreError::RuleNotFound {
                rule_id: rule_id.to_string(),
            });
        };
        self.rules.remove(position);
        Ok(())
    }

    fn list_rules(&self) -> Result<Vec<Rule>, StoreError> {
        Ok(self.rules.clone())
    }
}
