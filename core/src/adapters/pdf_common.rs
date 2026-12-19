//! Shared text helpers for PDF statement adapters.

use crate::model::{Minor, RefType, TypedRef};
use crate::money::parse_minor;
use crate::normalize::is_iso_date;

pub(super) fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn join_wrapped(left: &str, right: &str) -> String {
    let left = left.trim();
    let right = right.trim();
    if left.is_empty() {
        return right.to_string();
    }
    if right.is_empty() {
        return left.to_string();
    }
    let previous = left.chars().last().unwrap();
    let next = right.chars().next().unwrap();
    let short_upper = right.chars().count() <= 3
        && right
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    if (previous.is_lowercase() && next.is_lowercase()) || short_upper {
        format!("{left}{right}")
    } else {
        format!("{left} {right}")
    }
}

pub(super) fn parse_ddmmyyyy(text: &str) -> Option<String> {
    let mut parts = text.split('/');
    let day = parts.next()?;
    let month = parts.next()?;
    let year = parts.next()?;
    if parts.next().is_some()
        || day.len() != 2
        || month.len() != 2
        || year.len() != 4
        || !day.chars().all(|c| c.is_ascii_digit())
        || !month.chars().all(|c| c.is_ascii_digit())
        || !year.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let iso = format!("{year}-{month}-{day}");
    is_iso_date(&iso).then_some(iso)
}

pub(super) fn parse_money_token(token: &str, exponent: u32) -> Option<Minor> {
    parse_minor(token, exponent).ok()
}

pub(super) fn labeled_token(text: &str, label: &str) -> Option<String> {
    let rest = text
        .lines()
        .find_map(|line| line.split_once(label).map(|(_, rest)| rest))?;
    rest.split_whitespace().next().map(str::to_string)
}

pub(super) fn labeled_amount(text: &str, label: &str, exponent: u32) -> Option<Minor> {
    parse_money_token(&labeled_token(text, label)?, exponent)
}

pub(super) fn parse_currency(text: &str) -> String {
    let candidate = labeled_token(text, "Currency:")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_uppercase();
    if candidate.len() == 3 {
        candidate
    } else {
        "INR".to_string()
    }
}

pub(super) fn parse_period(text: &str) -> Option<[String; 2]> {
    let rest = text
        .lines()
        .find_map(|line| line.split_once("Statement Period:").map(|(_, rest)| rest))?;
    let mut tokens = rest.split_whitespace();
    let start = parse_ddmmyyyy(tokens.next()?)?;
    if !tokens.next()?.eq_ignore_ascii_case("to") {
        return None;
    }
    let end = parse_ddmmyyyy(tokens.next()?)?;
    Some([start, end])
}

pub(super) fn push_warning(warnings: &mut Vec<String>, warning: &str) {
    if !warnings.iter().any(|existing| existing == warning) {
        warnings.push(warning.to_string());
    }
}

pub(super) fn extract_utr_refs(narration: &str) -> Vec<TypedRef> {
    let mut refs = Vec::new();
    for token in narration.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 12 && token.chars().all(|c| c.is_ascii_digit()) {
            let typed = TypedRef {
                kind: RefType::Utr,
                value: token.to_string(),
            };
            if !refs.contains(&typed) {
                refs.push(typed);
            }
        }
    }
    refs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_word_and_token_line_breaks() {
        assert_eq!(
            join_wrapped("UPI-SYNTHPAY-LONG SYNTHETIC", "MERCHANT DESCRIPTION"),
            "UPI-SYNTHPAY-LONG SYNTHETIC MERCHANT DESCRIPTION"
        );
        assert_eq!(
            join_wrapped("UPI-SYNTHPAY-REVERSAL-synthetic@exa", "mple"),
            "UPI-SYNTHPAY-REVERSAL-synthetic@example"
        );
        assert_eq!(
            join_wrapped("UPI/SYNTHPAY/synthetic@example/P", "AY"),
            "UPI/SYNTHPAY/synthetic@example/PAY"
        );
        assert_eq!(
            join_wrapped("NEFT/SYNTHBANK/SYNTHETIC", "SALARY/JUN"),
            "NEFT/SYNTHBANK/SYNTHETIC SALARY/JUN"
        );
    }

    #[test]
    fn parses_dates_period_and_labels() {
        assert_eq!(parse_ddmmyyyy("02/06/2026").as_deref(), Some("2026-06-02"));
        assert_eq!(parse_ddmmyyyy("31/02/2026"), None);
        assert_eq!(parse_ddmmyyyy("2/6/2026"), None);
        let text = "Currency: inr\nStatement Period: 01/06/2026 to 30/06/2026\n\
                    Opening Balance: 1,00,000.00   |   Closing Balance: 1,02,211.50\n";
        assert_eq!(parse_currency(text), "INR");
        assert_eq!(
            parse_period(text),
            Some(["2026-06-01".to_string(), "2026-06-30".to_string()])
        );
        assert_eq!(labeled_amount(text, "Opening Balance:", 2), Some(10000000));
        assert_eq!(labeled_amount(text, "Closing Balance:", 2), Some(10221150));
        assert_eq!(
            extract_utr_refs("UPI 415830000001 ok"),
            vec![TypedRef {
                kind: RefType::Utr,
                value: "415830000001".into()
            }]
        );
    }
}
