//! Canonical ledger export (`docs/EXPORT.md`).
//!
//! Exports project surviving rows only, in deterministic `(date, id)` order. JSON defaults to
//! full provenance (minus sensitive fields); CSV is the lossy spreadsheet projection with
//! evidence reduced to kinds, rule codes, and related row ids.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::model::{
    CategorySource, Confidence, Disposition, Evidence, EvidenceKind, EvidenceRule, Minor, Row,
    SourceKind, SourceStatus, TypedRef,
};
use crate::{ENGINE_VERSION, RULE_VERSION};

/// Detail level for canonical JSON exports (`EXPORT.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceLevel {
    /// Minimum ledger fields plus evidence kind, rule, confidence, and related row ids.
    Ids,
    /// Minimum fields plus typed refs, evidence detail/versions, and file provenance.
    #[default]
    Full,
}

/// Export context and provenance choices. Defaults match the current engine/rule versions and
/// full JSON provenance; callers with stored sessions should supply their recorded versions and
/// input hash map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    pub provenance: ProvenanceLevel,
    pub engine_version: String,
    pub rule_version: String,
    pub source_file_hashes: BTreeMap<String, String>,
    /// Per-session input hashes keyed by `session_id` then `source_file_id`. A cross-session
    /// ledger union can contain `input-N` ids from several sessions; this map disambiguates them
    /// and takes precedence over `source_file_hashes` for matching sessions.
    pub source_file_hashes_by_session: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            provenance: ProvenanceLevel::Full,
            engine_version: ENGINE_VERSION.to_string(),
            rule_version: RULE_VERSION.to_string(),
            source_file_hashes: BTreeMap::new(),
            source_file_hashes_by_session: BTreeMap::new(),
        }
    }
}

#[derive(Debug)]
pub enum ExportError {
    Json(serde_json::Error),
    Csv(csv::Error),
    Io(std::io::Error),
    Encoding,
}

impl fmt::Display for ExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "JSON export failed: {error}"),
            Self::Csv(error) => write!(formatter, "CSV export failed: {error}"),
            Self::Io(error) => write!(formatter, "CSV export I/O failed: {error}"),
            Self::Encoding => formatter.write_str("CSV export was not valid UTF-8"),
        }
    }
}

impl std::error::Error for ExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Csv(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Encoding => None,
        }
    }
}

impl From<serde_json::Error> for ExportError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<csv::Error> for ExportError {
    fn from(error: csv::Error) -> Self {
        Self::Csv(error)
    }
}

impl From<std::io::Error> for ExportError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Export surviving rows as canonical pretty-printed JSON with default options.
pub fn export_json(rows: &[Row]) -> Result<String, ExportError> {
    export_json_with(rows, &ExportOptions::default())
}

/// Export surviving rows as canonical pretty-printed JSON.
pub fn export_json_with(rows: &[Row], options: &ExportOptions) -> Result<String, ExportError> {
    let rows = exportable_rows(rows);
    match options.provenance {
        ProvenanceLevel::Ids => {
            let projected: Vec<IdsJsonRow<'_, '_>> = rows
                .into_iter()
                .map(|row| ids_json_row(row, options))
                .collect();
            Ok(serde_json::to_string_pretty(&projected)?)
        }
        ProvenanceLevel::Full => {
            let projected: Vec<FullJsonRow<'_, '_>> = rows
                .into_iter()
                .map(|row| full_json_row(row, options))
                .collect();
            Ok(serde_json::to_string_pretty(&projected)?)
        }
    }
}

/// Export surviving rows as canonical LF-terminated CSV with default options.
pub fn export_csv(rows: &[Row]) -> Result<String, ExportError> {
    export_csv_with(rows, &ExportOptions::default())
}

/// Export surviving rows as canonical LF-terminated CSV (lossy provenance projection).
pub fn export_csv_with(rows: &[Row], options: &ExportOptions) -> Result<String, ExportError> {
    let rows = exportable_rows(rows);
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        .terminator(csv::Terminator::Any(b'\n'))
        .from_writer(Vec::new());
    writer.write_record(CSV_HEADERS)?;
    for row in rows {
        let evidence_kinds = row
            .evidence
            .iter()
            .map(|record| record.kind.as_str())
            .collect::<Vec<_>>()
            .join(";");
        let evidence_rules = row
            .evidence
            .iter()
            .map(|record| record.rule.as_str())
            .collect::<Vec<_>>()
            .join(";");
        let evidence_related_ids = row
            .evidence
            .iter()
            .map(|record| record.related_ids.join("|"))
            .collect::<Vec<_>>()
            .join(";");
        writer.serialize(CsvRow {
            id: &row.id,
            schema_version: row.schema_version,
            session_id: &row.session_id,
            date: &row.date,
            amount_minor: row.amount_minor,
            sign_inferred: row.sign_inferred,
            currency: &row.currency,
            description: &row.description,
            payee: row.payee.as_deref().unwrap_or(""),
            label: &row.label,
            category: &row.category,
            category_source: row.category_source,
            source: &row.source,
            source_kind: row.source_kind,
            account_id: row.account_id.as_deref().unwrap_or(""),
            account_label: &row.account_label,
            disposition: row.disposition,
            warnings: row.warnings.join(" | "),
            adapter: &row.adapter,
            engine_version: &options.engine_version,
            rule_version: &options.rule_version,
            evidence_kinds,
            evidence_rules,
            evidence_related_ids,
        })?;
    }
    writer.flush()?;
    let bytes = writer
        .into_inner()
        .map_err(|error| ExportError::Io(error.into_error()))?;
    String::from_utf8(bytes).map_err(|_| ExportError::Encoding)
}

pub(crate) fn exportable_rows(rows: &[Row]) -> Vec<&Row> {
    let mut selected: Vec<&Row> = rows
        .iter()
        .filter(|row| row.disposition.is_surviving())
        .collect();
    selected.sort_by(|left, right| {
        left.date
            .cmp(&right.date)
            .then_with(|| left.id.cmp(&right.id))
    });
    selected
}

fn ids_json_row<'a, 'b>(row: &'a Row, options: &'b ExportOptions) -> IdsJsonRow<'a, 'b> {
    IdsJsonRow {
        id: &row.id,
        schema_version: row.schema_version,
        session_id: &row.session_id,
        date: &row.date,
        amount_minor: row.amount_minor,
        sign_inferred: row.sign_inferred,
        currency: &row.currency,
        description: &row.description,
        payee: row.payee.as_deref(),
        label: &row.label,
        category: &row.category,
        category_source: row.category_source,
        source: &row.source,
        source_kind: row.source_kind,
        account_id: row.account_id.as_deref(),
        account_label: &row.account_label,
        disposition: row.disposition,
        warnings: &row.warnings,
        evidence: row
            .evidence
            .iter()
            .map(|record| IdsJsonEvidence {
                kind: record.kind,
                rule: record.rule,
                related_ids: &record.related_ids,
                confidence: record.confidence,
            })
            .collect(),
        adapter: &row.adapter,
        engine_version: &options.engine_version,
        rule_version: &options.rule_version,
    }
}

fn input_hash<'a>(row: &Row, options: &'a ExportOptions) -> Option<&'a str> {
    options
        .source_file_hashes_by_session
        .get(&row.session_id)
        .and_then(|hashes| hashes.get(&row.source_file_id))
        .or_else(|| options.source_file_hashes.get(&row.source_file_id))
        .map(String::as_str)
}

fn full_json_row<'a, 'b>(row: &'a Row, options: &'b ExportOptions) -> FullJsonRow<'a, 'b> {
    FullJsonRow {
        source_file_sha256: input_hash(row, options),
        id: &row.id,
        schema_version: row.schema_version,
        session_id: &row.session_id,
        date: &row.date,
        amount_minor: row.amount_minor,
        sign_inferred: row.sign_inferred,
        currency: &row.currency,
        description: &row.description,
        payee: row.payee.as_deref(),
        refs: &row.refs,
        source: &row.source,
        source_kind: row.source_kind,
        source_file_id: &row.source_file_id,
        source_file_label: row.source_file_label.as_deref(),
        adapter: &row.adapter,
        account_id: row.account_id.as_deref(),
        account_label: &row.account_label,
        balance_after_minor: row.balance_after_minor,
        source_status: row.source_status,
        disposition: row.disposition,
        evidence: &row.evidence,
        warnings: &row.warnings,
        label: &row.label,
        category: &row.category,
        category_source: row.category_source,
        merchant_hint: row.merchant_hint.as_deref(),
        hint_source: row.hint_source.as_deref(),
        edited: row.edited,
        engine_version: &options.engine_version,
        rule_version: &options.rule_version,
    }
}

#[derive(Serialize)]
struct IdsJsonRow<'a, 'b> {
    id: &'a str,
    schema_version: u32,
    session_id: &'a str,
    date: &'a str,
    amount_minor: Minor,
    sign_inferred: bool,
    currency: &'a str,
    description: &'a str,
    payee: Option<&'a str>,
    label: &'a str,
    category: &'a str,
    category_source: CategorySource,
    source: &'a str,
    source_kind: SourceKind,
    account_id: Option<&'a str>,
    account_label: &'a str,
    disposition: Disposition,
    warnings: &'a [String],
    evidence: Vec<IdsJsonEvidence<'a>>,
    adapter: &'a str,
    engine_version: &'b str,
    rule_version: &'b str,
}

#[derive(Serialize)]
struct IdsJsonEvidence<'a> {
    kind: EvidenceKind,
    rule: EvidenceRule,
    related_ids: &'a [String],
    confidence: Confidence,
}

#[derive(Serialize)]
struct FullJsonRow<'a, 'b> {
    id: &'a str,
    schema_version: u32,
    session_id: &'a str,
    date: &'a str,
    amount_minor: Minor,
    sign_inferred: bool,
    currency: &'a str,
    description: &'a str,
    payee: Option<&'a str>,
    refs: &'a [TypedRef],
    source: &'a str,
    source_kind: SourceKind,
    source_file_id: &'a str,
    source_file_label: Option<&'a str>,
    source_file_sha256: Option<&'b str>,
    adapter: &'a str,
    account_id: Option<&'a str>,
    account_label: &'a str,
    balance_after_minor: Option<Minor>,
    source_status: SourceStatus,
    disposition: Disposition,
    evidence: &'a [Evidence],
    warnings: &'a [String],
    label: &'a str,
    category: &'a str,
    category_source: CategorySource,
    merchant_hint: Option<&'a str>,
    hint_source: Option<&'a str>,
    edited: bool,
    engine_version: &'b str,
    rule_version: &'b str,
}

const CSV_HEADERS: [&str; 24] = [
    "id",
    "schema_version",
    "session_id",
    "date",
    "amount_minor",
    "sign_inferred",
    "currency",
    "description",
    "payee",
    "label",
    "category",
    "category_source",
    "source",
    "source_kind",
    "account_id",
    "account_label",
    "disposition",
    "warnings",
    "adapter",
    "engine_version",
    "rule_version",
    "evidence_kinds",
    "evidence_rules",
    "evidence_related_ids",
];

#[derive(Serialize)]
struct CsvRow<'a> {
    id: &'a str,
    schema_version: u32,
    session_id: &'a str,
    date: &'a str,
    amount_minor: Minor,
    sign_inferred: bool,
    currency: &'a str,
    description: &'a str,
    payee: &'a str,
    label: &'a str,
    category: &'a str,
    category_source: CategorySource,
    source: &'a str,
    source_kind: SourceKind,
    account_id: &'a str,
    account_label: &'a str,
    disposition: Disposition,
    warnings: String,
    adapter: &'a str,
    engine_version: &'a str,
    rule_version: &'a str,
    evidence_kinds: String,
    evidence_rules: String,
    evidence_related_ids: String,
}
