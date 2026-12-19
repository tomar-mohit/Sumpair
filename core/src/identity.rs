//! Content-based row identity (`DATA_MODEL.md` §1).
//!
//! The `id` is a hash of canonical core fields plus a per-import `occurrence` index among
//! byte-identical rows. File names, line numbers, and session/input IDs are excluded so
//! re-exports and renames keep the same identity (D-023).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::model::{Minor, Row};

const DOMAIN: &[u8] = b"sumpair.row_id.v1\n";

#[derive(Serialize)]
struct CanonicalRef<'a> {
    r#type: &'a str,
    value: &'a str,
}

#[derive(Serialize)]
struct RowIdPayload<'a> {
    source_kind: &'static str,
    institution: &'a str,
    account: &'a str,
    date: &'a str,
    amount_minor: Minor,
    currency: &'a str,
    refs: Vec<CanonicalRef<'a>>,
    description: String,
    payee: Option<String>,
    balance_after_minor: Option<Minor>,
}

/// Canonical text for identity: collapse whitespace and case-fold.
pub fn normalize_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

fn canonical_payload(row: &Row) -> Vec<u8> {
    let refs: BTreeSet<(&str, &str)> = row
        .refs
        .iter()
        .map(|typed| (typed.kind.as_str(), typed.value.trim()))
        .collect();
    let refs: Vec<CanonicalRef<'_>> = refs
        .into_iter()
        .map(|(kind, value)| CanonicalRef {
            r#type: kind,
            value,
        })
        .collect();
    let institution = normalize_text(&row.source);
    let account = match row.account_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => normalize_text(&row.account_label),
    };
    let currency = row.currency.trim().to_uppercase();
    let description = normalize_text(&row.description);
    let payee = row.payee.as_deref().map(normalize_text);
    let payload = RowIdPayload {
        source_kind: row.source_kind.as_str(),
        institution: &institution,
        account: &account,
        date: row.date.trim(),
        amount_minor: row.amount_minor,
        currency: &currency,
        refs,
        description,
        payee,
        balance_after_minor: row.balance_after_minor,
    };
    serde_json::to_vec(&payload).expect("row id payload serialization is infallible")
}

fn hash_key(key: &[u8], occurrence: u64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN);
    hasher.update((key.len() as u64).to_le_bytes());
    hasher.update(key);
    hasher.update(occurrence.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Deterministic content id for `row` at the given per-import `occurrence` index.
pub fn content_id(row: &Row, occurrence: u64) -> String {
    hash_key(&canonical_payload(row), occurrence)
}

/// Assigns content ids to rows of one import, tracking the `occurrence` index among rows
/// with byte-identical canonical core fields.
#[derive(Debug, Default)]
pub struct RowIdAssigner {
    counts: BTreeMap<Vec<u8>, u64>,
}

impl RowIdAssigner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set `row.id` and return it. Duplicate core rows in the same import get occurrence
    /// 0, 1, ... in the order assigned.
    pub fn assign(&mut self, row: &mut Row) -> String {
        let key = canonical_payload(row);
        let occurrence = self.counts.entry(key.clone()).or_insert(0);
        let id = hash_key(&key, *occurrence);
        *occurrence += 1;
        row.id = id.clone();
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CategorySource, Disposition, RefType, SourceKind, SourceStatus, TypedRef};

    fn base_row() -> Row {
        Row {
            id: String::new(),
            schema_version: 1,
            date: "2026-06-02".into(),
            amount_minor: -15000,
            sign_inferred: true,
            currency: "INR".into(),
            description: "Synthetic Shop".into(),
            payee: Some("Synthetic Shop".into()),
            refs: vec![
                TypedRef {
                    kind: RefType::BankRef,
                    value: "REF0001".into(),
                },
                TypedRef {
                    kind: RefType::Utr,
                    value: "000000000001".into(),
                },
            ],
            source: "HDFC".into(),
            source_kind: SourceKind::Bank,
            source_file_id: "input-1".into(),
            source_file_label: None,
            adapter: "generic_csv@1.0.0".into(),
            account_key: None,
            account_id: None,
            account_label: "HDFC savings".into(),
            balance_after_minor: Some(985000),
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
    fn id_is_deterministic_and_ignores_provenance() {
        let mut a = base_row();
        a.id = content_id(&a, 0);
        let mut b = base_row();
        b.id = content_id(&b, 0);
        b.source_file_id = "input-99".into();
        b.source_file_label = Some("renamed.pdf".into());
        b.adapter = "other_adapter@2.0.0".into();
        b.session_id = "other-session".into();
        b.account_key = Some("opaque-other".into());
        assert_eq!(content_id(&a, 0), content_id(&b, 0));
    }

    #[test]
    fn id_normalizes_text_and_ref_order() {
        let mut a = base_row();
        let mut b = base_row();
        b.description = "  synthetic   SHOP ".into();
        b.payee = Some("synthetic shop".into());
        b.refs.reverse();
        assert_eq!(content_id(&a, 0), content_id(&b, 0));
        a.amount_minor = -15001;
        assert_ne!(content_id(&a, 0), content_id(&b, 0));
        assert_ne!(content_id(&b, 0), content_id(&b, 1));
    }

    #[test]
    fn identical_rows_get_distinct_occurrence_ids() {
        let mut first = base_row();
        let mut second = base_row();
        let mut assigner = RowIdAssigner::new();
        let first_id = assigner.assign(&mut first);
        let second_id = assigner.assign(&mut second);
        assert_ne!(first_id, second_id);
        assert_eq!(first.id, first_id);
        assert_eq!(first_id, content_id(&base_row(), 0));
        assert_eq!(second_id, content_id(&base_row(), 1));

        let mut rerun = RowIdAssigner::new();
        let mut again = base_row();
        assert_eq!(rerun.assign(&mut again), first_id);
    }

    #[test]
    fn account_id_wins_over_label_when_present() {
        let mut a = base_row();
        a.account_id = Some("account-uuid".into());
        let mut b = base_row();
        b.account_id = Some("account-uuid".into());
        b.account_label = "Renamed label".into();
        assert_eq!(content_id(&a, 0), content_id(&b, 0));
        let mut c = base_row();
        c.account_label = "Other label".into();
        assert_ne!(content_id(&a, 0), content_id(&c, 0));
    }
}
