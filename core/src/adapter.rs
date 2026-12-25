//! Source adapter contract (`docs/PARSERS.md` §2) and adapter registry.
//!
//! Adapters receive text (PDF extraction is core-owned behind a trait, D-018) and return
//! normalized rows. They never reconcile, categorize, or carry raw file names/account
//! numbers into rows (D-017, D-023).

use serde::{Deserialize, Serialize};

use crate::account::AccountKeyDeriver;
use crate::model::{Minor, Row, SourceKind};

/// Supported statement file formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    Pdf,
    Csv,
    Xlsx,
}

impl FileFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pdf" => Some(Self::Pdf),
            "csv" => Some(Self::Csv),
            "xlsx" => Some(Self::Xlsx),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

/// Text handed to an adapter after core-owned extraction.
#[derive(Debug, Clone, Copy)]
pub struct AdapterInput<'a> {
    pub format: FileFormat,
    pub text: &'a str,
}

/// Per-import options supplied by the core/session. Never contains raw file names.
#[derive(Clone)]
pub struct ParseOptions {
    pub session_id: String,
    pub source_file_id: String,
    pub source_file_label: Option<String>,
    /// User-visible non-sensitive account label used for rows and the fallback identity.
    pub account_label: String,
    pub account_keys: AccountKeyDeriver,
}

/// Statement account summary (`PARSERS.md` §2). No account/card numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    pub display_name: String,
    pub institution: String,
    pub currency: String,
}

/// Per-import metadata (`PARSERS.md` §2). Raw file names/paths never appear here (D-023).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedMeta {
    pub source_file_id: String,
    pub source_file_label: Option<String>,
    pub opening_balance_minor: Option<Minor>,
    pub closing_balance_minor: Option<Minor>,
    /// Inclusive statement period `[start, end]` as ISO dates when available.
    pub period: Option<[String; 2]>,
    pub adapter_version: String,
}

/// Output of [`SourceAdapter::parse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedResult {
    pub source: String,
    pub source_kind: SourceKind,
    pub account: AccountInfo,
    pub rows: Vec<Row>,
    pub meta: ParsedMeta,
    pub warnings: Vec<String>,
}

/// Failure to read a file at all. Row-level anomalies are reported as warnings instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    UnsupportedFormat(FileFormat),
    Malformed {
        line: Option<usize>,
        message: String,
    },
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedFormat(format) => {
                write!(f, "unsupported input format: {}", format.as_str())
            }
            Self::Malformed { line, message } => match line {
                Some(line) => write!(f, "malformed input at line {line}: {message}"),
                None => write!(f, "malformed input: {message}"),
            },
        }
    }
}

impl std::error::Error for AdapterError {}

/// A source-family adapter (`PARSERS.md` §2). Adapters do not reconcile or categorize.
pub trait SourceAdapter {
    fn name(&self) -> &str;
    fn version(&self) -> &str;
    fn source_kind(&self) -> SourceKind;
    fn formats(&self) -> &[FileFormat];
    /// Confidence in `0.0..=1.0` that this adapter can parse `input`. Must be side-effect free
    /// and must not rely on file names.
    fn detect(&self, input: &AdapterInput<'_>) -> f32;
    fn parse(
        &self,
        input: &AdapterInput<'_>,
        options: &ParseOptions,
    ) -> Result<ParsedResult, AdapterError>;
}

/// Registered adapters for detection; highest confidence wins, ties keep registration order.
#[derive(Default)]
pub struct AdapterRegistry {
    adapters: Vec<Box<dyn SourceAdapter>>,
}

impl AdapterRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, adapter: Box<dyn SourceAdapter>) {
        self.adapters.push(adapter);
    }

    /// All adapters that support the input format with confidence > 0, best first.
    pub fn candidates<'a>(&'a self, input: &AdapterInput<'_>) -> Vec<(&'a dyn SourceAdapter, f32)> {
        let mut matches: Vec<(&'a dyn SourceAdapter, f32)> = self
            .adapters
            .iter()
            .filter(|adapter| adapter.formats().contains(&input.format))
            .filter_map(|adapter| {
                let confidence = adapter.detect(input);
                (confidence.is_finite() && confidence > 0.0)
                    .then_some((adapter.as_ref(), confidence.clamp(0.0, 1.0)))
            })
            .collect();
        matches.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        matches
    }

    /// Best adapter match, or `None` when no adapter recognizes the input.
    pub fn best_match<'a>(
        &'a self,
        input: &AdapterInput<'_>,
    ) -> Option<(&'a dyn SourceAdapter, f32)> {
        self.candidates(input).into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeAdapter {
        name: &'static str,
        confidence: f32,
    }

    impl SourceAdapter for FakeAdapter {
        fn name(&self) -> &str {
            self.name
        }
        fn version(&self) -> &str {
            "1.0.0"
        }
        fn source_kind(&self) -> SourceKind {
            SourceKind::Generic
        }
        fn formats(&self) -> &[FileFormat] {
            &[FileFormat::Csv]
        }
        fn detect(&self, input: &AdapterInput<'_>) -> f32 {
            if input.format == FileFormat::Csv {
                self.confidence
            } else {
                0.0
            }
        }
        fn parse(
            &self,
            _input: &AdapterInput<'_>,
            _options: &ParseOptions,
        ) -> Result<ParsedResult, AdapterError> {
            Err(AdapterError::Malformed {
                line: None,
                message: "fake".into(),
            })
        }
    }

    #[test]
    fn registry_prefers_higher_confidence_and_skips_zero() {
        let mut registry = AdapterRegistry::new();
        registry.register(Box::new(FakeAdapter {
            name: "low",
            confidence: 0.2,
        }));
        registry.register(Box::new(FakeAdapter {
            name: "high",
            confidence: 0.9,
        }));
        registry.register(Box::new(FakeAdapter {
            name: "zero",
            confidence: 0.0,
        }));
        let input = AdapterInput {
            format: FileFormat::Csv,
            text: "date,description,amount\n",
        };
        let candidates = registry.candidates(&input);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].0.name(), "high");
        assert_eq!(candidates[1].0.name(), "low");
        assert_eq!(registry.best_match(&input).unwrap().0.name(), "high");
        let pdf = AdapterInput {
            format: FileFormat::Pdf,
            text: "",
        };
        assert!(registry.best_match(&pdf).is_none());
    }
}
