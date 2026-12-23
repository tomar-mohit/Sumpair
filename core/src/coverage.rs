//! Session-level coverage checks (`docs/RECONCILIATION.md` §14).
//!
//! Tracks imported statement periods per opaque account identity and reports missing calendar
//! months between the earliest and latest covered month. Findings annotate the session only and
//! never mutate rows. Coverage keys stay internal session metadata, like rows' `account_key`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::normalize::is_iso_date;

/// One imported statement range for an opaque account identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementCoverage {
    pub account_key: String,
    pub period: [String; 2],
}

/// Missing statement months (`DATA_MODEL.md` §3) for one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageGap {
    pub account_key: String,
    /// Inclusive month ranges as `YYYY-MM-01/YYYY-MM-DD`.
    pub missing: Vec<String>,
}

/// Session-level coverage findings: gaps plus warnings that never name the `account_key`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverageReport {
    pub gaps: Vec<CoverageGap>,
    pub warnings: Vec<String>,
}

/// Find missing calendar months between each account's earliest and latest imported period.
pub fn check_coverage(statements: &[StatementCoverage]) -> CoverageReport {
    let mut months_by_account: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
    for statement in statements {
        let [start, end] = &statement.period;
        if !is_iso_date(start) || !is_iso_date(end) || start > end {
            continue;
        }
        let (Some(start_month), Some(end_month)) = (month_index(start), month_index(end)) else {
            continue;
        };
        let covered = months_by_account
            .entry(statement.account_key.as_str())
            .or_default();
        for month in start_month..=end_month {
            covered.insert(month);
        }
    }

    let mut report = CoverageReport::default();
    for (account_key, months) in months_by_account {
        let (Some(&first), Some(&last)) = (months.first(), months.last()) else {
            continue;
        };
        let missing: Vec<String> = (first..=last)
            .filter(|month| !months.contains(month))
            .map(month_range_label)
            .collect();
        if missing.is_empty() {
            continue;
        }
        for month in &missing {
            report.warnings.push(format!(
                "coverage_gap: no imported statement covers {month}"
            ));
        }
        report.gaps.push(CoverageGap {
            account_key: account_key.to_string(),
            missing,
        });
    }
    report
}

fn month_index(date: &str) -> Option<i64> {
    let year: i64 = date.get(0..4)?.parse().ok()?;
    let month: i64 = date.get(5..7)?.parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    Some(year * 12 + (month - 1))
}

fn month_range_label(index: i64) -> String {
    let year = index.div_euclid(12);
    let month = index.rem_euclid(12) + 1;
    let day = days_in_month(year, month);
    format!("{year:04}-{month:02}-01/{year:04}-{month:02}-{day:02}")
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statement(account: &str, start: &str, end: &str) -> StatementCoverage {
        StatementCoverage {
            account_key: account.into(),
            period: [start.into(), end.into()],
        }
    }

    #[test]
    fn contiguous_months_produce_no_gaps() {
        let report = check_coverage(&[
            statement("acct-a", "2026-02-01", "2026-02-28"),
            statement("acct-a", "2026-03-01", "2026-03-31"),
            statement("acct-a", "2026-04-01", "2026-04-30"),
        ]);
        assert!(report.gaps.is_empty());
        assert!(report.warnings.is_empty());
    }

    #[test]
    fn missing_month_between_statements_is_reported() {
        let report = check_coverage(&[
            statement("acct-a", "2026-02-01", "2026-02-28"),
            statement("acct-a", "2026-04-01", "2026-04-30"),
        ]);
        assert_eq!(
            report.gaps,
            vec![CoverageGap {
                account_key: "acct-a".into(),
                missing: vec!["2026-03-01/2026-03-31".into()],
            }]
        );
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].contains("2026-03-01/2026-03-31"));
        assert!(!report.warnings[0].contains("acct-a"));
    }

    #[test]
    fn accounts_are_checked_independently_and_sorted() {
        let report = check_coverage(&[
            statement("acct-b", "2026-01-01", "2026-01-31"),
            statement("acct-b", "2026-04-01", "2026-04-30"),
            statement("acct-a", "2026-01-01", "2026-03-31"),
        ]);
        assert_eq!(
            report.gaps,
            vec![CoverageGap {
                account_key: "acct-b".into(),
                missing: vec![
                    "2026-02-01/2026-02-28".into(),
                    "2026-03-01/2026-03-31".into(),
                ],
            }]
        );
        assert_eq!(report.warnings.len(), 2);
    }

    #[test]
    fn year_boundaries_and_leap_days_are_handled() {
        let report = check_coverage(&[
            statement("acct-a", "2025-11-01", "2025-11-30"),
            statement("acct-a", "2028-03-01", "2028-03-31"),
        ]);
        assert_eq!(
            report.gaps,
            vec![CoverageGap {
                account_key: "acct-a".into(),
                missing: vec![
                    "2025-12-01/2025-12-31".into(),
                    "2026-01-01/2026-01-31".into(),
                    "2026-02-01/2026-02-28".into(),
                    "2026-03-01/2026-03-31".into(),
                    "2026-04-01/2026-04-30".into(),
                    "2026-05-01/2026-05-31".into(),
                    "2026-06-01/2026-06-30".into(),
                    "2026-07-01/2026-07-31".into(),
                    "2026-08-01/2026-08-31".into(),
                    "2026-09-01/2026-09-30".into(),
                    "2026-10-01/2026-10-31".into(),
                    "2026-11-01/2026-11-30".into(),
                    "2026-12-01/2026-12-31".into(),
                    "2027-01-01/2027-01-31".into(),
                    "2027-02-01/2027-02-28".into(),
                    "2027-03-01/2027-03-31".into(),
                    "2027-04-01/2027-04-30".into(),
                    "2027-05-01/2027-05-31".into(),
                    "2027-06-01/2027-06-30".into(),
                    "2027-07-01/2027-07-31".into(),
                    "2027-08-01/2027-08-31".into(),
                    "2027-09-01/2027-09-30".into(),
                    "2027-10-01/2027-10-31".into(),
                    "2027-11-01/2027-11-30".into(),
                    "2027-12-01/2027-12-31".into(),
                    "2028-01-01/2028-01-31".into(),
                    "2028-02-01/2028-02-29".into(),
                ],
            }]
        );
    }

    #[test]
    fn invalid_or_single_period_statements_do_not_invent_gaps() {
        let report = check_coverage(&[
            statement("acct-a", "not-a-date", "2026-02-28"),
            statement("acct-a", "2026-04-30", "2026-04-01"),
            statement("acct-b", "2026-06-01", "2026-06-30"),
        ]);
        assert!(report.gaps.is_empty());
        assert!(report.warnings.is_empty());
    }
}
