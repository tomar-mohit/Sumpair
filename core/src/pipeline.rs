//! In-memory end-to-end pipeline over caller-supplied file bytes.
//!
//! Shells own file I/O and CLI/UI concerns; the core owns detection, PDF extraction, parsing,
//! normalization, reconciliation, date-window filtering, and export. Raw filenames/paths never
//! enter the pipeline: inputs are identified by session-local opaque `input-N` ids (D-023).

use std::collections::BTreeMap;
use std::fmt;

use sha2::{Digest, Sha256};

use crate::account::AccountKeyDeriver;
use crate::adapter::{AdapterError, AdapterInput, AdapterRegistry, FileFormat, ParseOptions};
use crate::adapters::{GenericCsvAdapter, HdfcSavingsPdfAdapter, IciciSavingsPdfAdapter};
use crate::coverage::{CoverageGap, StatementCoverage, check_coverage};
use crate::enrich::{EnrichmentError, Rule, enrich};
use crate::export::{ExportError, ExportOptions, export_csv_with, export_json_with};
use crate::extract::{PdfExtractBackend, PdfExtractError, PdfTextExtractor};
use crate::model::{Row, SourceKind};
use crate::reconcile::{ReconcileConfig, ReconcileInput, ReconcileOutput, reconcile};

/// One statement input: format, raw bytes, optional transient password, and non-sensitive labels.
pub struct PipelineInput<'a> {
    pub format: FileFormat,
    pub bytes: &'a [u8],
    /// Transient statement password; never stored, logged, or included in output.
    pub password: Option<&'a str>,
    /// Caller-supplied sanitized label; never auto-filled from the file path (D-023).
    pub source_file_label: Option<String>,
    /// User-visible account label; never auto-filled from the file path.
    pub account_label: String,
}

/// Session/import context for [`run_pipeline`].
#[derive(Debug, Clone)]
pub struct PipelineOptions {
    pub session_id: String,
    pub account_keys: AccountKeyDeriver,
    pub reconcile: ReconcileConfig,
    pub rules: Vec<Rule>,
}

impl PipelineOptions {
    pub fn new(session_id: impl Into<String>, account_keys: AccountKeyDeriver) -> Self {
        Self {
            session_id: session_id.into(),
            account_keys,
            reconcile: ReconcileConfig::default(),
            rules: Vec::new(),
        }
    }
}

/// Per-input summary retained for diagnostics; contains no raw path or filename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineInputSummary {
    pub source_file_id: String,
    pub source: String,
    pub source_kind: SourceKind,
    pub adapter: String,
    pub rows: usize,
    pub warnings: Vec<String>,
}

/// Result of a complete in-memory import run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineOutput {
    pub reconciliation: ReconcileOutput,
    /// SHA-256 per opaque `source_file_id`, injected into full-provenance exports (D-023).
    pub source_file_hashes: BTreeMap<String, String>,
    pub inputs: Vec<PipelineInputSummary>,
    /// Session-level missing statement periods per opaque account identity (`RECONCILIATION.md` §14).
    pub coverage_gaps: Vec<CoverageGap>,
    /// Input warnings prefixed with their opaque source id, plus session coverage warnings.
    pub warnings: Vec<String>,
}

impl PipelineOutput {
    /// Render surviving rows as canonical full-provenance JSON with the recorded input hashes.
    pub fn export_json(&self) -> Result<String, ExportError> {
        self.export_json_with(&ExportOptions::default())
    }

    /// Render surviving rows as JSON using caller provenance choices plus recorded input hashes.
    pub fn export_json_with(&self, options: &ExportOptions) -> Result<String, ExportError> {
        export_json_with(&self.reconciliation.rows, &self.export_options(options))
    }

    /// Render surviving rows as canonical CSV with the recorded input hashes in options.
    pub fn export_csv(&self) -> Result<String, ExportError> {
        self.export_csv_with(&ExportOptions::default())
    }

    /// Render surviving rows as CSV using caller version choices plus recorded input hashes.
    pub fn export_csv_with(&self, options: &ExportOptions) -> Result<String, ExportError> {
        export_csv_with(&self.reconciliation.rows, &self.export_options(options))
    }

    fn export_options(&self, options: &ExportOptions) -> ExportOptions {
        let mut options = options.clone();
        options.source_file_hashes = self.source_file_hashes.clone();
        options
    }
}

#[derive(Debug)]
pub enum PipelineError {
    InvalidUtf8 {
        source_file_id: String,
    },
    UnsupportedFormat {
        source_file_id: String,
        format: FileFormat,
    },
    Extract {
        source_file_id: String,
        error: PdfExtractError,
    },
    NoAdapter {
        source_file_id: String,
        format: FileFormat,
    },
    Adapter {
        source_file_id: String,
        error: AdapterError,
    },
    Enrichment(EnrichmentError),
}

impl fmt::Display for PipelineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 { source_file_id } => {
                write!(formatter, "{source_file_id}: CSV input is not valid UTF-8")
            }
            Self::UnsupportedFormat {
                source_file_id,
                format,
            } => write!(
                formatter,
                "{source_file_id}: no support for {} input yet",
                format.as_str()
            ),
            Self::Extract {
                source_file_id,
                error,
            } => write!(formatter, "{source_file_id}: {error}"),
            Self::NoAdapter {
                source_file_id,
                format,
            } => write!(
                formatter,
                "{source_file_id}: no adapter recognized this {} input",
                format.as_str()
            ),
            Self::Adapter {
                source_file_id,
                error,
            } => write!(formatter, "{source_file_id}: {error}"),
            Self::Enrichment(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for PipelineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Extract { error, .. } => Some(error),
            Self::Adapter { error, .. } => Some(error),
            Self::Enrichment(error) => Some(error),
            Self::InvalidUtf8 { .. } | Self::UnsupportedFormat { .. } | Self::NoAdapter { .. } => {
                None
            }
        }
    }
}

/// Run detect -> extract/parse -> normalize -> reconcile (including date filter) on inputs.
///
/// Inputs get deterministic session-local ids `input-1`, `input-2`, ... in argument order.
/// Any input failure fails the whole run; no partial ledger is returned.
pub fn run_pipeline(
    inputs: &[PipelineInput<'_>],
    options: &PipelineOptions,
) -> Result<PipelineOutput, PipelineError> {
    let registry = builtin_registry();
    let extractor = PdfExtractBackend;
    let mut rows = Vec::new();
    let mut source_file_hashes = BTreeMap::new();
    let mut summaries = Vec::with_capacity(inputs.len());
    let mut warnings = Vec::new();
    let mut statement_coverage = Vec::new();

    for (index, input) in inputs.iter().enumerate() {
        let source_file_id = format!("input-{}", index + 1);
        let text_owned;
        let text = match input.format {
            FileFormat::Pdf => {
                text_owned = extractor
                    .extract_text(input.bytes, input.password)
                    .map_err(|error| PipelineError::Extract {
                        source_file_id: source_file_id.clone(),
                        error,
                    })?;
                text_owned.as_str()
            }
            FileFormat::Csv => {
                std::str::from_utf8(input.bytes).map_err(|_| PipelineError::InvalidUtf8 {
                    source_file_id: source_file_id.clone(),
                })?
            }
            FileFormat::Xlsx => {
                return Err(PipelineError::UnsupportedFormat {
                    source_file_id,
                    format: input.format,
                });
            }
        };
        let adapter_input = AdapterInput {
            format: input.format,
            text,
        };
        let (adapter, _confidence) =
            registry
                .best_match(&adapter_input)
                .ok_or_else(|| PipelineError::NoAdapter {
                    source_file_id: source_file_id.clone(),
                    format: input.format,
                })?;
        let parse_options = ParseOptions {
            session_id: options.session_id.clone(),
            source_file_id: source_file_id.clone(),
            source_file_label: input.source_file_label.clone(),
            account_label: input.account_label.clone(),
            account_keys: options.account_keys.clone(),
        };
        let parsed = adapter
            .parse(&adapter_input, &parse_options)
            .map_err(|error| PipelineError::Adapter {
                source_file_id: source_file_id.clone(),
                error,
            })?;
        for warning in &parsed.warnings {
            warnings.push(format!("{source_file_id}: {warning}"));
        }
        if let Some(account_key) = parsed.rows.iter().find_map(|row| row.account_key.clone()) {
            let period = parsed
                .meta
                .period
                .clone()
                .or_else(|| row_date_span(&parsed.rows));
            if let Some(period) = period {
                statement_coverage.push(StatementCoverage {
                    account_key,
                    period,
                });
            }
        }
        summaries.push(PipelineInputSummary {
            source_file_id: source_file_id.clone(),
            source: parsed.source,
            source_kind: parsed.source_kind,
            adapter: parsed.meta.adapter_version,
            rows: parsed.rows.len(),
            warnings: parsed.warnings,
        });
        source_file_hashes.insert(source_file_id, sha256_hex(input.bytes));
        rows.extend(parsed.rows);
    }

    let coverage = check_coverage(&statement_coverage);
    warnings.extend(coverage.warnings);
    let mut reconciliation = reconcile(
        ReconcileInput {
            rows,
            card_statements: Vec::new(),
        },
        &options.reconcile,
    );
    enrich(&mut reconciliation.rows, &options.rules).map_err(PipelineError::Enrichment)?;
    Ok(PipelineOutput {
        reconciliation,
        source_file_hashes,
        inputs: summaries,
        coverage_gaps: coverage.gaps,
        warnings,
    })
}

fn row_date_span(rows: &[Row]) -> Option<[String; 2]> {
    let first = rows.iter().map(|row| row.date.as_str()).min()?;
    let last = rows.iter().map(|row| row.date.as_str()).max()?;
    Some([first.to_string(), last.to_string()])
}

fn builtin_registry() -> AdapterRegistry {
    let mut registry = AdapterRegistry::new();
    registry.register(Box::new(GenericCsvAdapter::default()));
    registry.register(Box::new(HdfcSavingsPdfAdapter));
    registry.register(Box::new(IciciSavingsPdfAdapter));
    registry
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
