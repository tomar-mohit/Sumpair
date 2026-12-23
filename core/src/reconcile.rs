//! In-memory reconciliation stages (`docs/RECONCILIATION.md` §3–§8).
//!
//! Stage order is correctness-critical (D-013): dedupe, merge wrappers, drop
//! reversals, pair own transfers, classify settlements, sort. Enrichment is not
//! part of this module yet. Every automatic drop/merge/pair records evidence.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::filter::DateWindow;
use crate::model::{
    Confidence, Disposition, Evidence, EvidenceKind, EvidenceRule, Minor, RefType, Row, SourceKind,
    SourceStatus, TypedRef,
};

/// A card statement's due total, supplied by the caller for settlement matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardStatementSummary {
    /// Opaque per-install account identity shared with the card rows.
    pub account_key: String,
    /// Issuer/payee label used for issuer-tier matching; never a card number.
    pub issuer: String,
    pub currency: String,
    /// Statement total due in positive minor units.
    pub total_minor: Minor,
    /// Due date as ISO `YYYY-MM-DD`.
    pub due_date: String,
    /// Card rows belonging to this statement (for evidence links).
    pub row_ids: Vec<String>,
    /// Typed refs appearing on payment rows in the card statement.
    pub payment_refs: Vec<TypedRef>,
}

/// Reconciliation inputs: normalized rows plus optional card statement summaries.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReconcileInput {
    pub rows: Vec<Row>,
    pub card_statements: Vec<CardStatementSummary>,
}

/// Configurable markers and windows. Windows are rule-versioned defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReconcileConfig {
    pub engine_version: String,
    pub rule_version: String,
    /// User-configured own-name fragments for own-transfer detection.
    pub own_names: Vec<String>,
    pub transfer_markers: Vec<String>,
    pub load_markers: Vec<String>,
    pub settlement_markers: Vec<String>,
    pub issuer_names: Vec<String>,
    pub discount_markers: Vec<String>,
    pub reversal_markers: Vec<String>,
    pub match_window_days: i64,
    pub settlement_window_days: i64,
    /// Optional inclusive ledger date window, applied at stage 6 (after matching).
    pub date_window: Option<DateWindow>,
}

impl Default for ReconcileConfig {
    fn default() -> Self {
        Self {
            engine_version: crate::ENGINE_VERSION.to_string(),
            rule_version: crate::RULE_VERSION.to_string(),
            own_names: Vec::new(),
            transfer_markers: words(&["IMPS", "NEFT", "UPI", "RTGS"]),
            load_markers: words(&[
                "WALLET LOAD",
                "WALLET TOP UP",
                "WALLET TOPUP",
                "WALLET TOP-UP",
                "TOP-UP",
                "TOP UP",
                "TOPUP",
                "LOAD MONEY",
            ]),
            settlement_markers: words(&[
                "CRED",
                "BILLPAY",
                "BILL PAY",
                "CARD BILL",
                "CARD PAYMENT",
                "AUTOPAY",
                "AUTO PAY",
            ]),
            issuer_names: Vec::new(),
            discount_markers: Vec::new(),
            reversal_markers: words(&["REVERSAL", "REVERSED", "REV-", "RVSL"]),
            match_window_days: 1,
            settlement_window_days: 5,
            date_window: None,
        }
    }
}

fn words(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// Result ledger with explicit row accounting (`rows_in == surviving + consumed + dropped`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconcileOutput {
    /// Surviving rows (`posted`, `card_settlement`, `own_transfer`, `unmatched`, `warning`).
    pub rows: Vec<Row>,
    /// Rows merged into a surviving target; retained with evidence for inspection.
    pub consumed: Vec<Row>,
    /// Duplicate/reversal rows removed from the ledger; retained with evidence.
    pub dropped: Vec<Row>,
}

impl ReconcileOutput {
    pub fn rows_in(&self) -> usize {
        self.rows.len() + self.consumed.len() + self.dropped.len()
    }

    pub fn surviving(&self) -> usize {
        self.rows.len()
    }
}

/// Run the deterministic reconciliation pipeline in the correctness-critical order.
pub fn reconcile(input: ReconcileInput, config: &ReconcileConfig) -> ReconcileOutput {
    let mut dropped = Vec::new();
    let rows = dedupe(input.rows, &mut dropped, config);

    let mut consumed = Vec::new();
    let rows = merge_wrappers(rows, &mut consumed, &input.card_statements, config);
    let rows = drop_reversals(rows, &mut dropped, config);

    let mut rows = rows;
    pair_own_transfers(&mut rows, config);
    classify_settlements(&mut rows, &input.card_statements, config);
    for row in &mut rows {
        if !row.sign_inferred && row.disposition == Disposition::Posted {
            add_warning(
                row,
                "sign unknown; row kept for review and excluded from confirmed totals",
            );
            row.disposition = Disposition::Warning;
        }
    }
    if let Some(window) = &config.date_window {
        let mut kept = Vec::with_capacity(rows.len());
        for mut row in rows {
            if window.contains(&row.date) {
                kept.push(row);
            } else {
                row.evidence.push(evidence(
                    config,
                    EvidenceKind::Filter,
                    EvidenceRule::DateWindow,
                    vec![row.id.clone()],
                    format!("outside requested date window ({})", window.label()),
                    Confidence::High,
                ));
                row.disposition = Disposition::Dropped;
                dropped.push(row);
            }
        }
        rows = kept;
    }
    rows.sort_by(|a, b| (&a.date, &a.id).cmp(&(&b.date, &b.id)));
    consumed.sort_by(|a, b| a.id.cmp(&b.id));
    dropped.sort_by(|a, b| a.id.cmp(&b.id));

    ReconcileOutput {
        rows,
        consumed,
        dropped,
    }
}

fn evidence(
    config: &ReconcileConfig,
    kind: EvidenceKind,
    rule: EvidenceRule,
    related_ids: Vec<String>,
    detail: String,
    confidence: Confidence,
) -> Evidence {
    Evidence {
        kind,
        rule,
        related_ids,
        detail,
        confidence,
        engine_version: config.engine_version.clone(),
        rule_version: config.rule_version.clone(),
    }
}

fn add_warning(row: &mut Row, message: &str) {
    if !row.warnings.iter().any(|existing| existing == message) {
        row.warnings.push(message.to_string());
    }
}

fn flag_warning(row: &mut Row) {
    if row.disposition == Disposition::Posted {
        row.disposition = Disposition::Warning;
    }
}

fn text_of(row: &Row) -> String {
    format!("{} {}", row.description, row.payee.as_deref().unwrap_or(""))
}

fn contains_any(text: &str, markers: &[String]) -> bool {
    let lowered = text.to_lowercase();
    markers.iter().any(|marker| {
        let marker = marker.trim();
        !marker.is_empty() && lowered.contains(&marker.to_lowercase())
    })
}

fn row_has_any(row: &Row, markers: &[String]) -> bool {
    contains_any(&text_of(row), markers)
}

fn signed(row: &Row) -> Option<i64> {
    row.sign_inferred.then_some(row.amount_minor)
}

fn known_nonzero(row: &Row) -> Option<i64> {
    signed(row).filter(|amount| *amount != 0)
}

fn account_identity(row: &Row) -> Option<&str> {
    row.account_key.as_deref().or(row.account_id.as_deref())
}

/// Different accounts require distinct opaque identities; display labels never qualify.
fn distinct_accounts(a: &Row, b: &Row) -> bool {
    match (account_identity(a), account_identity(b)) {
        (Some(left), Some(right)) => left != right,
        _ => false,
    }
}

/// Guard 2 scope (D-020): different account when identities exist, else different source.
fn different_source_or_account(a: &Row, b: &Row) -> bool {
    match (account_identity(a), account_identity(b)) {
        (Some(left), Some(right)) => left != right,
        _ => !a.source.eq_ignore_ascii_case(&b.source),
    }
}

fn share_ref_slices(left: &[TypedRef], right: &[TypedRef]) -> bool {
    left.iter().any(|a| {
        !a.value.trim().is_empty()
            && right
                .iter()
                .any(|b| a.kind == b.kind && a.value.eq_ignore_ascii_case(b.value.trim()))
    })
}

fn share_ref(a: &Row, b: &Row) -> bool {
    share_ref_slices(&a.refs, &b.refs)
}

fn refs_conflict(a: &Row, b: &Row) -> bool {
    !a.refs.is_empty() && !b.refs.is_empty() && !share_ref(a, b)
}

fn parse_date(value: &str) -> Option<i64> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u32>().ok()?;
    let day = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if day == 0 || day > max_day {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month as i64;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn date_diff(a: &Row, b: &Row) -> Option<i64> {
    Some((parse_date(&a.date)? - parse_date(&b.date)?).abs())
}

fn within_days(a: &Row, b: &Row, days: i64) -> bool {
    date_diff(a, b).is_some_and(|diff| diff <= days)
}

fn date_strings_within(left: &str, right: &str, days: i64) -> Option<i64> {
    let diff = (parse_date(left)? - parse_date(right)?).abs();
    (diff <= days).then_some(diff)
}

// ---------------------------------------------------------------------------
// 1. Dedupe
// ---------------------------------------------------------------------------

fn status_rank(status: SourceStatus) -> u8 {
    match status {
        SourceStatus::Success => 0,
        SourceStatus::Pending => 1,
        SourceStatus::Unknown => 2,
        SourceStatus::Failed => 3,
    }
}

fn duplicate_rule(
    claim: &Row,
    candidate: &Row,
) -> Option<(EvidenceRule, Confidence, &'static str)> {
    if claim.id == candidate.id {
        return Some((
            EvidenceRule::DedupeTxn,
            Confidence::High,
            "same content id on re-import",
        ));
    }

    let same_source = claim.source.eq_ignore_ascii_case(&candidate.source);
    let same_currency = claim.currency.eq_ignore_ascii_case(&candidate.currency);
    if !same_currency {
        return None;
    }
    let claims_manual =
        claim.source_kind != SourceKind::Manual && candidate.source_kind == SourceKind::Manual;

    let provider_ref = claim.refs.iter().any(|a| {
        a.kind == RefType::ProviderTxnId
            && !a.value.trim().is_empty()
            && candidate.refs.iter().any(|b| {
                b.kind == RefType::ProviderTxnId && a.value.eq_ignore_ascii_case(b.value.trim())
            })
    });
    if provider_ref && (same_source || claims_manual) {
        return Some((
            EvidenceRule::DedupeTxn,
            Confidence::High,
            "same provider transaction id",
        ));
    }

    let same_date_amount = claim.date == candidate.date
        && claim.amount_minor == candidate.amount_minor
        && claim.sign_inferred == candidate.sign_inferred
        && ((same_source && claim.source_file_id != candidate.source_file_id) || claims_manual);
    if same_date_amount {
        return Some((
            EvidenceRule::DedupeDateAmount,
            Confidence::Medium,
            "same date and amount across overlapping export or manual entry",
        ));
    }

    None
}

fn dedupe(rows: Vec<Row>, dropped: &mut Vec<Row>, config: &ReconcileConfig) -> Vec<Row> {
    let mut kept: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    let mut order: Vec<usize> = (0..kept.len()).collect();
    order.sort_by(|&a, &b| {
        let left = kept[a].as_ref().expect("row exists");
        let right = kept[b].as_ref().expect("row exists");
        let left_manual = left.source_kind == SourceKind::Manual;
        let right_manual = right.source_kind == SourceKind::Manual;
        (left_manual, status_rank(left.source_status), &left.id).cmp(&(
            right_manual,
            status_rank(right.source_status),
            &right.id,
        ))
    });

    let mut matched = vec![false; kept.len()];
    for index in order {
        if kept[index].is_none() || matched[index] {
            continue;
        }
        // One-to-one per overlapping export: a claim can cancel at most one row
        // from each other file (manual entries count as their own file).
        let mut claimed_files = BTreeSet::new();
        for other in 0..kept.len() {
            if other == index || kept[other].is_none() || matched[other] {
                continue;
            }
            let (rule, candidate_file) = {
                let claim = kept[index].as_ref().expect("claim row exists");
                let candidate = kept[other].as_ref().expect("candidate row exists");
                (
                    duplicate_rule(claim, candidate),
                    candidate.source_file_id.clone(),
                )
            };
            if claimed_files.contains(&candidate_file) {
                continue;
            }
            if let Some((rule, confidence, detail)) = rule {
                let claim_id = kept[index].as_ref().expect("claim row exists").id.clone();
                let Some(mut row) = kept[other].take() else {
                    continue;
                };
                let candidate_id = row.id.clone();
                row.disposition = Disposition::Dropped;
                row.evidence.push(evidence(
                    config,
                    EvidenceKind::Dedupe,
                    rule,
                    vec![claim_id, candidate_id],
                    detail.to_string(),
                    confidence,
                ));
                dropped.push(row);
                claimed_files.insert(candidate_file);
                matched[index] = true;
                matched[other] = true;
            }
        }
    }

    kept.into_iter().flatten().collect()
}

// ---------------------------------------------------------------------------
// 2. Merge wrappers (D-013 / D-020 guards)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeTier {
    Ref,
    Exact,
    DiscountMarkerName,
    DiscountMarker,
    DiscountName,
}

impl MergeTier {
    const ORDER: [MergeTier; 5] = [
        MergeTier::Ref,
        MergeTier::Exact,
        MergeTier::DiscountMarkerName,
        MergeTier::DiscountMarker,
        MergeTier::DiscountName,
    ];

    fn rule(self) -> EvidenceRule {
        match self {
            Self::Ref => EvidenceRule::Ref,
            Self::Exact => EvidenceRule::Exact,
            Self::DiscountMarkerName => EvidenceRule::DiscountMarkerName,
            Self::DiscountMarker => EvidenceRule::DiscountMarker,
            Self::DiscountName => EvidenceRule::DiscountName,
        }
    }

    fn confidence(self) -> Confidence {
        match self {
            Self::Ref | Self::Exact | Self::DiscountMarkerName => Confidence::High,
            Self::DiscountMarker => Confidence::Medium,
            Self::DiscountName => Confidence::Low,
        }
    }
}

fn settlement_signal(
    row: &Row,
    config: &ReconcileConfig,
    summaries: &[CardStatementSummary],
) -> bool {
    if row_has_any(row, &config.settlement_markers) || row_has_any(row, &config.issuer_names) {
        return true;
    }
    let text = text_of(row);
    summaries.iter().any(|summary| {
        !summary.issuer.trim().is_empty()
            && text
                .to_lowercase()
                .contains(&summary.issuer.trim().to_lowercase())
    })
}

fn load_claim_guard(target: &Row, rows: &[Row]) -> bool {
    let Some(target_amount) = known_nonzero(target) else {
        return false;
    };
    rows.iter().any(|other| {
        if other.id == target.id
            || other.source_kind == SourceKind::Wrapper
            || matches!(
                other.disposition,
                Disposition::Dropped | Disposition::Merged
            )
        {
            return false;
        }
        let Some(other_amount) = known_nonzero(other) else {
            return false;
        };
        (target_amount < 0) != (other_amount < 0)
            && share_ref(target, other)
            && different_source_or_account(target, other)
    })
}

fn target_is_reserved(
    target: &Row,
    rows: &[Row],
    config: &ReconcileConfig,
    summaries: &[CardStatementSummary],
) -> bool {
    if target.source_kind == SourceKind::Card {
        return false;
    }
    if target.source_kind != SourceKind::Bank {
        return true;
    }
    row_has_any(target, &config.load_markers)
        || settlement_signal(target, config, summaries)
        || load_claim_guard(target, rows)
}

fn names_match(wrapper: &Row, target: &Row) -> bool {
    let Some(payee) = wrapper
        .payee
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return false;
    };
    if let Some(target_payee) = target.payee.as_deref().map(str::trim) {
        if target_payee.eq_ignore_ascii_case(payee) {
            return true;
        }
    }
    target
        .description
        .to_lowercase()
        .contains(&payee.to_lowercase())
}

/// Returns a score `(bank/card rank, gap, date diff, target id)` for the tier.
fn merge_candidate(
    tier: MergeTier,
    wrapper: &Row,
    target: &Row,
    config: &ReconcileConfig,
) -> Option<(u8, u64, i64, String)> {
    if !wrapper.currency.eq_ignore_ascii_case(&target.currency) {
        return None;
    }
    let wrapper_amount = known_nonzero(wrapper)?;
    let target_amount = known_nonzero(target)?;
    let kind_rank = if target.source_kind == SourceKind::Bank {
        0
    } else if target.source_kind == SourceKind::Card {
        1
    } else {
        return None;
    };
    let date_diff = date_diff(wrapper, target)?;

    match tier {
        MergeTier::Ref => {
            if wrapper_amount != target_amount || !share_ref(wrapper, target) {
                return None;
            }
            Some((kind_rank, 0, date_diff, target.id.clone()))
        }
        MergeTier::Exact => {
            if wrapper_amount != target_amount
                || date_diff > config.match_window_days
                || refs_conflict(wrapper, target)
            {
                return None;
            }
            Some((kind_rank, 0, date_diff, target.id.clone()))
        }
        MergeTier::DiscountMarkerName | MergeTier::DiscountMarker | MergeTier::DiscountName => {
            if wrapper_amount >= 0 || target_amount >= 0 || date_diff > config.match_window_days {
                return None;
            }
            let face = wrapper_amount.unsigned_abs();
            let charged = target_amount.unsigned_abs();
            if charged >= face || charged.saturating_mul(2) < face {
                return None;
            }
            let marker = row_has_any(target, &config.discount_markers);
            let name = names_match(wrapper, target);
            let applies = match tier {
                MergeTier::DiscountMarkerName => marker && name,
                MergeTier::DiscountMarker => marker,
                MergeTier::DiscountName => name,
                _ => false,
            };
            applies.then(|| (kind_rank, face - charged, date_diff, target.id.clone()))
        }
    }
}

fn merge_detail(tier: MergeTier, wrapper: &Row, target: &Row) -> String {
    let target_kind = if target.source_kind == SourceKind::Card {
        "card"
    } else {
        "bank"
    };
    match tier {
        MergeTier::Ref => format!(
            "shared typed reference, same sign, amount {} minor units, target {target_kind}",
            wrapper.amount_minor
        ),
        MergeTier::Exact => format!(
            "same sign and amount {} minor units within date window, target {target_kind}",
            wrapper.amount_minor
        ),
        MergeTier::DiscountMarkerName | MergeTier::DiscountMarker | MergeTier::DiscountName => {
            format!(
                "discount tier claimed: wrapper face {} vs {} charged {} minor units",
                wrapper.amount_minor, target_kind, target.amount_minor
            )
        }
    }
}

fn merge_wrappers(
    rows: Vec<Row>,
    consumed: &mut Vec<Row>,
    summaries: &[CardStatementSummary],
    config: &ReconcileConfig,
) -> Vec<Row> {
    let mut rows = rows;
    let mut wrapper_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.source_kind == SourceKind::Wrapper)
        .map(|row| row.id.clone())
        .collect();
    wrapper_ids.sort();

    let reserved: BTreeSet<String> = rows
        .iter()
        .filter(|row| {
            matches!(row.source_kind, SourceKind::Bank | SourceKind::Card)
                && !matches!(row.disposition, Disposition::Dropped | Disposition::Merged)
        })
        .filter(|row| target_is_reserved(row, &rows, config, summaries))
        .map(|row| row.id.clone())
        .collect();

    let mut claimed_wrappers = BTreeSet::new();
    let mut claimed_targets = BTreeSet::new();

    for tier in MergeTier::ORDER {
        for wrapper_id in &wrapper_ids {
            if claimed_wrappers.contains(wrapper_id) {
                continue;
            }
            let Some(wrapper) = rows.iter().find(|row| &row.id == wrapper_id).cloned() else {
                continue;
            };
            if known_nonzero(&wrapper).is_none() {
                continue;
            }
            let mut best: Option<(u8, u64, i64, String, String)> = None;
            for target in &rows {
                if target.id == wrapper.id
                    || claimed_targets.contains(&target.id)
                    || reserved.contains(&target.id)
                    || matches!(
                        target.disposition,
                        Disposition::Dropped | Disposition::Merged
                    )
                {
                    continue;
                }
                if let Some((kind_rank, gap, diff, target_id)) =
                    merge_candidate(tier, &wrapper, target, config)
                {
                    let key = (kind_rank, gap, diff, target_id.clone(), target.id.clone());
                    let better = match &best {
                        None => true,
                        Some(current) => {
                            (key.0, key.1, key.2, &key.3)
                                < (current.0, current.1, current.2, &current.3)
                        }
                    };
                    if better {
                        best = Some(key);
                    }
                }
            }
            let Some((_, _, _, _, target_id)) = best else {
                continue;
            };
            let Some(target) = rows.iter().find(|row| row.id == target_id).cloned() else {
                continue;
            };
            let related = vec![wrapper.id.clone(), target.id.clone()];
            let merge_evidence = evidence(
                config,
                EvidenceKind::MergeWrapper,
                tier.rule(),
                related,
                merge_detail(tier, &wrapper, &target),
                tier.confidence(),
            );
            claimed_wrappers.insert(wrapper.id.clone());
            claimed_targets.insert(target.id.clone());
            if let Some(row) = rows.iter_mut().find(|row| row.id == wrapper.id) {
                row.disposition = Disposition::Merged;
                row.evidence.push(merge_evidence.clone());
            }
            if let Some(row) = rows.iter_mut().find(|row| row.id == target.id) {
                row.evidence.push(merge_evidence);
            }
        }
    }

    let mut kept = Vec::new();
    for mut row in rows {
        if claimed_wrappers.contains(&row.id) {
            consumed.push(row);
        } else {
            if row.source_kind == SourceKind::Wrapper
                && !matches!(row.disposition, Disposition::Dropped | Disposition::Merged)
            {
                if row.disposition == Disposition::Posted {
                    row.disposition = if row.sign_inferred {
                        Disposition::Unmatched
                    } else {
                        Disposition::Warning
                    };
                }
                add_warning(
                    &mut row,
                    "wrapper row not matched to a bank or card row; kept for review",
                );
            }
            kept.push(row);
        }
    }
    kept
}

// ---------------------------------------------------------------------------
// 3. Drop reversals
// ---------------------------------------------------------------------------

fn is_reversal(row: &Row, config: &ReconcileConfig) -> bool {
    row.source_kind == SourceKind::Bank && row_has_any(row, &config.reversal_markers)
}

fn same_bank_account(left: &Row, right: &Row) -> bool {
    if !left.source.eq_ignore_ascii_case(&right.source) {
        return false;
    }
    match (account_identity(left), account_identity(right)) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn drop_reversals(rows: Vec<Row>, dropped: &mut Vec<Row>, config: &ReconcileConfig) -> Vec<Row> {
    let mut kept: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    let mut reversals: Vec<usize> = (0..kept.len())
        .filter(|&index| {
            kept[index]
                .as_ref()
                .is_some_and(|row| is_reversal(row, config) && known_nonzero(row).is_some())
        })
        .collect();
    reversals.sort_by(|&a, &b| {
        let left = kept[a].as_ref().expect("reversal row");
        let right = kept[b].as_ref().expect("reversal row");
        (&left.date, &left.id).cmp(&(&right.date, &right.id))
    });

    for rev_index in reversals {
        let Some(rev) = kept[rev_index].as_ref().cloned() else {
            continue;
        };
        let Some(rev_amount) = known_nonzero(&rev) else {
            continue;
        };
        let mut best: Option<(i64, String, usize)> = None;
        let mut partial_candidates = Vec::new();
        for (index, slot) in kept.iter().enumerate() {
            if index == rev_index {
                continue;
            }
            let Some(original) = slot.as_ref() else {
                continue;
            };
            if original.source_kind != SourceKind::Bank || is_reversal(original, config) {
                continue;
            }
            let Some(original_amount) = known_nonzero(original) else {
                continue;
            };
            if original_amount.signum() == rev_amount.signum()
                || !same_bank_account(original, &rev)
                || !share_ref(original, &rev)
                || !original.currency.eq_ignore_ascii_case(&rev.currency)
            {
                continue;
            }
            if original_amount == -rev_amount {
                let diff = date_diff(original, &rev).unwrap_or(i64::MAX);
                let key = (diff, original.id.clone(), index);
                let better = match &best {
                    None => true,
                    Some(current) => (key.0, &key.1) < (current.0, &current.1),
                };
                if better {
                    best = Some(key);
                }
            } else if rev_amount.unsigned_abs() < original_amount.unsigned_abs() {
                partial_candidates.push(index);
            }
        }

        if let Some((_, _, original_index)) = best {
            let original = kept[original_index].take().expect("original exists");
            let mut rev_row = kept[rev_index].take().expect("reversal exists");
            let related = vec![original.id.clone(), rev_row.id.clone()];
            let reversal_evidence = evidence(
                config,
                EvidenceKind::Reversal,
                EvidenceRule::ReversalRef,
                related,
                format!(
                    "full reversal matched by shared reference and opposite amount {} minor units",
                    rev_amount.unsigned_abs()
                ),
                Confidence::High,
            );
            let mut original_row = original;
            original_row.disposition = Disposition::Dropped;
            original_row.evidence.push(reversal_evidence.clone());
            rev_row.disposition = Disposition::Dropped;
            rev_row.evidence.push(reversal_evidence);
            dropped.push(original_row);
            dropped.push(rev_row);
        } else if let Some(rev_row) = kept[rev_index].as_mut() {
            if partial_candidates.is_empty() {
                add_warning(
                    rev_row,
                    "reversal with no matching original; kept for review",
                );
            } else {
                add_warning(
                    rev_row,
                    "partial reversal/refund requires review; no rows were dropped",
                );
            }
            flag_warning(rev_row);
            let message = if partial_candidates.is_empty() {
                "possible partial reversal candidate requires review"
            } else {
                "possible partial reversal/refund against this row requires review"
            };
            for index in partial_candidates {
                if let Some(row) = kept[index].as_mut() {
                    add_warning(row, message);
                    flag_warning(row);
                }
            }
        }
    }

    kept.into_iter().flatten().collect()
}

// ---------------------------------------------------------------------------
// 4. Own transfers
// ---------------------------------------------------------------------------

fn transfer_eligible(row: &Row) -> bool {
    row.disposition == Disposition::Posted
        && !matches!(row.source_kind, SourceKind::Wrapper | SourceKind::Card)
        && known_nonzero(row).is_some()
}

fn own_name_candidate(row: &Row, config: &ReconcileConfig) -> bool {
    if config.own_names.is_empty() || !row_has_any(row, &config.transfer_markers) {
        return false;
    }
    let text = text_of(row);
    contains_any(&text, &config.own_names)
}

fn own_transfer_candidate(row: &Row, config: &ReconcileConfig) -> bool {
    transfer_eligible(row)
        && (own_name_candidate(row, config) || row_has_any(row, &config.load_markers))
}

fn pair_own_transfers(rows: &mut [Row], config: &ReconcileConfig) {
    let eligible: Vec<bool> = rows.iter().map(transfer_eligible).collect();
    let candidate: Vec<bool> = rows
        .iter()
        .map(|row| own_transfer_candidate(row, config))
        .collect();
    let own_candidate: Vec<bool> = rows
        .iter()
        .map(|row| transfer_eligible(row) && own_name_candidate(row, config))
        .collect();
    let mut used = vec![false; rows.len()];

    for tier_ref in [true, false] {
        for i in 0..rows.len() {
            if used[i]
                || if tier_ref {
                    !eligible[i]
                } else {
                    !own_candidate[i]
                }
            {
                continue;
            }
            let Some(amount_i) = known_nonzero(&rows[i]) else {
                continue;
            };
            let mut best: Option<(i64, String, usize)> = None;
            for j in 0..rows.len() {
                if i == j
                    || used[j]
                    || if tier_ref {
                        !eligible[j]
                    } else {
                        !own_candidate[j]
                    }
                {
                    continue;
                }
                let Some(amount_j) = known_nonzero(&rows[j]) else {
                    continue;
                };
                if amount_i == -amount_j
                    && rows[i].currency.eq_ignore_ascii_case(&rows[j].currency)
                    && distinct_accounts(&rows[i], &rows[j])
                    && if tier_ref {
                        share_ref(&rows[i], &rows[j])
                    } else {
                        within_days(&rows[i], &rows[j], config.match_window_days)
                    }
                {
                    let diff = date_diff(&rows[i], &rows[j]).unwrap_or(i64::MAX);
                    let key = (diff, rows[j].id.clone(), j);
                    let better = match &best {
                        None => true,
                        Some(current) => (key.0, &key.1) < (current.0, &current.1),
                    };
                    if better {
                        best = Some(key);
                    }
                }
            }
            if let Some((_, _, j)) = best {
                used[i] = true;
                used[j] = true;
                let related = vec![rows[i].id.clone(), rows[j].id.clone()];
                let (rule, confidence, detail) = if tier_ref {
                    (
                        EvidenceRule::OwnTransferRef,
                        Confidence::High,
                        format!(
                            "opposite amounts {} minor units on distinct accounts with shared reference",
                            amount_i.unsigned_abs()
                        ),
                    )
                } else {
                    (
                        EvidenceRule::OwnTransferAmountDate,
                        Confidence::Medium,
                        format!(
                            "opposite amounts {} minor units on distinct accounts within date window",
                            amount_i.unsigned_abs()
                        ),
                    )
                };
                let evidence_record = evidence(
                    config,
                    EvidenceKind::OwnTransfer,
                    rule,
                    related,
                    detail,
                    confidence,
                );
                for index in [i, j] {
                    rows[index].disposition = Disposition::OwnTransfer;
                    rows[index].evidence.push(evidence_record.clone());
                }
            }
        }
    }

    for index in 0..rows.len() {
        if candidate[index] && !used[index] {
            add_warning(
                &mut rows[index],
                "unpaired own-transfer candidate; manual review required",
            );
            flag_warning(&mut rows[index]);
        }
    }
}

// ---------------------------------------------------------------------------
// 5. Card-bill settlements (D-019)
// ---------------------------------------------------------------------------

fn eligible_settlement(row: &Row) -> bool {
    row.source_kind == SourceKind::Bank
        && row.disposition == Disposition::Posted
        && known_nonzero(row).is_some_and(|amount| amount < 0)
}

fn payment_ref_match(row: &Row, summary: &CardStatementSummary) -> bool {
    share_ref_slices(&row.refs, &summary.payment_refs)
}

fn settlement_related(bank: &Row, summary: &CardStatementSummary) -> Vec<String> {
    let mut related = vec![bank.id.clone()];
    for id in &summary.row_ids {
        if !related.contains(id) {
            related.push(id.clone());
        }
    }
    related
}

fn find_partial_subsets(candidates: &[usize], rows: &[Row], target: i64) -> Vec<Vec<usize>> {
    fn search(
        pos: usize,
        remaining: i64,
        chosen: &mut Vec<usize>,
        candidates: &[usize],
        amounts: &[i64],
        solutions: &mut Vec<Vec<usize>>,
    ) {
        if remaining == 0 {
            if chosen.len() >= 2 && solutions.len() < 2 {
                solutions.push(chosen.clone());
            }
            return;
        }
        if pos >= candidates.len() || remaining < 0 || solutions.len() >= 2 {
            return;
        }
        if amounts[pos] <= remaining {
            chosen.push(candidates[pos]);
            search(
                pos + 1,
                remaining - amounts[pos],
                chosen,
                candidates,
                amounts,
                solutions,
            );
            chosen.pop();
        }
        search(pos + 1, remaining, chosen, candidates, amounts, solutions);
    }

    if candidates.len() < 2 || candidates.len() > 16 {
        return Vec::new();
    }
    let amounts: Vec<i64> = candidates
        .iter()
        .map(|&index| rows[index].amount_minor.unsigned_abs() as i64)
        .collect();
    let mut solutions = Vec::new();
    let mut chosen = Vec::new();
    search(0, target, &mut chosen, candidates, &amounts, &mut solutions);
    solutions
}

fn classify_settlements(
    rows: &mut [Row],
    summaries: &[CardStatementSummary],
    config: &ReconcileConfig,
) {
    let mut claimed_banks = BTreeSet::new();
    let mut settled_summaries = BTreeSet::new();

    // Tier 1: shared typed ref with a card-statement payment row.
    let mut indices: Vec<usize> = (0..rows.len())
        .filter(|&i| eligible_settlement(&rows[i]))
        .collect();
    indices.sort_by(|&a, &b| (&rows[a].date, &rows[a].id).cmp(&(&rows[b].date, &rows[b].id)));
    for index in indices.iter().copied() {
        if claimed_banks.contains(&rows[index].id) {
            continue;
        }
        let matches: Vec<usize> = summaries
            .iter()
            .enumerate()
            .filter(|(summary_index, summary)| {
                !settled_summaries.contains(summary_index)
                    && summary.currency.eq_ignore_ascii_case(&rows[index].currency)
                    && payment_ref_match(&rows[index], summary)
            })
            .map(|(summary_index, _)| summary_index)
            .collect();
        if matches.len() == 1 {
            let summary_index = matches[0];
            let summary = &summaries[summary_index];
            let related = settlement_related(&rows[index], summary);
            let record = evidence(
                config,
                EvidenceKind::CardSettlement,
                EvidenceRule::SettlementRef,
                related,
                format!(
                    "shared payment reference matches card statement {} total {} minor units",
                    summary.account_key, summary.total_minor
                ),
                Confidence::High,
            );
            rows[index].disposition = Disposition::CardSettlement;
            rows[index].evidence.push(record);
            claimed_banks.insert(rows[index].id.clone());
            settled_summaries.insert(summary_index);
        } else if matches.len() > 1 {
            add_warning(
                &mut rows[index],
                "settlement reference matches multiple card statements; left for review",
            );
            flag_warning(&mut rows[index]);
        }
    }

    // Tier 2: debit to the issuer matching a statement total within the due window.
    for index in indices.iter().copied() {
        if claimed_banks.contains(&rows[index].id) {
            continue;
        }
        let amount = rows[index].amount_minor.unsigned_abs() as i64;
        let matches: Vec<usize> = summaries
            .iter()
            .enumerate()
            .filter(|(summary_index, summary)| {
                if settled_summaries.contains(summary_index)
                    || !summary.currency.eq_ignore_ascii_case(&rows[index].currency)
                    || summary.total_minor != amount
                {
                    return false;
                }
                if date_strings_within(
                    &rows[index].date,
                    &summary.due_date,
                    config.settlement_window_days,
                )
                .is_none()
                {
                    return false;
                }
                let text = text_of(&rows[index]);
                (!summary.issuer.trim().is_empty()
                    && text
                        .to_lowercase()
                        .contains(&summary.issuer.trim().to_lowercase()))
                    || row_has_any(&rows[index], &config.issuer_names)
            })
            .map(|(summary_index, _)| summary_index)
            .collect();
        if matches.len() == 1 {
            let summary_index = matches[0];
            let summary = &summaries[summary_index];
            let related = settlement_related(&rows[index], summary);
            let record = evidence(
                config,
                EvidenceKind::CardSettlement,
                EvidenceRule::SettlementIssuerAmount,
                related,
                format!(
                    "issuer debit matches card statement {} total {} minor units within due window",
                    summary.account_key, summary.total_minor
                ),
                Confidence::High,
            );
            rows[index].disposition = Disposition::CardSettlement;
            rows[index].evidence.push(record);
            claimed_banks.insert(rows[index].id.clone());
            settled_summaries.insert(summary_index);
        } else if matches.len() > 1 {
            add_warning(
                &mut rows[index],
                "issuer/amount matches multiple card statements; left for review",
            );
            flag_warning(&mut rows[index]);
        }
    }

    // Tier 3: settlement marker + exact total within the due window.
    for index in indices.iter().copied() {
        if claimed_banks.contains(&rows[index].id) {
            continue;
        }
        if !row_has_any(&rows[index], &config.settlement_markers) {
            continue;
        }
        let amount = rows[index].amount_minor.unsigned_abs() as i64;
        let matches: Vec<usize> = summaries
            .iter()
            .enumerate()
            .filter(|(summary_index, summary)| {
                !settled_summaries.contains(summary_index)
                    && summary.currency.eq_ignore_ascii_case(&rows[index].currency)
                    && summary.total_minor == amount
                    && date_strings_within(
                        &rows[index].date,
                        &summary.due_date,
                        config.settlement_window_days,
                    )
                    .is_some()
            })
            .map(|(summary_index, _)| summary_index)
            .collect();
        if matches.len() == 1 {
            let summary_index = matches[0];
            let summary = &summaries[summary_index];
            let related = settlement_related(&rows[index], summary);
            let record = evidence(
                config,
                EvidenceKind::CardSettlement,
                EvidenceRule::SettlementMarkerAmount,
                related,
                format!(
                    "settlement marker and exact total {} minor units match card statement {} within due window",
                    summary.total_minor, summary.account_key
                ),
                Confidence::Medium,
            );
            rows[index].disposition = Disposition::CardSettlement;
            rows[index].evidence.push(record);
            claimed_banks.insert(rows[index].id.clone());
            settled_summaries.insert(summary_index);
        } else if matches.len() > 1 {
            add_warning(
                &mut rows[index],
                "settlement marker/amount matches multiple card statements; left for review",
            );
            flag_warning(&mut rows[index]);
        }
    }

    // Tier 4: several bank debits in the window sum to one card total.
    loop {
        let unclaimed: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&index| {
                !claimed_banks.contains(&rows[index].id)
                    && rows[index].disposition == Disposition::Posted
            })
            .collect();
        let mut all_matches = Vec::new();
        for (summary_index, summary) in summaries.iter().enumerate() {
            if settled_summaries.contains(&summary_index)
                || summary.total_minor <= 0
                || summary.currency.is_empty()
            {
                continue;
            }
            let candidates: Vec<usize> = unclaimed
                .iter()
                .copied()
                .filter(|&index| {
                    let row = &rows[index];
                    if !row.currency.eq_ignore_ascii_case(&summary.currency)
                        || date_strings_within(
                            &row.date,
                            &summary.due_date,
                            config.settlement_window_days,
                        )
                        .is_none()
                    {
                        return false;
                    }
                    row_has_any(row, &config.settlement_markers)
                        || row_has_any(row, &config.issuer_names)
                        || (!summary.issuer.trim().is_empty()
                            && text_of(row)
                                .to_lowercase()
                                .contains(&summary.issuer.trim().to_lowercase()))
                })
                .filter(|&index| {
                    rows[index].amount_minor.unsigned_abs() as i64 <= summary.total_minor
                })
                .collect();
            for subset in find_partial_subsets(&candidates, rows, summary.total_minor) {
                all_matches.push((summary_index, subset));
            }
        }
        if all_matches.is_empty() {
            break;
        }
        if all_matches.len() > 1 {
            for (summary_index, subset) in &all_matches {
                let summary = &summaries[*summary_index];
                for &index in subset {
                    add_warning(
                        &mut rows[index],
                        &format!(
                            "ambiguous partial settlement candidate for card statement {}; left for review",
                            summary.account_key
                        ),
                    );
                    flag_warning(&mut rows[index]);
                }
            }
            break;
        }
        let (summary_index, subset) = all_matches.remove(0);
        let summary = &summaries[summary_index];
        let subset_ids: Vec<String> = subset.iter().map(|&index| rows[index].id.clone()).collect();
        let mut related = subset_ids.clone();
        for id in &summary.row_ids {
            if !related.contains(id) {
                related.push(id.clone());
            }
        }
        let record = evidence(
            config,
            EvidenceKind::CardSettlement,
            EvidenceRule::SettlementPartial,
            related,
            format!(
                "{} bank debits in due window sum exactly to card statement {} total {} minor units",
                subset.len(),
                summary.account_key,
                summary.total_minor
            ),
            Confidence::Medium,
        );
        for &index in &subset {
            rows[index].disposition = Disposition::CardSettlement;
            rows[index].evidence.push(record.clone());
            claimed_banks.insert(rows[index].id.clone());
        }
        settled_summaries.insert(summary_index);
    }

    // Anything that looks like a card-bill debit but stayed unclassified is visible.
    for index in indices {
        if rows[index].disposition != Disposition::Posted {
            continue;
        }
        let bank_issuer_hit = rows[index].refs.is_empty()
            && summaries.iter().any(|summary| {
                !summary.issuer.trim().is_empty()
                    && text_of(&rows[index])
                        .to_lowercase()
                        .contains(&summary.issuer.trim().to_lowercase())
            });
        if row_has_any(&rows[index], &config.settlement_markers)
            || row_has_any(&rows[index], &config.issuer_names)
            || bank_issuer_hit
        {
            add_warning(
                &mut rows[index],
                "settlement-looking debit could not be uniquely matched to a card statement; kept for review",
            );
            flag_warning(&mut rows[index]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_arithmetic_handles_leap_days() {
        assert_eq!(parse_date("2024-02-29"), Some(days_from_civil(2024, 2, 29)));
        assert_eq!(parse_date("2023-02-29"), None);
        assert_eq!(
            parse_date("2024-03-01").unwrap() - parse_date("2024-02-28").unwrap(),
            2
        );
    }

    #[test]
    fn marker_matching_is_case_insensitive() {
        assert!(contains_any(
            "Wallet Top-Up",
            &ReconcileConfig::default().load_markers
        ));
        assert!(!contains_any("Card payment", &words(&["CRED"])));
    }
}
