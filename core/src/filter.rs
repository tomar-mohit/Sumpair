//! Inclusive date-window filtering (stage 6 of `docs/RECONCILIATION.md` §3).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::normalize::is_iso_date;

/// Inclusive ISO date window `[from, to]`; either bound may be open, but not both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DateWindow {
    from: Option<String>,
    to: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDateWindow {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
}

impl<'de> Deserialize<'de> for DateWindow {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawDateWindow::deserialize(deserializer)?;
        Self::new(raw.from, raw.to).map_err(serde::de::Error::custom)
    }
}

/// Invalid date-window bounds. Bounds are validated before reconciliation so a typo cannot
/// silently include or drop rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateWindowError {
    Empty,
    Invalid { bound: &'static str, value: String },
    Inverted { from: String, to: String },
}

impl fmt::Display for DateWindowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("date window needs --from and/or --to"),
            Self::Invalid { bound, value } => {
                write!(
                    formatter,
                    "invalid {bound} date `{value}`; expected YYYY-MM-DD"
                )
            }
            Self::Inverted { from, to } => {
                write!(
                    formatter,
                    "date window starts after it ends ({from} > {to})"
                )
            }
        }
    }
}

impl std::error::Error for DateWindowError {}

impl DateWindow {
    /// Build a window from optional inclusive ISO `YYYY-MM-DD` bounds.
    pub fn new(from: Option<String>, to: Option<String>) -> Result<Self, DateWindowError> {
        if from.is_none() && to.is_none() {
            return Err(DateWindowError::Empty);
        }
        for (bound, value) in [("from", &from), ("to", &to)] {
            if let Some(value) = value {
                if !is_iso_date(value) {
                    return Err(DateWindowError::Invalid {
                        bound,
                        value: value.clone(),
                    });
                }
            }
        }
        if let (Some(from), Some(to)) = (&from, &to) {
            if from > to {
                return Err(DateWindowError::Inverted {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
        }
        Ok(Self { from, to })
    }

    pub fn from(&self) -> Option<&str> {
        self.from.as_deref()
    }

    pub fn to(&self) -> Option<&str> {
        self.to.as_deref()
    }

    /// Whether a normalized ISO row date falls inside the inclusive window.
    pub fn contains(&self, date: &str) -> bool {
        self.from.as_deref().is_none_or(|from| date >= from)
            && self.to.as_deref().is_none_or(|to| date <= to)
    }

    /// Human-readable bounds recorded in filter evidence.
    pub fn label(&self) -> String {
        match (&self.from, &self.to) {
            (Some(from), Some(to)) => format!("{from}..={to}"),
            (Some(from), None) => format!(">= {from}"),
            (None, Some(to)) => format!("<= {to}"),
            (None, None) => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bounds_and_rejects_empty_or_inverted_windows() {
        assert_eq!(DateWindow::new(None, None), Err(DateWindowError::Empty));
        assert!(matches!(
            DateWindow::new(Some("2026-02-30".into()), None),
            Err(DateWindowError::Invalid { bound: "from", .. })
        ));
        assert!(matches!(
            DateWindow::new(None, Some("2026-6-1".into())),
            Err(DateWindowError::Invalid { bound: "to", .. })
        ));
        assert!(matches!(
            DateWindow::new(Some("2026-06-02".into()), Some("2026-06-01".into())),
            Err(DateWindowError::Inverted { .. })
        ));
        assert!(DateWindow::new(Some("2024-02-29".into()), None).is_ok());
        assert!(DateWindow::new(Some("2026-02-29".into()), None).is_err());
    }

    #[test]
    fn bounds_are_inclusive_and_may_be_open() {
        let window = DateWindow::new(Some("2026-06-02".into()), Some("2026-06-11".into())).unwrap();
        assert!(!window.contains("2026-06-01"));
        assert!(window.contains("2026-06-02"));
        assert!(window.contains("2026-06-07"));
        assert!(window.contains("2026-06-11"));
        assert!(!window.contains("2026-06-12"));
        assert_eq!(window.label(), "2026-06-02..=2026-06-11");

        let from_only = DateWindow::new(Some("2026-06-02".into()), None).unwrap();
        assert!(!from_only.contains("2026-06-01"));
        assert!(from_only.contains("2027-01-01"));
        assert_eq!(from_only.label(), ">= 2026-06-02");

        let to_only = DateWindow::new(None, Some("2026-06-11".into())).unwrap();
        assert!(to_only.contains("2025-01-01"));
        assert!(!to_only.contains("2026-06-12"));
        assert_eq!(to_only.label(), "<= 2026-06-11");
    }

    #[test]
    fn serde_round_trips_and_rejects_invalid_windows() {
        let window = DateWindow::new(Some("2026-06-02".into()), Some("2026-06-11".into())).unwrap();
        let json = serde_json::to_string(&window).unwrap();
        assert_eq!(json, r#"{"from":"2026-06-02","to":"2026-06-11"}"#);
        assert_eq!(serde_json::from_str::<DateWindow>(&json).unwrap(), window);
        assert!(
            serde_json::from_str::<DateWindow>(r#"{"from":"2026-06-11","to":"2026-06-02"}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<DateWindow>("{}").is_err());
        assert!(serde_json::from_str::<DateWindow>(r#"{"from":"2026-06-02","x":1}"#).is_err());
    }
}
