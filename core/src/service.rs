//! Session-store orchestration behind every shell (`docs/DATA_MODEL.md`, D-015, D-021).
//!
//! [`Service`] joins the pure engine ([`crate::pipeline::run_pipeline`]) to a [`Store`] and owns
//! the privacy boundary: rows returned to shells/FFI are redacted, coverage gaps are keyed by
//! opaque account links (never `account_key`), and stored input labels are caller-sanitized only
//! (never derived from paths, D-023).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::account::AccountKeyDeriver;
use crate::adapter::FileFormat;
use crate::coverage::CoverageGap;
use crate::enrich::Rule;
use crate::export::{
    ExportError, ExportOptions, ProvenanceLevel, export_csv_with, export_json_with,
};
use crate::model::{EvidenceKind, Row};
use crate::pipeline::{
    PipelineError, PipelineInput, PipelineOptions, PipelineOutput, run_pipeline,
};
use crate::reconcile::{ReconcileConfig, ReconcileOutput};
use crate::store::{
    Account, MemoryStore, RowEdit, SessionInput, SessionRecord, SessionStats, SessionStatus, Store,
    StoreError,
};
use crate::targets::{TargetError, TargetFormat, TargetOptions, export_target_with};
use crate::{ENGINE_VERSION, RULE_VERSION};

/// One statement input for [`Service::import`]. Transient bytes/password never enter the store.
#[derive(Clone, Deserialize)]
pub struct ImportFile {
    pub format: FileFormat,
    pub bytes: Vec<u8>,
    /// Transient statement password; never stored, logged, or returned.
    #[serde(default)]
    pub password: Option<String>,
    /// Caller-supplied sanitized label; never auto-filled from the file path (D-023).
    #[serde(default)]
    pub source_file_label: Option<String>,
    /// User-visible, non-sensitive account label.
    pub account_label: String,
}

impl fmt::Debug for ImportFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImportFile")
            .field("format", &self.format)
            .field("bytes_len", &self.bytes.len())
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("source_file_label", &self.source_file_label)
            .field("account_label", &self.account_label)
            .finish()
    }
}

/// Request to run one import session and persist it as `imported`.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportRequest {
    pub session_id: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub notes: String,
    pub inputs: Vec<ImportFile>,
    #[serde(default)]
    pub reconcile: ReconcileConfig,
}

/// Canonical ledger export formats exposed by [`Service::export_ledger`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerExportFormat {
    Json,
    Csv,
    Hledger,
    Firefly,
    Actual,
}

impl LedgerExportFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "json" => Some(Self::Json),
            "csv" => Some(Self::Csv),
            "hledger" => Some(Self::Hledger),
            "firefly" => Some(Self::Firefly),
            "actual" => Some(Self::Actual),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Csv => "csv",
            Self::Hledger => "hledger",
            Self::Firefly => "firefly",
            Self::Actual => "actual",
        }
    }
}

/// Request to render the committed-session ledger union.
#[derive(Debug, Clone, Deserialize)]
pub struct ExportLedgerRequest {
    pub format: LedgerExportFormat,
    #[serde(default)]
    pub provenance: ProvenanceLevel,
    #[serde(default)]
    pub target_options: TargetOptions,
}

/// Privacy-safe coverage gap: the opaque `account_key` is replaced by its linked account id (if
/// any) plus a display label resolved from stored accounts or the session's rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageGapView {
    pub account_id: Option<String>,
    pub account_label: String,
    /// Inclusive month ranges as `YYYY-MM-01/YYYY-MM-DD`.
    pub missing: Vec<String>,
}

/// Stored-session metadata safe to return to shells/FFI. Mirrors [`SessionRecord`] without
/// exposing `account_key` values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub session_id: String,
    pub created_at: String,
    pub app_version: String,
    pub engine_version: String,
    pub rule_version: String,
    pub inputs: Vec<SessionInput>,
    pub rows_in: usize,
    pub rows_out: usize,
    pub stats: SessionStats,
    pub coverage_gaps: Vec<CoverageGapView>,
    pub warnings: Vec<String>,
    pub status: SessionStatus,
    pub notes: String,
}

/// Stored session with redacted rows (all dispositions, edits applied).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionView {
    pub session: SessionSummary,
    pub rows: Vec<Row>,
}

/// Service-level failures. Messages never carry `account_key` values or raw filenames.
#[derive(Debug)]
pub enum ServiceError {
    NoInputs,
    Store(StoreError),
    Pipeline(PipelineError),
    Export(ExportError),
    Target(TargetError),
    Salt(getrandom::Error),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInputs => formatter.write_str("import requires at least one input"),
            Self::Store(error) => error.fmt(formatter),
            Self::Pipeline(error) => error.fmt(formatter),
            Self::Export(error) => error.fmt(formatter),
            Self::Target(error) => error.fmt(formatter),
            Self::Salt(error) => write!(formatter, "OS random source unavailable: {error}"),
        }
    }
}

impl std::error::Error for ServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::Pipeline(error) => Some(error),
            Self::Export(error) => Some(error),
            Self::Target(error) => Some(error),
            Self::Salt(_) => None,
            Self::NoInputs => None,
        }
    }
}

impl From<StoreError> for ServiceError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<PipelineError> for ServiceError {
    fn from(error: PipelineError) -> Self {
        Self::Pipeline(error)
    }
}

impl From<ExportError> for ServiceError {
    fn from(error: ExportError) -> Self {
        Self::Export(error)
    }
}

impl From<TargetError> for ServiceError {
    fn from(error: TargetError) -> Self {
        Self::Target(error)
    }
}

impl From<getrandom::Error> for ServiceError {
    fn from(error: getrandom::Error) -> Self {
        Self::Salt(error)
    }
}

/// Engine/store coordinator shared by shells.
pub struct Service {
    store: Box<dyn Store>,
    account_keys: AccountKeyDeriver,
}

impl Service {
    /// Wrap a store, generating and persisting a per-install salt when one is absent (D-017).
    pub fn new(mut store: Box<dyn Store>) -> Result<Self, ServiceError> {
        let salt = match store.install_salt()? {
            Some(salt) => salt,
            None => {
                let salt = AccountKeyDeriver::generate_salt()?;
                store.set_install_salt(salt)?;
                salt
            }
        };
        Ok(Self {
            store,
            account_keys: AccountKeyDeriver::new(salt),
        })
    }

    /// Service over a fresh in-memory store (no persistence across processes).
    pub fn memory() -> Result<Self, ServiceError> {
        Self::new(Box::new(MemoryStore::new()))
    }

    /// Run the pipeline for one request and persist the session in `imported` status.
    ///
    /// All rows (surviving, merged, dropped) are stored with evidence; session-level stats match
    /// `DATA_MODEL.md` §3 (`merged` = consumed rows, `own_transfers`/`unmatched` = surviving rows
    /// by disposition, `reversed_pairs` = reversal-evidence dropped rows / 2).
    pub fn import(&mut self, request: ImportRequest) -> Result<SessionView, ServiceError> {
        if request.inputs.is_empty() {
            return Err(ServiceError::NoInputs);
        }
        let session_id = request.session_id.clone();
        if self.store.session(&session_id)?.is_some() {
            return Err(StoreError::SessionExists {
                session_id: session_id.clone(),
            }
            .into());
        }
        let rules = self.store.list_rules()?;
        let engine_version = request.reconcile.engine_version.clone();
        let rule_version = request.reconcile.rule_version.clone();
        let options = PipelineOptions {
            session_id: session_id.clone(),
            account_keys: self.account_keys.clone(),
            reconcile: request.reconcile.clone(),
            rules,
        };
        let output = {
            let pipeline_inputs: Vec<PipelineInput<'_>> = request
                .inputs
                .iter()
                .map(|file| PipelineInput {
                    format: file.format,
                    bytes: &file.bytes,
                    password: file.password.as_deref(),
                    source_file_label: file.source_file_label.clone(),
                    account_label: file.account_label.clone(),
                })
                .collect();
            run_pipeline(&pipeline_inputs, &options)?
        };

        let PipelineOutput {
            reconciliation,
            source_file_hashes,
            inputs: input_summaries,
            coverage_gaps,
            warnings,
        } = output;
        let stats = stats_for(&reconciliation, warnings.len());
        let rows_in = reconciliation.rows_in();
        let rows_out = reconciliation.surviving();
        let session_inputs: Vec<SessionInput> = input_summaries
            .into_iter()
            .enumerate()
            .map(|(index, summary)| SessionInput {
                label: request
                    .inputs
                    .get(index)
                    .and_then(|file| file.source_file_label.clone()),
                sha256: source_file_hashes
                    .get(&summary.source_file_id)
                    .cloned()
                    .unwrap_or_default(),
                id: summary.source_file_id,
                adapter: summary.adapter,
            })
            .collect();
        let ReconcileOutput {
            rows: mut all_rows,
            consumed,
            dropped,
        } = reconciliation;
        all_rows.extend(consumed);
        all_rows.extend(dropped);
        let record = SessionRecord {
            session_id: session_id.clone(),
            created_at: request.created_at,
            app_version: request.app_version,
            engine_version,
            rule_version,
            inputs: session_inputs,
            rows_in,
            rows_out,
            stats,
            coverage_gaps,
            warnings,
            status: SessionStatus::Imported,
            notes: request.notes,
        };
        self.store.create_session(record, all_rows)?;
        self.get_session(&session_id)
    }

    /// Stored session and rows with edits applied, `account_key` redacted.
    pub fn get_session(&self, session_id: &str) -> Result<SessionView, ServiceError> {
        let record =
            self.store
                .session(session_id)?
                .ok_or_else(|| StoreError::SessionNotFound {
                    session_id: session_id.to_string(),
                })?;
        let rows = self.store.session_rows(session_id)?.unwrap_or_default();
        let summary = self.build_summary(&record, &rows)?;
        Ok(SessionView {
            session: summary,
            rows: redact_rows(&rows),
        })
    }

    /// Session summaries in creation order (no rows).
    pub fn list_sessions(&self) -> Result<Vec<SessionSummary>, ServiceError> {
        let records = self.store.list_sessions()?;
        let mut summaries = Vec::with_capacity(records.len());
        for record in &records {
            let rows = self
                .store
                .session_rows(&record.session_id)?
                .unwrap_or_default();
            summaries.push(self.build_summary(record, &rows)?);
        }
        Ok(summaries)
    }

    /// Move a session through the `imported → reviewed → committed` lifecycle (`D-021`).
    pub fn set_session_status(
        &mut self,
        session_id: &str,
        status: SessionStatus,
    ) -> Result<SessionSummary, ServiceError> {
        let record = self.store.transition_session(session_id, status)?;
        let rows = self.store.session_rows(session_id)?.unwrap_or_default();
        self.build_summary(&record, &rows)
    }

    /// Delete a session's record/rows; edits remain in the store and become orphaned if unmatched.
    pub fn delete_session(&mut self, session_id: &str) -> Result<(), ServiceError> {
        self.store.delete_session(session_id)?;
        Ok(())
    }

    /// Append a user override for a stable row id (`edits` table, `DATA_MODEL.md` §6).
    pub fn apply_edit(&mut self, edit: RowEdit) -> Result<(), ServiceError> {
        self.store.put_edit(edit)?;
        Ok(())
    }

    pub fn list_edits(&self) -> Result<Vec<RowEdit>, ServiceError> {
        Ok(self.store.list_edits()?)
    }

    pub fn orphaned_edits(&self) -> Result<Vec<RowEdit>, ServiceError> {
        Ok(self.store.orphaned_edits()?)
    }

    /// Committed-session ledger union, deduped by row id with edits overlaid, redacted.
    pub fn ledger_rows(&self) -> Result<Vec<Row>, ServiceError> {
        let rows = self.store.ledger_rows()?;
        Ok(redact_rows(&rows))
    }

    pub fn put_account(&mut self, account: Account) -> Result<(), ServiceError> {
        self.store.put_account(account)?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>, ServiceError> {
        Ok(self.store.list_accounts()?)
    }

    /// Link an internal account key to a user-facing account (trusted host API; `account_key`
    /// must not be exposed through UI/logs/FFI until the confirmation flow is designed).
    pub fn link_account_key(
        &mut self,
        account_id: &str,
        account_key: &str,
    ) -> Result<(), ServiceError> {
        self.store.link_account_key(account_id, account_key)?;
        Ok(())
    }

    pub fn put_rule(&mut self, rule: Rule) -> Result<(), ServiceError> {
        self.store.put_rule(rule)?;
        Ok(())
    }

    pub fn delete_rule(&mut self, rule_id: &str) -> Result<(), ServiceError> {
        self.store.delete_rule(rule_id)?;
        Ok(())
    }

    pub fn list_rules(&self) -> Result<Vec<Rule>, ServiceError> {
        Ok(self.store.list_rules()?)
    }

    /// Export the committed-session ledger union in canonical JSON/CSV or a target format.
    ///
    /// Per-session input hashes are supplied via `ExportOptions::source_file_hashes_by_session`
    /// so `input-N` ids from different sessions never collide. Top-level engine/rule versions
    /// come from the most recently committed session, falling back to current core constants.
    pub fn export_ledger(&self, request: ExportLedgerRequest) -> Result<String, ServiceError> {
        let committed_ids = self.store.committed_session_ids()?;
        let mut source_file_hashes_by_session: BTreeMap<String, BTreeMap<String, String>> =
            BTreeMap::new();
        let mut engine_version = ENGINE_VERSION.to_string();
        let mut rule_version = RULE_VERSION.to_string();
        for session_id in &committed_ids {
            let Some(record) = self.store.session(session_id)? else {
                continue;
            };
            let hashes: BTreeMap<String, String> = record
                .inputs
                .iter()
                .map(|input| (input.id.clone(), input.sha256.clone()))
                .collect();
            source_file_hashes_by_session.insert(session_id.clone(), hashes);
            engine_version = record.engine_version;
            rule_version = record.rule_version;
        }
        let rows = redact_rows(&self.store.ledger_rows()?);
        let options = ExportOptions {
            provenance: request.provenance,
            engine_version,
            rule_version,
            source_file_hashes: BTreeMap::new(),
            source_file_hashes_by_session,
        };
        match request.format {
            LedgerExportFormat::Json => Ok(export_json_with(&rows, &options)?),
            LedgerExportFormat::Csv => Ok(export_csv_with(&rows, &options)?),
            LedgerExportFormat::Hledger => Ok(export_target_with(
                TargetFormat::Hledger,
                &rows,
                &request.target_options,
            )?),
            LedgerExportFormat::Firefly => Ok(export_target_with(
                TargetFormat::Firefly,
                &rows,
                &request.target_options,
            )?),
            LedgerExportFormat::Actual => Ok(export_target_with(
                TargetFormat::Actual,
                &rows,
                &request.target_options,
            )?),
        }
    }

    fn build_summary(
        &self,
        record: &SessionRecord,
        rows: &[Row],
    ) -> Result<SessionSummary, ServiceError> {
        let accounts: BTreeMap<String, String> = self
            .store
            .list_accounts()?
            .into_iter()
            .map(|account| (account.account_id, account.display_name))
            .collect();
        let row_labels: BTreeMap<&str, &str> = rows
            .iter()
            .filter_map(|row| {
                row.account_key
                    .as_deref()
                    .map(|key| (key, row.account_label.as_str()))
            })
            .collect();
        let mut coverage_gaps = Vec::with_capacity(record.coverage_gaps.len());
        for gap in &record.coverage_gaps {
            coverage_gaps.push(self.gap_view(gap, &accounts, &row_labels)?);
        }
        Ok(SessionSummary {
            session_id: record.session_id.clone(),
            created_at: record.created_at.clone(),
            app_version: record.app_version.clone(),
            engine_version: record.engine_version.clone(),
            rule_version: record.rule_version.clone(),
            inputs: record.inputs.clone(),
            rows_in: record.rows_in,
            rows_out: record.rows_out,
            stats: record.stats.clone(),
            coverage_gaps,
            warnings: record.warnings.clone(),
            status: record.status,
            notes: record.notes.clone(),
        })
    }

    fn gap_view(
        &self,
        gap: &CoverageGap,
        accounts: &BTreeMap<String, String>,
        row_labels: &BTreeMap<&str, &str>,
    ) -> Result<CoverageGapView, ServiceError> {
        let account_id = self.store.account_id_for_key(&gap.account_key)?;
        let account_label = account_id
            .as_deref()
            .and_then(|id| accounts.get(id).cloned())
            .or_else(|| {
                row_labels
                    .get(gap.account_key.as_str())
                    .map(|label| (*label).to_string())
            })
            .unwrap_or_else(|| "unknown account".to_string());
        Ok(CoverageGapView {
            account_id,
            account_label,
            missing: gap.missing.clone(),
        })
    }
}

fn stats_for(reconciliation: &ReconcileOutput, warnings: usize) -> SessionStats {
    let reversed_rows = reconciliation
        .dropped
        .iter()
        .filter(|row| {
            row.evidence
                .iter()
                .any(|evidence| evidence.kind == EvidenceKind::Reversal)
        })
        .count();
    SessionStats {
        merged: reconciliation.consumed.len(),
        reversed_pairs: reversed_rows / 2,
        own_transfers: reconciliation
            .rows
            .iter()
            .filter(|row| row.disposition == crate::model::Disposition::OwnTransfer)
            .count(),
        unmatched: reconciliation
            .rows
            .iter()
            .filter(|row| row.disposition == crate::model::Disposition::Unmatched)
            .count(),
        warnings,
    }
}

fn redact_rows(rows: &[Row]) -> Vec<Row> {
    let mut redacted = rows.to_vec();
    for row in &mut redacted {
        row.account_key = None;
    }
    redacted
}
