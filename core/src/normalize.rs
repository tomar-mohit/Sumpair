//! Normalization helpers: date validation, fail-closed sign inference (D-022), and
//! statement integrity checks (`PARSERS.md` §4).

use crate::model::{Disposition, Minor, Row};

pub const WARN_SIGN_UNKNOWN: &str =
    "sign_unknown: direction could not be resolved; excluded from confirmed totals";
pub const WARN_BALANCE_MISMATCH: &str = "balance_mismatch: running balance does not match amount";
pub const WARN_TOTAL_UNVERIFIED: &str = "statement_total_unverified: sign-unknown rows present";
pub const WARN_TOTAL_MISMATCH: &str = "statement_total_mismatch: opening + rows != closing";

/// Direction of money movement (debit = negative amount, credit = positive amount).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Debit,
    Credit,
}

impl Direction {
    /// Apply this direction to an unsigned magnitude.
    pub fn apply(self, magnitude: Minor) -> Minor {
        let magnitude = (magnitude as i128).abs() as Minor;
        match self {
            Self::Debit => magnitude.saturating_neg(),
            Self::Credit => magnitude,
        }
    }
}

/// How a row's sign was resolved (normalization only; never an inference guess).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignResolution {
    /// Source explicitly stated debit/credit (debit/credit column or a signed amount).
    Explicit(Direction),
    /// Derived from `previous_balance` and `balance_after` (`prev ± amount == after`).
    Inferred(Direction),
    /// Could not be resolved without guessing: fail closed (D-022).
    Unknown,
}

/// Resolve a sign for one unsigned `magnitude` without ever defaulting to debit.
///
/// An explicit source direction always wins. Otherwise, when both the previous balance and
/// `balance_after` are known, exactly one of `prev + magnitude` / `prev - magnitude` matching
/// `balance_after` resolves the direction. A zero amount that leaves the balance unchanged
/// resolves to credit (sign is irrelevant at zero). Anything else is [`SignResolution::Unknown`].
pub fn resolve_sign(
    previous_balance: Option<Minor>,
    magnitude: Minor,
    balance_after: Option<Minor>,
    explicit: Option<Direction>,
) -> SignResolution {
    if let Some(direction) = explicit {
        return SignResolution::Explicit(direction);
    }
    let (Some(previous), Some(after)) = (previous_balance, balance_after) else {
        return SignResolution::Unknown;
    };
    let previous = previous as i128;
    let after = after as i128;
    let magnitude = (magnitude as i128).abs();
    let plus_matches = previous.checked_add(magnitude) == Some(after);
    let minus_matches = previous.checked_sub(magnitude) == Some(after);
    match (plus_matches, minus_matches) {
        (true, false) => SignResolution::Inferred(Direction::Credit),
        (false, true) => SignResolution::Inferred(Direction::Debit),
        (true, true) => SignResolution::Inferred(Direction::Credit),
        (false, false) => SignResolution::Unknown,
    }
}

/// Resolve sign-unknown rows in statement order using the running balance chain.
///
/// Rows with `sign_inferred == true` already carry a resolved sign (explicit source direction
/// or a user-confirmed sign) and are left alone. For each unresolved row the previous balance
/// is the opening balance for the first row, otherwise the prior row's balance. When the
/// running balance cannot resolve the direction the row keeps its unsigned magnitude, is
/// marked `disposition: warning` with [`WARN_SIGN_UNKNOWN`], and `sign_inferred` stays false
/// (D-022). Never defaults to debit.
pub fn resolve_signs(rows: &mut [Row], opening_balance_minor: Option<Minor>) {
    for index in 0..rows.len() {
        if rows[index].sign_inferred {
            continue;
        }
        let previous_balance = if index == 0 {
            opening_balance_minor
        } else {
            rows[index - 1].balance_after_minor
        };
        let magnitude = rows[index].amount_minor;
        match resolve_sign(
            previous_balance,
            magnitude,
            rows[index].balance_after_minor,
            None,
        ) {
            SignResolution::Explicit(direction) | SignResolution::Inferred(direction) => {
                let signed = match direction {
                    Direction::Debit => -((magnitude as i128).abs()),
                    Direction::Credit => (magnitude as i128).abs(),
                };
                if let Ok(amount) = Minor::try_from(signed) {
                    rows[index].amount_minor = amount;
                    rows[index].sign_inferred = true;
                } else {
                    mark_sign_unknown(&mut rows[index]);
                }
            }
            SignResolution::Unknown => mark_sign_unknown(&mut rows[index]),
        }
    }
}

fn mark_sign_unknown(row: &mut Row) {
    let magnitude = (row.amount_minor as i128).abs();
    if let Ok(unsigned) = Minor::try_from(magnitude) {
        row.amount_minor = unsigned;
    }
    row.sign_inferred = false;
    row.disposition = Disposition::Warning;
    push_warning(row, WARN_SIGN_UNKNOWN);
}

fn push_warning(row: &mut Row, warning: &str) {
    if !row.warnings.iter().any(|existing| existing == warning) {
        row.warnings.push(warning.to_string());
    }
}

/// Statement integrity findings (`PARSERS.md` §4). Issues are data so review can render them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrityIssue {
    RunningBalanceMismatch {
        row_id: String,
    },
    /// Statement total could not be checked because some rows have unknown sign.
    StatementTotalUnverified,
    StatementTotalMismatch {
        expected_closing_minor: i128,
        actual_closing_minor: Minor,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntegrityReport {
    pub issues: Vec<IntegrityIssue>,
    pub statement_warnings: Vec<String>,
}

/// Check raw normalized rows against their balances before reconciliation (`PARSERS.md` §4).
///
/// - Per row with a resolved sign and known previous/after balances:
///   `prev + amount_minor == balance_after_minor`, else the row gets
///   [`WARN_BALANCE_MISMATCH`] and a [`IntegrityIssue::RunningBalanceMismatch`].
/// - Statement total: `opening + sum(amount_minor) == closing` when both are known; if any
///   row has an unknown sign the total check is skipped with [`WARN_TOTAL_UNVERIFIED`] rather
///   than guessing.
pub fn verify_integrity(
    rows: &mut [Row],
    opening_balance_minor: Option<Minor>,
    closing_balance_minor: Option<Minor>,
) -> IntegrityReport {
    let mut report = IntegrityReport::default();
    for index in 0..rows.len() {
        let previous_balance = if index == 0 {
            opening_balance_minor
        } else {
            rows[index - 1].balance_after_minor
        };
        let (Some(previous), Some(after)) = (previous_balance, rows[index].balance_after_minor)
        else {
            continue;
        };
        if !rows[index].sign_inferred {
            continue;
        }
        let expected = previous as i128 + rows[index].amount_minor as i128;
        if expected != after as i128 {
            let row_id = rows[index].id.clone();
            push_warning(&mut rows[index], WARN_BALANCE_MISMATCH);
            rows[index].disposition = Disposition::Warning;
            report
                .issues
                .push(IntegrityIssue::RunningBalanceMismatch { row_id });
        }
    }
    if let (Some(opening), Some(closing)) = (opening_balance_minor, closing_balance_minor) {
        if rows.iter().any(|row| !row.sign_inferred) {
            report.issues.push(IntegrityIssue::StatementTotalUnverified);
            report
                .statement_warnings
                .push(WARN_TOTAL_UNVERIFIED.to_string());
        } else {
            let mut expected = opening as i128;
            for row in rows.iter() {
                expected += row.amount_minor as i128;
            }
            if expected != closing as i128 {
                report.issues.push(IntegrityIssue::StatementTotalMismatch {
                    expected_closing_minor: expected,
                    actual_closing_minor: closing,
                });
                report
                    .statement_warnings
                    .push(WARN_TOTAL_MISMATCH.to_string());
            }
        }
    }
    report
}

/// Validate `YYYY-MM-DD` (Gregorian calendar, leap years included).
pub fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits_ok = bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    if !digits_ok {
        return false;
    }
    let year: i32 = text[0..4].parse().unwrap_or(0);
    let month: u32 = text[5..7].parse().unwrap_or(0);
    let day: u32 = text[8..10].parse().unwrap_or(0);
    if year == 0 || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day <= days_in_month
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CategorySource, Row, SourceKind, SourceStatus};

    fn row(amount_minor: Minor, balance: Option<Minor>) -> Row {
        Row {
            id: String::new(),
            schema_version: 1,
            date: "2026-06-02".into(),
            amount_minor,
            sign_inferred: false,
            currency: "INR".into(),
            description: "synthetic".into(),
            payee: None,
            refs: vec![],
            source: "HDFC".into(),
            source_kind: SourceKind::Bank,
            source_file_id: "input-1".into(),
            source_file_label: None,
            adapter: "test@1.0.0".into(),
            account_key: None,
            account_id: None,
            account_label: "test".into(),
            balance_after_minor: balance,
            source_status: SourceStatus::Success,
            disposition: Disposition::Posted,
            evidence: vec![],
            warnings: vec![],
            label: String::new(),
            category: String::new(),
            category_source: CategorySource::None,
            merchant_hint: None,
            hint_source: None,
            session_id: "session-test".into(),
            edited: false,
        }
    }

    #[test]
    fn explicit_direction_wins_without_balance() {
        assert_eq!(
            resolve_sign(None, 500, None, Some(Direction::Debit)),
            SignResolution::Explicit(Direction::Debit)
        );
        assert_eq!(Direction::Debit.apply(500), -500);
        assert_eq!(Direction::Credit.apply(-500), 500);
    }

    #[test]
    fn balance_resolves_credit_or_debit() {
        assert_eq!(
            resolve_sign(Some(100), 25, Some(125), None),
            SignResolution::Inferred(Direction::Credit)
        );
        assert_eq!(
            resolve_sign(Some(100), 25, Some(75), None),
            SignResolution::Inferred(Direction::Debit)
        );
        assert_eq!(
            resolve_sign(Some(100), 25, Some(150), None),
            SignResolution::Unknown
        );
        assert_eq!(
            resolve_sign(None, 25, Some(75), None),
            SignResolution::Unknown
        );
    }

    #[test]
    fn resolve_signs_uses_opening_and_chain_then_fails_closed() {
        let mut rows = vec![
            row(500, Some(9500)),
            row(1000, Some(10500)),
            row(2000, Some(9999)),
        ];
        // No opening balance: first row cannot be inferred, so it fails closed.
        resolve_signs(&mut rows, None);
        assert_eq!(rows[0].amount_minor, 500);
        assert!(!rows[0].sign_inferred);
        assert_eq!(rows[0].disposition, Disposition::Warning);
        assert!(rows[0].warnings.iter().any(|w| w == WARN_SIGN_UNKNOWN));
        // Second row chains from first row's reported balance (9500 + 1000 = 10500).
        assert!(rows[1].sign_inferred);
        assert_eq!(rows[1].amount_minor, 1000);
        // Third row matches neither sign: unsigned magnitude kept, warning (D-022).
        assert_eq!(rows[2].amount_minor, 2000);
        assert!(!rows[2].sign_inferred);
        assert_eq!(rows[2].disposition, Disposition::Warning);
        assert!(rows[2].warnings.iter().any(|w| w == WARN_SIGN_UNKNOWN));
        // Never defaulted to debit.
        assert!(rows[2].amount_minor > 0);
    }

    #[test]
    fn resolve_signs_with_opening_derives_first_debit() {
        let mut rows = vec![row(500, Some(9500))];
        resolve_signs(&mut rows, Some(10000));
        assert_eq!(rows[0].amount_minor, -500);
        assert!(rows[0].sign_inferred);
        assert_eq!(rows[0].disposition, Disposition::Posted);
        assert!(rows[0].warnings.is_empty());
    }

    #[test]
    fn integrity_checks_chain_and_totals() {
        let mut rows = vec![row(-500, Some(9500)), row(1000, Some(10500))];
        rows[0].sign_inferred = true;
        rows[1].sign_inferred = true;
        let report = verify_integrity(&mut rows, Some(10000), Some(10500));
        assert!(report.issues.is_empty(), "{report:?}");
        assert!(rows.iter().all(|r| r.warnings.is_empty()));
    }

    #[test]
    fn integrity_flags_balance_and_total_mismatch() {
        let mut rows = vec![row(-500, Some(9500)), row(1000, Some(10400))];
        rows[0].sign_inferred = true;
        rows[1].sign_inferred = true;
        rows[0].id = "row-a".into();
        rows[1].id = "row-b".into();
        let report = verify_integrity(&mut rows, Some(10000), Some(10400));
        assert!(rows[1].warnings.iter().any(|w| w == WARN_BALANCE_MISMATCH));
        assert_eq!(rows[1].disposition, Disposition::Warning);
        assert!(
            report
                .issues
                .contains(&IntegrityIssue::RunningBalanceMismatch {
                    row_id: "row-b".into()
                })
        );
        assert!(
            report
                .issues
                .iter()
                .any(|issue| matches!(issue, IntegrityIssue::StatementTotalMismatch { .. }))
        );
        assert!(
            report
                .statement_warnings
                .iter()
                .any(|w| w == WARN_TOTAL_MISMATCH)
        );
    }

    #[test]
    fn integrity_skips_total_when_sign_unknown() {
        let mut rows = vec![row(500, Some(9500))];
        let report = verify_integrity(&mut rows, Some(10000), Some(9500));
        assert_eq!(
            report.issues,
            vec![IntegrityIssue::StatementTotalUnverified]
        );
        assert_eq!(report.statement_warnings, vec![WARN_TOTAL_UNVERIFIED]);
    }

    #[test]
    fn iso_date_validation() {
        assert!(is_iso_date("2026-06-02"));
        assert!(is_iso_date("2024-02-29"));
        assert!(!is_iso_date("2026-02-29"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("02/06/2026"));
        assert!(!is_iso_date("2026-6-2"));
    }
}
