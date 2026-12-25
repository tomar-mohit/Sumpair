//! Normalized transaction row and evidence wire model (`docs/DATA_MODEL.md` §1–§2).
//!
//! Wire format keeps money as signed integer minor units and enums as snake_case strings.

use serde::{Deserialize, Serialize};

/// Signed integer minor units (paise/cents). Never a float.
pub type Minor = i64;

/// What the source reported for the row. Independent of [`Disposition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    Success,
    Failed,
    Pending,
    Unknown,
}

/// What the engine decided for the row (`RECONCILIATION.md` §11, D-013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Posted,
    Merged,
    Dropped,
    CardSettlement,
    OwnTransfer,
    Unmatched,
    Warning,
}

impl Disposition {
    /// Whether this row belongs in the default export (`EXPORT.md` §2).
    /// `merged` and `dropped` rows remain inspectable through other rows' evidence only.
    pub fn is_surviving(self) -> bool {
        !matches!(self, Self::Merged | Self::Dropped)
    }
}

/// The kind of statement source a row came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Bank,
    Wrapper,
    Card,
    Manual,
    Generic,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bank => "bank",
            Self::Wrapper => "wrapper",
            Self::Card => "card",
            Self::Manual => "manual",
            Self::Generic => "generic",
        }
    }
}

/// Reference namespaces. Types are never interchangeable when matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefType {
    Utr,
    Rrn,
    BankRef,
    ProviderTxnId,
}

impl RefType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Utr => "utr",
            Self::Rrn => "rrn",
            Self::BankRef => "bank_ref",
            Self::ProviderTxnId => "provider_txn_id",
        }
    }
}

/// A typed, normalised reference extracted from a narration or statement column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRef {
    #[serde(rename = "type")]
    pub kind: RefType,
    pub value: String,
}

/// Kind of reconciliation decision an evidence record explains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Dedupe,
    MergeWrapper,
    Reversal,
    OwnTransfer,
    CardSettlement,
    Split,
    ManualLink,
    Warning,
    Filter,
}

impl EvidenceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dedupe => "dedupe",
            Self::MergeWrapper => "merge_wrapper",
            Self::Reversal => "reversal",
            Self::OwnTransfer => "own_transfer",
            Self::CardSettlement => "card_settlement",
            Self::Split => "split",
            Self::ManualLink => "manual_link",
            Self::Warning => "warning",
            Self::Filter => "filter",
        }
    }
}

/// Rule identifier recorded on an evidence record (`DATA_MODEL.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvidenceRule {
    #[serde(rename = "ref")]
    Ref,
    #[serde(rename = "exact")]
    Exact,
    #[serde(rename = "discount:marker+name")]
    DiscountMarkerName,
    #[serde(rename = "discount:marker")]
    DiscountMarker,
    #[serde(rename = "discount:name")]
    DiscountName,
    #[serde(rename = "reversal:ref")]
    ReversalRef,
    #[serde(rename = "own_transfer:ref")]
    OwnTransferRef,
    #[serde(rename = "own_transfer:amount+date")]
    OwnTransferAmountDate,
    #[serde(rename = "dedupe:txn")]
    DedupeTxn,
    #[serde(rename = "dedupe:date+amount")]
    DedupeDateAmount,
    #[serde(rename = "settlement:ref")]
    SettlementRef,
    #[serde(rename = "settlement:issuer+amount")]
    SettlementIssuerAmount,
    #[serde(rename = "settlement:marker+amount")]
    SettlementMarkerAmount,
    #[serde(rename = "settlement:partial")]
    SettlementPartial,
    #[serde(rename = "split")]
    Split,
    #[serde(rename = "manual_link")]
    ManualLink,
    #[serde(rename = "filter:date_window")]
    DateWindow,
}

impl EvidenceRule {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ref => "ref",
            Self::Exact => "exact",
            Self::DiscountMarkerName => "discount:marker+name",
            Self::DiscountMarker => "discount:marker",
            Self::DiscountName => "discount:name",
            Self::ReversalRef => "reversal:ref",
            Self::OwnTransferRef => "own_transfer:ref",
            Self::OwnTransferAmountDate => "own_transfer:amount+date",
            Self::DedupeTxn => "dedupe:txn",
            Self::DedupeDateAmount => "dedupe:date+amount",
            Self::SettlementRef => "settlement:ref",
            Self::SettlementIssuerAmount => "settlement:issuer+amount",
            Self::SettlementMarkerAmount => "settlement:marker+amount",
            Self::SettlementPartial => "settlement:partial",
            Self::Split => "split",
            Self::ManualLink => "manual_link",
            Self::DateWindow => "filter:date_window",
        }
    }
}

/// How strongly the engine believes an evidence record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// Which origin produced a row's category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CategorySource {
    User,
    Rule,
    Community,
    None,
}

/// Machine-readable explanation for a merge/drop/pair decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub kind: EvidenceKind,
    pub rule: EvidenceRule,
    pub related_ids: Vec<String>,
    pub detail: String,
    pub confidence: Confidence,
    pub engine_version: String,
    pub rule_version: String,
}

/// The single unit the engine operates on (`DATA_MODEL.md` §1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub schema_version: u32,

    pub date: String,
    /// Signed integer minor units once the sign is resolved; unsigned magnitude while
    /// `sign_inferred` is false (sign unknown, D-022).
    pub amount_minor: Minor,
    /// True when normalization resolved the sign (explicit source direction or running
    /// balance); false means sign unknown and excluded from confirmed totals (D-022).
    pub sign_inferred: bool,
    pub currency: String,

    pub description: String,
    pub payee: Option<String>,
    #[serde(default)]
    pub refs: Vec<TypedRef>,

    pub source: String,
    pub source_kind: SourceKind,
    pub source_file_id: String,
    pub source_file_label: Option<String>,
    pub adapter: String,
    /// Opaque per-install salted hash (D-017); `None` when the source gave no identifier
    /// (pairing disabled, fall back to `account_label` with a warning). Never exported; omitted
    /// from serialized JSON when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_key: Option<String>,
    pub account_id: Option<String>,
    pub account_label: String,
    pub balance_after_minor: Option<Minor>,

    pub source_status: SourceStatus,
    pub disposition: Disposition,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    #[serde(default)]
    pub warnings: Vec<String>,

    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_category_source")]
    pub category_source: CategorySource,
    pub merchant_hint: Option<String>,
    pub hint_source: Option<String>,

    pub session_id: String,
    #[serde(default)]
    pub edited: bool,
}

fn default_category_source() -> CategorySource {
    CategorySource::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposition_uses_review_rename() {
        assert_eq!(
            serde_json::to_string(&Disposition::Posted).unwrap(),
            "\"posted\""
        );
        assert_eq!(
            serde_json::to_string(&Disposition::CardSettlement).unwrap(),
            "\"card_settlement\""
        );
    }

    #[test]
    fn evidence_rules_keep_wire_names() {
        let cases = [
            (EvidenceRule::Ref, "\"ref\""),
            (EvidenceRule::DiscountMarkerName, "\"discount:marker+name\""),
            (EvidenceRule::ReversalRef, "\"reversal:ref\""),
            (
                EvidenceRule::OwnTransferAmountDate,
                "\"own_transfer:amount+date\"",
            ),
            (EvidenceRule::DedupeDateAmount, "\"dedupe:date+amount\""),
            (
                EvidenceRule::SettlementIssuerAmount,
                "\"settlement:issuer+amount\"",
            ),
            (
                EvidenceRule::SettlementMarkerAmount,
                "\"settlement:marker+amount\"",
            ),
            (EvidenceRule::SettlementPartial, "\"settlement:partial\""),
        ];
        for (rule, expected) in cases {
            assert_eq!(serde_json::to_string(&rule).unwrap(), expected);
            assert_eq!(format!("\"{}\"", rule.as_str()), expected);
        }
        assert_eq!(EvidenceKind::MergeWrapper.as_str(), "merge_wrapper");
        assert_eq!(EvidenceKind::CardSettlement.as_str(), "card_settlement");
        assert_eq!(EvidenceKind::Filter.as_str(), "filter");
        assert_eq!(EvidenceRule::DateWindow.as_str(), "filter:date_window");
        assert_eq!(
            serde_json::to_string(&EvidenceRule::DateWindow).unwrap(),
            "\"filter:date_window\""
        );
        assert!(Disposition::Posted.is_surviving());
        assert!(!Disposition::Merged.is_surviving());
        assert!(!Disposition::Dropped.is_surviving());
    }

    fn sample_row() -> Row {
        Row {
            id: "row-0001".into(),
            schema_version: 1,
            date: "2026-08-18".into(),
            amount_minor: -3000000,
            sign_inferred: true,
            currency: "INR".into(),
            description: "UPI-EXAMPLESHOP-000000000001".into(),
            payee: Some("Example Shop".into()),
            refs: vec![TypedRef {
                kind: RefType::Utr,
                value: "000000000001".into(),
            }],
            source: "HDFC".into(),
            source_kind: SourceKind::Bank,
            source_file_id: "input-1".into(),
            source_file_label: None,
            adapter: "hdfc_savings_pdf@1.0.0".into(),
            account_key: Some("opaque-test-key".into()),
            account_id: None,
            account_label: "HDFC savings".into(),
            balance_after_minor: Some(10221150),
            source_status: SourceStatus::Success,
            disposition: Disposition::Posted,
            evidence: vec![Evidence {
                kind: EvidenceKind::MergeWrapper,
                rule: EvidenceRule::Ref,
                related_ids: vec!["row-0001".into(), "row-0002".into()],
                detail: "shared UTR 000000000001, same sign, delta amount 0 minor units".into(),
                confidence: Confidence::High,
                engine_version: "0.0.0".into(),
                rule_version: "2026-01".into(),
            }],
            warnings: vec![],
            label: "Synthetic shop".into(),
            category: "Groceries".into(),
            category_source: CategorySource::User,
            merchant_hint: None,
            hint_source: None,
            session_id: "session-test".into(),
            edited: false,
        }
    }

    #[test]
    fn row_round_trips_through_json() {
        let row = sample_row();
        let json = serde_json::to_string(&row).unwrap();
        assert!(json.contains("\"amount_minor\":-3000000"));
        assert!(json.contains("\"type\":\"utr\""));
        let back: Row = serde_json::from_str(&json).unwrap();
        assert_eq!(row, back);
    }

    #[test]
    fn missing_account_key_deserializes_as_unresolved() {
        let mut value = serde_json::to_value(sample_row()).unwrap();
        value.as_object_mut().unwrap().remove("account_key");
        let back: Row = serde_json::from_value(value).unwrap();
        assert_eq!(back.account_key, None);
    }

    #[test]
    fn missing_enrichment_fields_default() {
        let mut value = serde_json::to_value(sample_row()).unwrap();
        let object = value.as_object_mut().unwrap();
        for key in [
            "label",
            "category",
            "category_source",
            "evidence",
            "warnings",
            "edited",
        ] {
            object.remove(key);
        }
        let back: Row = serde_json::from_value(value).unwrap();
        assert_eq!(back.label, "");
        assert_eq!(back.category, "");
        assert_eq!(back.category_source, CategorySource::None);
        assert!(back.evidence.is_empty());
        assert!(!back.edited);
    }
}
