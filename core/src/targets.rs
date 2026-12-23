//! Target export mappings (`docs/EXPORT.md` §3; D-027).
//!
//! Maps surviving rows to importable shapes for hledger, Firefly III, and Actual Budget.
//! Transfers and card settlements never land in income/expense; sign-unknown and unresolved
//! rows are marked pending review instead of being treated as confirmed income/expense.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::export::exportable_rows;
use crate::model::{Disposition, Row};
use crate::money::format_minor;
use crate::{ENGINE_VERSION, RULE_VERSION};

/// Supported non-canonical export targets (`EXPORT.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetFormat {
    Hledger,
    Firefly,
    Actual,
}

impl TargetFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hledger" => Some(Self::Hledger),
            "firefly" | "firefly_iii" | "firefly-iii" => Some(Self::Firefly),
            "actual" | "actual_budget" | "actual-budget" => Some(Self::Actual),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hledger => "hledger",
            Self::Firefly => "firefly",
            Self::Actual => "actual",
        }
    }
}

/// Target account/category mappings and target-specific defaults.
///
/// Account lookups try `account_map[account_id]`, then `account_map[account_label]`, then a
/// deterministic fallback derived from institution + label. No mapping ever receives credentials,
/// full account/card numbers, `account_key`, or raw filenames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TargetOptions {
    pub accounts: BTreeMap<String, String>,
    pub categories: BTreeMap<String, String>,
    pub default_expense_account: String,
    pub default_income_account: String,
    pub transfer_account: String,
    pub settlement_account: String,
    pub pending_review_account: String,
    pub uncategorized_category: String,
    pub currency_exponents: BTreeMap<String, u32>,
    pub engine_version: String,
    pub rule_version: String,
}

impl Default for TargetOptions {
    fn default() -> Self {
        Self {
            accounts: BTreeMap::new(),
            categories: BTreeMap::new(),
            default_expense_account: "Expenses:Uncategorized".to_string(),
            default_income_account: "Income:Uncategorized".to_string(),
            transfer_account: "Equity:Transfers".to_string(),
            settlement_account: "Equity:CardSettlements".to_string(),
            pending_review_account: "Equity:PendingReview".to_string(),
            uncategorized_category: "Uncategorized".to_string(),
            currency_exponents: default_currency_exponents(),
            engine_version: ENGINE_VERSION.to_string(),
            rule_version: RULE_VERSION.to_string(),
        }
    }
}

fn default_currency_exponents() -> BTreeMap<String, u32> {
    [
        ("INR", 2),
        ("USD", 2),
        ("EUR", 2),
        ("GBP", 2),
        ("AUD", 2),
        ("CAD", 2),
        ("SGD", 2),
        ("AED", 2),
        ("SAR", 2),
        ("QAR", 2),
        ("MYR", 2),
        ("PHP", 2),
        ("IDR", 2),
        ("THB", 2),
        ("CNY", 2),
        ("HKD", 2),
        ("NZD", 2),
        ("CHF", 2),
        ("SEK", 2),
        ("NOK", 2),
        ("DKK", 2),
        ("ZAR", 2),
        ("BRL", 2),
        ("MXN", 2),
        ("RUB", 2),
        ("TRY", 2),
        ("JPY", 0),
        ("KRW", 0),
        ("VND", 0),
        ("CLP", 0),
        ("ISK", 0),
        ("BHD", 3),
        ("KWD", 3),
        ("OMR", 3),
        ("TND", 3),
        ("JOD", 3),
        ("IQD", 3),
        ("LYD", 3),
    ]
    .into_iter()
    .map(|(currency, exponent)| (currency.to_string(), exponent))
    .collect()
}

#[derive(Debug)]
pub enum TargetError {
    UnknownCurrencyExponent { currency: String },
    Json(serde_json::Error),
}

impl fmt::Display for TargetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCurrencyExponent { currency } => write!(
                formatter,
                "no minor-unit exponent configured for currency {currency}"
            ),
            Self::Json(error) => write!(formatter, "target JSON export failed: {error}"),
        }
    }
}

impl std::error::Error for TargetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnknownCurrencyExponent { .. } => None,
            Self::Json(error) => Some(error),
        }
    }
}

impl From<serde_json::Error> for TargetError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Export surviving rows to the requested target with default options.
pub fn export_target(format: TargetFormat, rows: &[Row]) -> Result<String, TargetError> {
    export_target_with(format, rows, &TargetOptions::default())
}

/// Export surviving rows to the requested target.
pub fn export_target_with(
    format: TargetFormat,
    rows: &[Row],
    options: &TargetOptions,
) -> Result<String, TargetError> {
    match format {
        TargetFormat::Hledger => export_hledger_with(rows, options),
        TargetFormat::Firefly => export_firefly_with(rows, options),
        TargetFormat::Actual => export_actual_with(rows, options),
    }
}

pub fn export_hledger(rows: &[Row]) -> Result<String, TargetError> {
    export_hledger_with(rows, &TargetOptions::default())
}

pub fn export_hledger_with(rows: &[Row], options: &TargetOptions) -> Result<String, TargetError> {
    let mut output = String::new();
    for row in exportable_rows(rows) {
        output.push_str(&hledger_transaction(row, options)?);
    }
    Ok(output)
}

pub fn export_firefly(rows: &[Row]) -> Result<String, TargetError> {
    export_firefly_with(rows, &TargetOptions::default())
}

pub fn export_firefly_with(rows: &[Row], options: &TargetOptions) -> Result<String, TargetError> {
    let mut groups = Vec::new();
    for row in exportable_rows(rows) {
        let transaction = firefly_transaction(row, options)?;
        groups.push(FireflyGroup {
            transactions: vec![transaction],
        });
    }
    Ok(serde_json::to_string_pretty(&groups)?)
}

pub fn export_actual(rows: &[Row]) -> Result<String, TargetError> {
    export_actual_with(rows, &TargetOptions::default())
}

pub fn export_actual_with(rows: &[Row], options: &TargetOptions) -> Result<String, TargetError> {
    let transactions: Vec<ActualTransaction> = exportable_rows(rows)
        .into_iter()
        .map(|row| actual_transaction(row, options))
        .collect();
    Ok(serde_json::to_string_pretty(&transactions)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowClass {
    Expense,
    Income,
    Transfer,
    Settlement,
    Pending,
}

fn classify(row: &Row) -> RowClass {
    if !row.sign_inferred {
        return RowClass::Pending;
    }
    match row.disposition {
        Disposition::OwnTransfer => RowClass::Transfer,
        Disposition::CardSettlement => RowClass::Settlement,
        _ if row.amount_minor < 0 => RowClass::Expense,
        _ => RowClass::Income,
    }
}

fn is_pending(row: &Row) -> bool {
    !row.sign_inferred
        || matches!(
            row.disposition,
            Disposition::Unmatched | Disposition::Warning
        )
}

fn disposition_name(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::Posted => "posted",
        Disposition::Merged => "merged",
        Disposition::Dropped => "dropped",
        Disposition::CardSettlement => "card_settlement",
        Disposition::OwnTransfer => "own_transfer",
        Disposition::Unmatched => "unmatched",
        Disposition::Warning => "warning",
    }
}

fn clean_text(text: &str) -> String {
    let mut cleaned = String::new();
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() || ch == ';' {
            if !cleaned.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            cleaned.push(' ');
            pending_space = false;
        }
        cleaned.push(ch);
    }
    cleaned.trim().to_string()
}

fn clean_account(text: &str) -> String {
    let cleaned = clean_text(text);
    if cleaned.is_empty() {
        "Assets:Unknown".to_string()
    } else {
        cleaned
    }
}

fn row_label(row: &Row) -> String {
    let chosen = row
        .payee
        .as_deref()
        .filter(|payee| !payee.trim().is_empty())
        .unwrap_or(row.description.as_str());
    let cleaned = clean_text(chosen);
    if cleaned.is_empty() {
        clean_text(&row.id)
    } else {
        cleaned
    }
}

fn target_account(row: &Row, options: &TargetOptions) -> String {
    if let Some(account_id) = row.account_id.as_deref().filter(|id| !id.trim().is_empty()) {
        if let Some(mapped) = options
            .accounts
            .get(account_id)
            .filter(|name| !name.trim().is_empty())
        {
            return clean_account(mapped);
        }
    }
    if let Some(mapped) = options
        .accounts
        .get(&row.account_label)
        .filter(|name| !name.trim().is_empty())
    {
        return clean_account(mapped);
    }
    let source = clean_text(&row.source);
    let source = if source.is_empty() {
        "Unknown".to_string()
    } else {
        source
    };
    let label = clean_text(&row.account_label);
    let label = if label.is_empty() {
        "Unknown".to_string()
    } else {
        label
    };
    format!("Assets:{source}:{label}")
}

fn mapped_category(row: &Row, options: &TargetOptions) -> Option<String> {
    let category = row.category.trim();
    if category.is_empty() {
        return None;
    }
    if let Some(mapped) = options
        .categories
        .get(row.category.as_str())
        .filter(|name| !name.trim().is_empty())
    {
        return Some(clean_text(mapped));
    }
    Some(clean_text(category))
}

fn category_account(row: &Row, options: &TargetOptions, income: bool) -> String {
    if let Some(mapped) = options
        .categories
        .get(row.category.as_str())
        .filter(|name| !name.trim().is_empty())
    {
        return clean_account(mapped);
    }
    let category = clean_text(&row.category);
    if category.is_empty() {
        if income {
            clean_account(&options.default_income_account)
        } else {
            clean_account(&options.default_expense_account)
        }
    } else if income {
        format!("Income:{category}")
    } else {
        format!("Expenses:{category}")
    }
}

fn format_amount(
    amount_minor: i64,
    currency: &str,
    options: &TargetOptions,
) -> Result<String, TargetError> {
    let Some(&exponent) = options.currency_exponents.get(currency) else {
        return Err(TargetError::UnknownCurrencyExponent {
            currency: currency.to_string(),
        });
    };
    Ok(format_minor(amount_minor, exponent))
}

fn major_amount(row: &Row, options: &TargetOptions) -> Result<String, TargetError> {
    format_amount(row.amount_minor, &row.currency, options)
}

fn provenance_tags(row: &Row, options: &TargetOptions) -> Vec<String> {
    let mut tags = vec![
        format!("id:{}", clean_text(&row.id)),
        format!("session:{}", clean_text(&row.session_id)),
        format!("source:{}", clean_text(&row.source)),
        format!("disposition:{}", disposition_name(row.disposition)),
        format!("engine:{}", clean_text(&options.engine_version)),
        format!("rules:{}", clean_text(&options.rule_version)),
    ];
    if is_pending(row) {
        tags.push("pending-review:".to_string());
    }
    if !row.sign_inferred {
        tags.push("sign-unknown:".to_string());
    }
    for record in &row.evidence {
        let related = if record.related_ids.is_empty() {
            String::new()
        } else {
            format!("/{}", record.related_ids.join("|"))
        };
        tags.push(format!(
            "evidence:{}/{}{}",
            record.kind.as_str(),
            record.rule.as_str(),
            related
        ));
    }
    tags
}

fn notes_text(row: &Row, options: &TargetOptions) -> String {
    let mut parts = provenance_tags(row, options);
    for warning in &row.warnings {
        let cleaned = clean_text(warning);
        if !cleaned.is_empty() {
            parts.push(format!("warning:{}", cleaned));
        }
    }
    parts.join(" ")
}

fn hledger_transaction(row: &Row, options: &TargetOptions) -> Result<String, TargetError> {
    let class = classify(row);
    let source_account = target_account(row, options);
    let counter_account = match class {
        RowClass::Expense => category_account(row, options, false),
        RowClass::Income => category_account(row, options, true),
        RowClass::Transfer => clean_account(&options.transfer_account),
        RowClass::Settlement => clean_account(&options.settlement_account),
        RowClass::Pending => clean_account(&options.pending_review_account),
    };
    let amount = major_amount(row, options)?;
    let opposite = format_amount(-row.amount_minor, &row.currency, options)?;
    let tags = provenance_tags(row, options).join(" ");
    Ok(format!(
        "{} {}  ; {}\n    {}    {} {}\n    {}    {} {}\n",
        clean_text(&row.date),
        row_label(row),
        tags,
        source_account,
        amount,
        row.currency,
        counter_account,
        opposite,
        row.currency
    ))
}

#[derive(Serialize)]
struct FireflyGroup {
    transactions: Vec<FireflyTransaction>,
}

#[derive(Serialize)]
struct FireflyTransaction {
    #[serde(rename = "type")]
    kind: &'static str,
    date: String,
    amount: String,
    currency_code: String,
    description: String,
    source_name: String,
    destination_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    category_name: Option<String>,
    tags: Vec<String>,
    external_id: String,
    notes: String,
}

fn firefly_transaction(
    row: &Row,
    options: &TargetOptions,
) -> Result<FireflyTransaction, TargetError> {
    let class = classify(row);
    let asset_account = target_account(row, options);
    let amount = major_amount(row, options)?;
    let category = match class {
        RowClass::Expense | RowClass::Income => mapped_category(row, options).or_else(|| {
            let fallback = clean_text(&options.uncategorized_category);
            (!fallback.is_empty()).then_some(fallback)
        }),
        RowClass::Transfer | RowClass::Settlement | RowClass::Pending => None,
    };
    let (kind, source_name, destination_name) = match class {
        RowClass::Expense => (
            "withdrawal",
            asset_account,
            clean_account(&options.default_expense_account),
        ),
        RowClass::Income => (
            "deposit",
            clean_account(&options.default_income_account),
            asset_account,
        ),
        RowClass::Transfer => {
            let counter = clean_account(&options.transfer_account);
            if row.amount_minor < 0 {
                ("transfer", asset_account, counter)
            } else {
                ("transfer", counter, asset_account)
            }
        }
        RowClass::Settlement => {
            let counter = clean_account(&options.settlement_account);
            if row.amount_minor < 0 {
                ("transfer", asset_account, counter)
            } else {
                ("transfer", counter, asset_account)
            }
        }
        RowClass::Pending => {
            let counter = clean_account(&options.pending_review_account);
            if row.amount_minor < 0 {
                ("transfer", asset_account, counter)
            } else {
                ("transfer", counter, asset_account)
            }
        }
    };
    let mut tags = vec!["sumpair".to_string()];
    tags.extend(provenance_tags(row, options));
    Ok(FireflyTransaction {
        kind,
        date: clean_text(&row.date),
        amount,
        currency_code: row.currency.clone(),
        description: row_label(row),
        source_name,
        destination_name,
        category_name: category,
        tags,
        external_id: row.id.clone(),
        notes: notes_text(row, options),
    })
}

#[derive(Serialize)]
struct ActualTransaction {
    account: String,
    date: String,
    payee: String,
    category: Option<String>,
    notes: String,
    amount: i64,
    imported_id: String,
    cleared: bool,
}

fn actual_transaction(row: &Row, options: &TargetOptions) -> ActualTransaction {
    let class = classify(row);
    let category = match class {
        RowClass::Expense | RowClass::Income => mapped_category(row, options).or_else(|| {
            let fallback = clean_text(&options.uncategorized_category);
            (!fallback.is_empty()).then_some(fallback)
        }),
        RowClass::Transfer | RowClass::Settlement | RowClass::Pending => None,
    };
    ActualTransaction {
        account: target_account(row, options),
        date: clean_text(&row.date),
        payee: row_label(row),
        category,
        notes: notes_text(row, options),
        amount: row.amount_minor,
        imported_id: row.id.clone(),
        cleared: !is_pending(row),
    }
}
