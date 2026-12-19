//! ICICI savings-account PDF statement adapter (`PARSERS.md`).
//!
//! Extraction loses the withdrawal/deposit column boundary in plain text, so amounts arrive as
//! unsigned magnitudes and the sign is resolved from the running balance chain (D-022).

use super::pdf_common::{
    collapse_whitespace, extract_utr_refs, join_wrapped, labeled_amount, labeled_token,
    parse_currency, parse_ddmmyyyy, parse_money_token, parse_period, push_warning,
};
use crate::SCHEMA_VERSION;
use crate::account::WARNING_PAIRING_DISABLED;
use crate::adapter::{
    AccountInfo, AdapterError, AdapterInput, FileFormat, ParseOptions, ParsedMeta, ParsedResult,
    SourceAdapter,
};
use crate::identity::RowIdAssigner;
use crate::model::{
    CategorySource, Disposition, Minor, RefType, Row, SourceKind, SourceStatus, TypedRef,
};
use crate::normalize::{resolve_signs, verify_integrity};

pub const NAME: &str = "icici_savings_pdf";
pub const VERSION: &str = "1.0.0";
const INSTITUTION: &str = "ICICI";
const SOURCE: &str = "ICICI";
const EXPONENT: u32 = 2;
const WARN_UNPARSED_ROW: &str = "unparsed_row: statement row was incomplete and skipped";
const WARN_NO_ROWS: &str = "no_rows: no statement rows recognized";

#[derive(Debug, Default, Clone)]
pub struct IciciSavingsPdfAdapter;

struct Draft {
    date: String,
    cheque: String,
    narration: String,
}

struct RowTail {
    amount_minor: Minor,
    balance_minor: Minor,
    prefix_len: usize,
}

struct RowContext<'a> {
    currency: &'a str,
    adapter_version: &'a str,
    options: &'a ParseOptions,
    account_key: Option<&'a str>,
}

impl RowContext<'_> {
    fn push_row(
        &self,
        rows: &mut Vec<Row>,
        ids: &mut RowIdAssigner,
        date: String,
        cheque: String,
        narration: String,
        tail: RowTail,
    ) {
        let mut refs = Vec::new();
        if !cheque.is_empty() && cheque != "-" {
            refs.push(TypedRef {
                kind: RefType::BankRef,
                value: cheque,
            });
        }
        refs.extend(extract_utr_refs(&narration));
        let mut row = Row {
            id: String::new(),
            schema_version: SCHEMA_VERSION,
            date,
            amount_minor: tail.amount_minor,
            sign_inferred: false,
            currency: self.currency.to_string(),
            description: narration,
            payee: None,
            refs,
            source: SOURCE.into(),
            source_kind: SourceKind::Bank,
            source_file_id: self.options.source_file_id.clone(),
            source_file_label: self.options.source_file_label.clone(),
            adapter: self.adapter_version.to_string(),
            account_key: self.account_key.map(str::to_string),
            account_id: None,
            account_label: self.options.account_label.clone(),
            balance_after_minor: Some(tail.balance_minor),
            source_status: SourceStatus::Success,
            disposition: Disposition::Posted,
            evidence: Vec::new(),
            warnings: Vec::new(),
            label: String::new(),
            category: String::new(),
            category_source: CategorySource::None,
            merchant_hint: None,
            hint_source: None,
            session_id: self.options.session_id.clone(),
            edited: false,
        };
        ids.assign(&mut row);
        rows.push(row);
    }
}

fn parse_row_tail(tokens: &[&str]) -> Option<RowTail> {
    let count = tokens.len();
    if count < 2 {
        return None;
    }
    let balance_minor = parse_money_token(tokens[count - 1], EXPONENT)?;
    let amount_minor = parse_money_token(tokens[count - 2], EXPONENT)?;
    Some(RowTail {
        amount_minor,
        balance_minor,
        prefix_len: count - 2,
    })
}

fn parse_row_start(tokens: &[&str]) -> Option<(String, String, String)> {
    if tokens.len() < 4 || !tokens[0].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let _value_date = parse_ddmmyyyy(tokens[1])?;
    let transaction_date = parse_ddmmyyyy(tokens[2])?;
    Some((
        transaction_date,
        tokens[3].to_string(),
        tokens[4..].join(" "),
    ))
}

impl SourceAdapter for IciciSavingsPdfAdapter {
    fn name(&self) -> &str {
        NAME
    }

    fn version(&self) -> &str {
        VERSION
    }

    fn source_kind(&self) -> SourceKind {
        SourceKind::Bank
    }

    fn formats(&self) -> &[FileFormat] {
        &[FileFormat::Pdf]
    }

    fn detect(&self, input: &AdapterInput<'_>) -> f32 {
        if input.format != FileFormat::Pdf {
            return 0.0;
        }
        if input.text.contains("ICICI Bank")
            && input.text.contains("Transaction Remarks")
            && input.text.contains("Balance")
        {
            0.95
        } else if input.text.contains("ICICI Bank")
            && input.text.contains("Savings Account Statement")
        {
            0.4
        } else {
            0.0
        }
    }

    fn parse(
        &self,
        input: &AdapterInput<'_>,
        options: &ParseOptions,
    ) -> Result<ParsedResult, AdapterError> {
        if input.format != FileFormat::Pdf {
            return Err(AdapterError::UnsupportedFormat(input.format));
        }
        let currency = parse_currency(input.text);
        let period = parse_period(input.text);
        let opening = labeled_amount(input.text, "Opening Balance:", EXPONENT);
        let closing = labeled_amount(input.text, "Closing Balance:", EXPONENT);
        let identifier = labeled_token(input.text, "Account No:");
        let account_key = identifier
            .as_deref()
            .and_then(|id| options.account_keys.derive(INSTITUTION, id))
            .map(|key| key.as_str().to_string());

        let adapter_version = format!("{NAME}@{VERSION}");
        let mut warnings = Vec::new();
        if account_key.is_none() {
            push_warning(&mut warnings, WARNING_PAIRING_DISABLED);
        }
        let context = RowContext {
            currency: &currency,
            adapter_version: &adapter_version,
            options,
            account_key: account_key.as_deref(),
        };

        let mut rows = Vec::new();
        let mut ids = RowIdAssigner::new();
        let mut current: Option<Draft> = None;
        for raw_line in input.text.lines() {
            let line = collapse_whitespace(raw_line);
            if line.is_empty() {
                continue;
            }
            let tokens: Vec<&str> = line.split(' ').collect();
            if let Some((date, cheque, remarks)) = parse_row_start(&tokens) {
                if current.take().is_some() {
                    push_warning(&mut warnings, WARN_UNPARSED_ROW);
                }
                let remark_tokens: Vec<&str> = remarks.split(' ').collect();
                if let Some(tail) = parse_row_tail(&remark_tokens) {
                    let narration =
                        collapse_whitespace(&remark_tokens[..tail.prefix_len].join(" "));
                    context.push_row(&mut rows, &mut ids, date, cheque, narration, tail);
                } else {
                    current = Some(Draft {
                        date,
                        cheque,
                        narration: remarks,
                    });
                }
            } else if let Some(mut draft) = current.take() {
                if let Some(tail) = parse_row_tail(&tokens) {
                    let fragment = collapse_whitespace(&tokens[..tail.prefix_len].join(" "));
                    if !fragment.is_empty() {
                        draft.narration = join_wrapped(&draft.narration, &fragment);
                    }
                    context.push_row(
                        &mut rows,
                        &mut ids,
                        draft.date,
                        draft.cheque,
                        draft.narration,
                        tail,
                    );
                } else {
                    draft.narration = join_wrapped(&draft.narration, &line);
                    current = Some(draft);
                }
            }
        }
        if current.is_some() {
            push_warning(&mut warnings, WARN_UNPARSED_ROW);
        }
        if rows.is_empty() {
            push_warning(&mut warnings, WARN_NO_ROWS);
        }

        resolve_signs(&mut rows, opening);
        let integrity = verify_integrity(&mut rows, opening, closing);
        for warning in integrity.statement_warnings {
            push_warning(&mut warnings, &warning);
        }

        Ok(ParsedResult {
            source: SOURCE.into(),
            source_kind: SourceKind::Bank,
            account: AccountInfo {
                display_name: options.account_label.clone(),
                institution: INSTITUTION.into(),
                currency,
            },
            rows,
            meta: ParsedMeta {
                source_file_id: options.source_file_id.clone(),
                source_file_label: options.source_file_label.clone(),
                opening_balance_minor: opening,
                closing_balance_minor: closing,
                period,
                adapter_version,
            },
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_pdf_input() {
        let adapter = IciciSavingsPdfAdapter;
        assert_eq!(
            adapter.detect(&AdapterInput {
                format: FileFormat::Csv,
                text: "ICICI Bank"
            }),
            0.0
        );
    }
}
