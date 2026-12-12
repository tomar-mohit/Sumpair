# Export

> Status: planning. No code yet. Defines the canonical ledger export contract and target mappings.
> The row itself is defined in [`DATA_MODEL.md`](DATA_MODEL.md) §1; this doc is its projection and
> the rules for which rows appear.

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

Full JSON round-trips the row shape; CSV is a lossy projection (no nested `refs`/`evidence`
objects — ids and rule codes only). Both keep integer minor units; presentation layers format them.

## 2. Which rows appear

By default the export is taken from **`committed` sessions only** (D-021); `imported`/`reviewed`
sessions are visible in the app but excluded from the ledger until committed.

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
| Canonical CSV / JSON | one row per surviving row | reference format; full provenance in JSON |
| hledger | posting per row | transfer/settlement accounts must not land in expense/income |
| Firefly III | transaction per row | split children -> split transactions; category mapping TBD |
| Actual Budget | transaction per row | category/payee mapping TBD |
| OFX / QIF | later | lossy; provenance cannot be represented |

No target receives credentials or full account/card numbers. Target-specific account and category
mapping is an open question; a wrong mapping that reclassifies a settlement as spend is a bug.

## 4. Provenance levels

Always on: `source`, `session_id`, `disposition`, `engine_version`, `rule_version`, and evidence
`kind`/`rule`/`related_ids`.

Optional levels (default TBD — see [`ARCHITECTURE.md`](ARCHITECTURE.md) §8):

- `ids` — evidence ids and related row ids only.
- `full` — includes `detail`, typed `refs`, the input `sha256` and optional sanitized
  `source_file_label`, and warnings. **Never** the raw filename/path, and never `account_key`
  (D-017, D-023).

`detail` text must follow the privacy constraint in [`DATA_MODEL.md`](DATA_MODEL.md) §8 (no
sensitive numbers beyond normalized refs needed for matching).

## 5. Testing

- Round-trip: JSON export/import preserves `id`, `session_id`, and evidence.
- CSV projection keeps stable ordering and integer amounts; nested fields degrade predictably.
- Export accounting matches §2 and never emits `merged`/`dropped` rows as independent rows.
- No target mapping turns `card_settlement` or `own_transfer` into income/expense.

## Related docs

- [DATA_MODEL](DATA_MODEL.md) · [RECONCILIATION](RECONCILIATION.md) · [ARCHITECTURE](ARCHITECTURE.md) · [TESTING](TESTING.md)
