# Export

> Status: Phase 0 baseline implemented (`core/src/export.rs`; D-024), target mappings
> implemented (`core/src/targets.rs`; D-027), and committed-session ledger export wired through
> `Service`/FFI (`core/src/service.rs`, `ffi/`; D-028). Defines the canonical ledger export
> contract and target mappings. The row itself is defined in [`DATA_MODEL.md`](DATA_MODEL.md) §1; this doc is
> its projection and the rules for which rows appear.

## 1. Canonical ledger export

The export is a projection of **surviving rows** in stable order. It is derived from the stored
rows, never a separate re-derivation from source files.

Minimum fields projected per row:

| Field | Source |
|---|---|
| `id`, `schema_version`, `session_id` | row |
| `date`, `amount_minor`, `sign_inferred`, `currency` | row (bank-authoritative; never rewritten by wrappers) |
| `description`, `payee` | row |
| `label`, `category`, `category_source` | row (enrichment) |
| `source`, `source_kind`, `account_id` / `account_label` | row |
| `disposition`, `warnings`, `evidence` (at least `kind`, `rule`, `related_ids`) | row |
| `adapter`, `engine_version`, `rule_version` | row / session |

The default JSON export uses full provenance (D-024) and round-trips the row shape while
omitting sensitive `account_key`; the `ids` option strips refs/detail/file provenance. CSV is a
fixed-header lossy projection (24 columns, no nested `refs`/`evidence` objects — evidence reduces
to semicolon-separated kinds/rules and pipe-separated related row ids). Both keep integer minor
units; presentation layers format them.

## 2. Which rows appear

By default the export is taken from **`committed` sessions only** (D-021); `imported`/`reviewed`
sessions are visible in the app but excluded from the ledger until committed.
The low-level export functions take caller-supplied rows (in-memory), exclude `merged`/`dropped`
dispositions, and sort surviving rows by `(date, id)`. In the Phase 1 foundation (D-028),
`Service::export_ledger` and the FFI `export` op select only committed sessions from the `Store`
(commit-order union, deduped by row id) before projecting; raw caller rows can still be exported
through the low-level helpers. A feature-gated SQLite `Store` backend with migrations exists
now (D-029), but no shell opens it yet; shell persistence wiring remains future work.

| Disposition | Exported? | Note |
|---|---|---|
| `posted` | yes | normal ledger row (renamed from `kept`, 2026-12-10 — D-013) |
| `card_settlement` | yes | flagged as settlement, not spend |
| `own_transfer` | yes | flagged as transfer, not income/expense |
| `unmatched`, `warning` | yes by default | flagged for review; exclusion is an open question |
| `merged` | no standalone row | referenced via the surviving row's evidence |
| `dropped` | no | referenced via evidence |
| split children | yes | linked to parent with `split` evidence |

Invariant: `rows_out = surviving + split_children`, where `surviving` is the aggregate over
dispositions `posted`, `card_settlement`, `own_transfer`, `unmatched`, `warning` (see
[`RECONCILIATION.md`](RECONCILIATION.md) §11).

### 2.1 Income / expense derivation

The engine stores **no** income/expense field; targets derive it at mapping time:

- Sign + disposition: credit → income, debit → expense — **except** `own_transfer` → transfer
  account and `card_settlement` → settlement account (never income/expense, §3).
- `category` (enrichment) supplies the target's expense/income account mapping; uncategorized
  rows fall back to a default account the target defines.
- Per-currency rows are never summed across currencies (RECONCILIATION.md §15).
- **Totals are split into `confirmed` and `pending_review`.** Rows with `sign_inferred: false`
  (D-022) and unresolved `unmatched`/`warning` rows count only toward `pending_review`; the
  headline/confirmed total never includes an unreviewed sign guess or an ambiguous row.
  `own_transfer` and `card_settlement` are excluded from both income and expense totals.

## 3. Target mappings

Implemented in `core/src/targets.rs` (D-027):

| Target | Shape | Notes |
|---|---|---|
| Canonical CSV / JSON | one row per surviving row | implemented baseline in `core/src/export.rs`; full provenance in JSON |
| hledger | posting per row | implemented (`export_hledger`): balanced two-posting transaction per row; transfer/settlement accounts never land in expense/income |
| Firefly III | transaction per row | implemented (`export_firefly`): array of one-transaction groups for the bulk API; transfers/settlements are `transfer` type; split grouping deferred until split rows exist (Phase 3) |
| Actual Budget | transaction per row | implemented (`export_actual`): integer minor-unit `amount`, `imported_id` row id, `cleared` false for pending review; transfers/settlements have null category |
| OFX / QIF | later | lossy; provenance cannot be represented |

No target receives credentials, full account/card numbers, `account_key`, raw filenames, or evidence
`detail`. Target-specific account and category mapping is explicit in `TargetOptions` (or the CLI
`--target-map` JSON); a wrong mapping that reclassifies a settlement as spend is a bug.

### 3.1 Mapping rules

- **Rows and order:** surviving rows only (`merged`/`dropped` excluded), in canonical
  `(date, id)` order (`EXPORT.md` §2).
- **Accounts:** `TargetOptions.accounts` is looked up by `account_id`, then `account_label`.
  Unmapped rows fall back to `Assets:{source}:{account_label}` using sanitized display text;
  `account_key`, raw filenames, and full account/card numbers are never used.
- **Categories:** `TargetOptions.categories` maps the row's `category` string. For hledger the
  mapped value is the posting account (supply full account names); unmapped known-sign rows use
  `Expenses:{category}` / `Income:{category}`, and an empty category falls back to
  `default_expense_account` (`Expenses:Uncategorized`) or `default_income_account`
  (`Income:Uncategorized`). For Firefly/Actual the mapped value is the category name; an empty
  category falls back to `uncategorized_category` (`Uncategorized`).
- **Income / expense:** only known-sign rows (`sign_inferred: true`) with ordinary dispositions
  map to expense (debit/outflow) or income (credit/inflow). Amounts remain integer minor units
  internally; decimal targets format them using `TargetOptions.currency_exponents` (defaults to
  common ISO exponents) and **fail loudly** with `TargetError::UnknownCurrencyExponent` rather
  than assuming 100 for an unknown currency. Actual Budget keeps integer minor-unit amounts.
- **Transfers:** `own_transfer` maps to `transfer_account` (`Equity:Transfers`) and never to an
  expense/income account; Firefly emits type `transfer`; Actual gets a null category.
- **Settlements:** `card_settlement` maps to `settlement_account` (`Equity:CardSettlements`), never
  to expense/income; Firefly emits type `transfer`; Actual gets a null category.
- **Sign-unknown and unresolved rows:** `sign_inferred: false` rows are routed to the
  pending-review path (`pending_review_account`, default `Equity:PendingReview`) and tagged
  `pending-review:` + `sign-unknown:`; they are never treated as confirmed income/expense or
  defaulted to debit. `unmatched`/`warning` rows with a known sign keep their income/expense
  mapping but carry `pending-review:` and export with Actual `cleared: false`.
- **Provenance:** every target carries row `id`, `session_id`, `source`, `disposition`,
  `engine_version`, `rule_version`, and evidence `kind`/`rule`/related ids (as tags/notes); no
  evidence `detail`, raw filename, or `account_key` is emitted. Pending/sign-unknown flags are
  also present.
- **CLI:** `--format hledger|firefly|actual` selects a target; repeatable/optional
  `--target-map <PATH>` loads a JSON object matching `TargetOptions` (`accounts`, `categories`,
  target accounts/defaults, `currency_exponents`, versions). Malformed maps fail with exit code 1
  without leaking the path.

## 4. Provenance levels

Always on: `source`, `session_id`, `disposition`, `engine_version`, `rule_version`, and evidence
`kind`/`rule`/`related_ids`.

Provenance levels (settled by D-024):

- `ids` — minimum ledger fields plus evidence kind, rule, confidence, and related row ids; no
  refs, evidence detail, or file provenance.
- `full` (JSON default) — adds typed `refs`, evidence `detail` and per-record versions,
  `source_file_id`, optional sanitized `source_file_label`, the input `sha256` resolved per
  session first from `source_file_hashes_by_session` then the legacy flat `source_file_hashes`
  map (both keyed by `source_file_id`), balance, source status, merchant hint provenance, and
  `edited`. **Never** the raw filename/path, and never `account_key` (D-017, D-023).
- CSV always uses the lossy projection (equivalent to `ids` plus warnings horizontally joined:
  no refs/detail, evidence flattened to `evidence_kinds`, `evidence_rules`, and
  `evidence_related_ids`). Warnings remain present so ambiguous rows stay visible.

`ExportOptions` carries `provenance`, session `engine_version`/`rule_version` (defaults: current
core constants; the service uses the most recently committed session's versions), and the
optional flat/per-session file-hash maps. Canonical output is UTF-8, pretty JSON or LF
CSV, deterministic for the same rows and options.

`detail` text must follow the privacy constraint in [`DATA_MODEL.md`](DATA_MODEL.md) §8 (no
sensitive numbers beyond normalized refs needed for matching).

## 5. Testing

- Round-trip: JSON export/import preserves `id`, `session_id`, evidence, and all non-sensitive
  row fields (an `account_key` deserializes back as absent/null).
- CSV projection keeps stable ordering, integer amounts, and predictable flattened evidence
  fields; no nested refs/evidence/detail/account key appears.
- Export accounting matches §2 and never emits `merged`/`dropped` rows as independent rows.
- `core/tests/export_ledger.rs` covers full/ids provenance, custom versions and file hashes,
  privacy exclusions, empty exports, and export after reconcile.
- `core/tests/export_targets.rs` covers hledger balanced postings, Firefly types/accounts/tags,
  Actual minor-unit transactions, category/account mappings, transfer/settlement isolation from
  income/expense, sign-unknown pending flags, privacy exclusions, unknown currency exponents,
  option defaults, and missing rows. `shells/cli/tests/cli.rs` covers `--format` targets and
  `--target-map`.
- No target mapping turns `card_settlement` or `own_transfer` into income/expense.

## Related docs

- [DATA_MODEL](DATA_MODEL.md) · [RECONCILIATION](RECONCILIATION.md) · [ARCHITECTURE](ARCHITECTURE.md) · [TESTING](TESTING.md)
