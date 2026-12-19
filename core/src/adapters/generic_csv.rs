//! Generic CSV adapter: `date,description,ref,amount,balance` with signed amounts.
//!
//! Generic exports usually carry no account/card identifier, so rows use the user label and
//! leave `account_key` null with [`WARNING_PAIRING_DISABLED`] (D-017).

use crate::SCHEMA_VERSION;
use crate::account::WARNING_PAIRING_DISABLED;
use crate::adapter::{
    AccountInfo, AdapterError, AdapterInput, FileFormat, ParseOptions, ParsedMeta, ParsedResult,
    SourceAdapter,
};
use crate::identity::RowIdAssigner;
use crate::model::{CategorySource, Disposition, RefType, Row, SourceKind, SourceStatus, TypedRef};
use crate::money::parse_minor;
use crate::normalize::{is_iso_date, resolve_signs, verify_integrity};

pub const NAME: &str = "generic_csv";
pub const VERSION: &str = "1.0.0";
const SOURCE: &str = "Generic CSV";

const DATE_ALIASES: &[&str] = &["date", "txn date", "transaction date", "value date"];
const DESCRIPTION_ALIASES: &[&str] = &["description", "narration", "remarks", "particulars"];
const AMOUNT_ALIASES: &[&str] = &["amount"];
const REFERENCE_ALIASES: &[&str] = &["ref", "reference", "cheque no", "chq no"];
const BALANCE_ALIASES: &[&str] = &["balance", "closing balance"];

#[derive(Debug, Clone)]
pub struct GenericCsvAdapter {
    currency: String,
    exponent: u32,
}

impl Default for GenericCsvAdapter {
    fn default() -> Self {
        Self {
            currency: "INR".into(),
            exponent: 2,
        }
    }
}

impl GenericCsvAdapter {
    pub fn new(currency: impl Into<String>, exponent: u32) -> Self {
        Self {
            currency: currency.into(),
            exponent,
        }
    }

    fn first_record(text: &str) -> Option<csv::StringRecord> {
        csv::ReaderBuilder::new()
            .has_headers(false)
            .trim(csv::Trim::All)
            .from_reader(text.as_bytes())
            .records()
            .next()
            .and_then(Result::ok)
    }

    fn columns(&self, headers: &csv::StringRecord) -> Result<CsvColumns, Vec<String>> {
        let date = find_column(headers, DATE_ALIASES);
        let description = find_column(headers, DESCRIPTION_ALIASES);
        let amount = find_column(headers, AMOUNT_ALIASES);
        let mut missing = Vec::new();
        if date.is_none() {
            missing.push("date".to_string());
        }
        if description.is_none() {
            missing.push("description".to_string());
        }
        if amount.is_none() {
            missing.push("amount".to_string());
        }
        if !missing.is_empty() {
            return Err(missing);
        }
        let reference = find_column(headers, REFERENCE_ALIASES);
        let balance = find_column(headers, BALANCE_ALIASES);
        let extra = headers
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                Some(*index) != date
                    && Some(*index) != description
                    && Some(*index) != amount
                    && Some(*index) != reference
                    && Some(*index) != balance
            })
            .map(|(_, name)| header_key(name))
            .filter(|name| !name.is_empty())
            .collect();
        Ok(CsvColumns {
            date: date.unwrap_or_default(),
            description: description.unwrap_or_default(),
            amount: amount.unwrap_or_default(),
            reference,
            balance,
            extra,
        })
    }

    fn parse_unavailable(&self, format: FileFormat) -> Result<ParsedResult, AdapterError> {
        Err(AdapterError::UnsupportedFormat(format))
    }
}

struct CsvColumns {
    date: usize,
    description: usize,
    amount: usize,
    reference: Option<usize>,
    balance: Option<usize>,
    extra: Vec<String>,
}

fn header_key(text: &str) -> String {
    text.trim_start_matches('\u{feff}')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn find_column(headers: &csv::StringRecord, aliases: &[&str]) -> Option<usize> {
    headers.iter().position(|header| {
        let key = header_key(header);
        aliases.contains(&key.as_str())
    })
}

impl SourceAdapter for GenericCsvAdapter {
    fn name(&self) -> &str {
        NAME
    }

    fn version(&self) -> &str {
        VERSION
    }

    fn source_kind(&self) -> SourceKind {
        SourceKind::Generic
    }

    fn formats(&self) -> &[FileFormat] {
        &[FileFormat::Csv]
    }

    fn detect(&self, input: &AdapterInput<'_>) -> f32 {
        if input.format != FileFormat::Csv {
            return 0.0;
        }
        let Some(record) = Self::first_record(input.text) else {
            return 0.0;
        };
        let Ok(columns) = self.columns(&record) else {
            return 0.0;
        };
        let exact_template = record.len() == 5
            && header_key(&record[0]) == "date"
            && header_key(&record[1]) == "description"
            && header_key(&record[2]) == "ref"
            && header_key(&record[3]) == "amount"
            && header_key(&record[4]) == "balance";
        if exact_template {
            0.9
        } else if columns.reference.is_some() && columns.balance.is_some() {
            0.75
        } else {
            0.6
        }
    }

    fn parse(
        &self,
        input: &AdapterInput<'_>,
        options: &ParseOptions,
    ) -> Result<ParsedResult, AdapterError> {
        if input.format != FileFormat::Csv {
            return self.parse_unavailable(input.format);
        }
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .trim(csv::Trim::All)
            .from_reader(input.text.as_bytes());
        let headers = reader
            .headers()
            .map_err(|_| AdapterError::Malformed {
                line: Some(1),
                message: "cannot read CSV header".into(),
            })?
            .clone();
        let columns = self
            .columns(&headers)
            .map_err(|missing| AdapterError::Malformed {
                line: Some(1),
                message: format!("missing required column(s): {}", missing.join(", ")),
            })?;
        let adapter_version = format!("{NAME}@{VERSION}");
        let mut warnings = vec![WARNING_PAIRING_DISABLED.to_string()];
        if !columns.extra.is_empty() {
            warnings.push(format!("ignored_columns: {}", columns.extra.join(", ")));
        }
        let mut rows = Vec::new();
        let mut ids = RowIdAssigner::new();
        for (index, record) in reader.records().enumerate() {
            let line = index + 2;
            let record = record.map_err(|_| AdapterError::Malformed {
                line: Some(line),
                message: "malformed CSV record".into(),
            })?;
            let field = |column: usize| record.get(column).map(str::trim).unwrap_or("");
            let date = field(columns.date).to_string();
            if !is_iso_date(&date) {
                return Err(AdapterError::Malformed {
                    line: Some(line),
                    message: "invalid date; expected YYYY-MM-DD".into(),
                });
            }
            let description = field(columns.description).to_string();
            let amount_text = field(columns.amount);
            let amount_is_signed = amount_text.starts_with('+') || amount_text.starts_with('-');
            let amount_minor =
                parse_minor(amount_text, self.exponent).map_err(|_| AdapterError::Malformed {
                    line: Some(line),
                    message: "invalid amount".into(),
                })?;
            let balance_after_minor = match columns.balance {
                Some(column) => {
                    let raw = field(column);
                    if raw.is_empty() {
                        None
                    } else {
                        Some(parse_minor(raw, self.exponent).map_err(|_| {
                            AdapterError::Malformed {
                                line: Some(line),
                                message: "invalid balance".into(),
                            }
                        })?)
                    }
                }
                None => None,
            };
            let mut refs = Vec::new();
            if let Some(column) = columns.reference {
                let value = field(column);
                if !value.is_empty() {
                    refs.push(TypedRef {
                        kind: RefType::BankRef,
                        value: value.to_string(),
                    });
                }
            }
            let mut row = Row {
                id: String::new(),
                schema_version: SCHEMA_VERSION,
                date,
                amount_minor,
                sign_inferred: amount_is_signed,
                currency: self.currency.clone(),
                description,
                payee: None,
                refs,
                source: SOURCE.into(),
                source_kind: SourceKind::Generic,
                source_file_id: options.source_file_id.clone(),
                source_file_label: options.source_file_label.clone(),
                adapter: adapter_version.clone(),
                account_key: None,
                account_id: None,
                account_label: options.account_label.clone(),
                balance_after_minor,
                source_status: SourceStatus::Success,
                disposition: Disposition::Posted,
                evidence: Vec::new(),
                warnings: Vec::new(),
                label: String::new(),
                category: String::new(),
                category_source: CategorySource::None,
                merchant_hint: None,
                hint_source: None,
                session_id: options.session_id.clone(),
                edited: false,
            };
            ids.assign(&mut row);
            rows.push(row);
        }
        if rows.is_empty() {
            warnings.push("no_rows: no data rows found".into());
        }
        resolve_signs(&mut rows, None);
        let integrity = verify_integrity(&mut rows, None, None);
        warnings.extend(integrity.statement_warnings);
        let meta = ParsedMeta {
            source_file_id: options.source_file_id.clone(),
            source_file_label: options.source_file_label.clone(),
            opening_balance_minor: None,
            closing_balance_minor: None,
            period: None,
            adapter_version,
        };
        let account = AccountInfo {
            display_name: options.account_label.clone(),
            institution: SOURCE.into(),
            currency: self.currency.clone(),
        };
        Ok(ParsedResult {
            source: SOURCE.into(),
            source_kind: SourceKind::Generic,
            account,
            rows,
            meta,
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountKeyDeriver;
    use crate::adapter::AdapterRegistry;

    fn options() -> ParseOptions {
        ParseOptions {
            session_id: "session-test".into(),
            source_file_id: "input-1".into(),
            source_file_label: None,
            account_label: "Test CSV".into(),
            account_keys: AccountKeyDeriver::new([0u8; 32]),
        }
    }

    #[test]
    fn detects_template_and_variants() {
        let adapter = GenericCsvAdapter::default();
        let exact = "date,description,ref,amount,balance\n2026-06-02,x,r,-1.00,2.00\n";
        assert!(
            (adapter.detect(&AdapterInput {
                format: FileFormat::Csv,
                text: exact
            }) - 0.9)
                .abs()
                < f32::EPSILON
        );
        let variant = "value date,narration,amount\n2026-06-02,x,-1.00\n";
        assert!(
            (adapter.detect(&AdapterInput {
                format: FileFormat::Csv,
                text: variant
            }) - 0.6)
                .abs()
                < f32::EPSILON
        );
        assert_eq!(
            adapter.detect(&AdapterInput {
                format: FileFormat::Pdf,
                text: exact
            }),
            0.0
        );
        assert_eq!(
            adapter.detect(&AdapterInput {
                format: FileFormat::Csv,
                text: "not a csv at all"
            }),
            0.0
        );
        assert_eq!(
            adapter.detect(&AdapterInput {
                format: FileFormat::Csv,
                text: "alpha,beta\n1,2\n"
            }),
            0.0
        );
    }

    #[test]
    fn rejects_wrong_format_and_missing_columns() {
        let adapter = GenericCsvAdapter::default();
        let options = options();
        let err = adapter
            .parse(
                &AdapterInput {
                    format: FileFormat::Pdf,
                    text: "",
                },
                &options,
            )
            .unwrap_err();
        assert_eq!(err, AdapterError::UnsupportedFormat(FileFormat::Pdf));

        let err = adapter
            .parse(
                &AdapterInput {
                    format: FileFormat::Csv,
                    text: "date,amount\n2026-06-02,-1.00\n",
                },
                &options,
            )
            .unwrap_err();
        assert!(matches!(err, AdapterError::Malformed { line: Some(1), .. }));
    }

    #[test]
    fn registry_selects_generic_csv() {
        let mut registry = AdapterRegistry::new();
        registry.register(Box::new(GenericCsvAdapter::default()));
        let text = "date,description,ref,amount,balance\n2026-06-02,x,r,-1.00,2.00\n";
        let input = AdapterInput {
            format: FileFormat::Csv,
            text,
        };
        assert_eq!(registry.best_match(&input).unwrap().0.name(), NAME);
    }

    #[test]
    fn parse_reports_row_warnings_without_dropping() {
        let adapter = GenericCsvAdapter::default();
        let text =
            "date,description,amount,balance\n2026-06-02,a,-1.00,99.00\n2026-06-03,b,-1.00,99.00\n";
        let parsed = adapter
            .parse(
                &AdapterInput {
                    format: FileFormat::Csv,
                    text,
                },
                &options(),
            )
            .unwrap();
        assert_eq!(parsed.rows.len(), 2);
        assert!(parsed.rows[0].warnings.is_empty());
        // Second row chains from 99.00 - 1.00 = 98.00, not 99.00.
        assert!(
            parsed.rows[1]
                .warnings
                .iter()
                .any(|w| w.contains("balance_mismatch"))
        );
        assert_eq!(parsed.rows[1].disposition, Disposition::Warning);
    }

    #[test]
    fn unsigned_amounts_fail_closed_without_balance_proof() {
        let adapter = GenericCsvAdapter::default();
        let text = "date,description,amount,balance\n\
                    2026-06-02,a,500.00,9500.00\n\
                    2026-06-03,b,1000.00,10500.00\n";
        let parsed = adapter
            .parse(
                &AdapterInput {
                    format: FileFormat::Csv,
                    text,
                },
                &options(),
            )
            .unwrap();
        assert_eq!(parsed.rows[0].amount_minor, 50000);
        assert!(!parsed.rows[0].sign_inferred);
        assert_eq!(parsed.rows[0].disposition, Disposition::Warning);
        assert!(
            parsed.rows[0]
                .warnings
                .iter()
                .any(|w| w.contains("sign_unknown"))
        );
        assert_eq!(parsed.rows[1].amount_minor, 100000);
        assert!(parsed.rows[1].sign_inferred);
        assert_eq!(parsed.rows[1].disposition, Disposition::Posted);
    }
}
