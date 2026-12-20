# Export

> Status: Phase 0 baseline implemented (`core/src/export.rs`; D-024). Defines the canonical
> ledger export contract; target mappings remain planned. The row itself is defined in
> [`DATA_MODEL.md`](DATA_MODEL.md) §1; this doc is its projection and the rules for which rows
> appear.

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
The Phase 0 library takes caller-supplied rows (in-memory, no store), excludes `merged`/`dropped`
dispositions, and sorts surviving rows by `(date, id)`; the caller/store owns the committed-only
session filter until persistence lands in Phase 2.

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

## 3. Target mappings (planned, not implemented)

| Target | Shape | Notes |
|---|---|---|
| Canonical CSV / JSON | one row per surviving row | implemented baseline in `core/src/export.rs`; full provenance in JSON |
| hledger | posting per row | transfer/settlement accounts must not land in expense/income |
| Firefly III | transaction per row | split children -> split transactions; category mapping TBD |
| Actual Budget | transaction per row | category/payee mapping TBD |
| OFX / QIF | later | lossy; provenance cannot be represented |

No target receives credentials or full account/card numbers. Target-specific account and category
mapping is an open question; a wrong mapping that reclassifies a settlement as spend is a bug.

## 4. Provenance levels

Always on: `source`, `session_id`, `disposition`, `engine_version`, `rule_version`, and evidence
`kind`/`rule`/`related_ids`.

Provenance levels (settled by D-024):

- `ids` — minimum ledger fields plus evidence kind, rule, confidence, and related row ids; no
  refs, evidence detail, or file provenance.
- `full` (JSON default) — adds typed `refs`, evidence `detail` and per-record versions,
  `source_file_id`, optional sanitized `source_file_label`, the input `sha256` resolved from an
  explicit `source_file_hashes` map (keyed by `source_file_id`), balance, source status, merchant
  hint provenance, and `edited`. **Never** the raw filename/path, and never `account_key`
  (D-017, D-023).
- CSV always uses the lossy projection (equivalent to `ids` plus warnings horizontally joined:
  no refs/detail, evidence flattened to `evidence_kinds`, `evidence_rules`, and
  `evidence_related_ids`). Warnings remain present so ambiguous rows stay visible.

`ExportOptions` carries `provenance`, session `engine_version`/`rule_version` (defaults: current
core constants), and the optional file-hash map. Canonical output is UTF-8, pretty JSON or LF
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
- No target mapping turns `card_settlement` or `own_transfer` into income/expense (target
  mappings remain planned).

## Related docs

- [DATA_MODEL](DATA_MODEL.md) · [RECONCILIATION](RECONCILIATION.md) · [ARCHITECTURE](ARCHITECTURE.md) · [TESTING](TESTING.md)
