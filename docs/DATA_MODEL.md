# Data Model

> Status: planning plus Phase 1 foundation and Phase 2 SQLite backend. Conceptual schema; field
> names may change. Versioned via `schema_version`. The in-memory `Store`/`Service` (D-028) and
> opt-in `SqliteStore` with migrations (D-029) implement sessions, edits, accounts/rules, and the
> committed-session ledger; shells/FFI do not open SQLite yet.

## 1. Normalized transaction row

The single unit the engine operates on. Produced by adapters, refined by reconcile/enrich.

```jsonc
{
  "id": "deterministic-id",          // content hash (see Field rules); never file name/line
  "schema_version": 1,

  "date": "2026-08-18",              // ISO date; bank-authoritative
  "amount_minor": -3000000,          // signed integer minor units (paise/cents): debit < 0, credit > 0
  "sign_inferred": false,            // true when normalization resolved the sign (explicit source direction or running balance); false => sign unknown warning (D-022)
  "currency": "INR",                 // ISO 4217; matching requires same currency

  "description": "UPI-EXAMPLESHOP-...", // raw narration as parsed
  "payee": null,                     // best-effort extracted payee (may be null)
  "refs": [                          // typed refs; types are never interchangeable when matching
    { "type": "utr", "value": "41583..." },
    { "type": "bank_ref", "value": "..." }
  ],

  "source": "HDFC",                  // institution name (display), not an enum
  "source_kind": "bank",             // bank | wrapper | card | manual | generic (the enum)
  "source_file_id": "input-1",       // FK to the session input entry (hash + adapter); no raw name
  "source_file_label": null,         // optional sanitized, user-editable display name; never digits
  "adapter": "hdfc_savings_pdf@1.0.0",
  "account_key": "opaque-hash",      // internal per-install hashed identity (D-017); null when the source has no identifier; never exported
  "account_id": "uuid-or-null",      // FK to Account; null until the account is created/matched
  "account_label": "HDFC savings",   // non-sensitive display label (fallback when account_id is null)
  "balance_after_minor": 12345678,   // when available; integer minor units, same rule as amount

  // source state (as reported by the source; never rewritten by the engine)
  "source_status": "success",        // success | failed | pending | unknown

  // reconciliation outputs (engine disposition; distinct from source_status)
  "disposition": "posted",           // posted | merged | dropped | card_settlement | own_transfer
                                     // | unmatched | warning
                                     // (renamed kept -> posted, 2026-12-10 review, so the enum
                                     //  no longer collides with the `surviving` invariant
                                     //  aggregate -- D-013; see RECONCILIATION.md §11)
                                     // split children stay "posted" (see RECONCILIATION.md §8.2)
  "evidence": [ /* see Evidence */ ],
  "warnings": [ /* strings or codes */ ],

  // enrichment outputs (never overwrite user edits)
  "label": "",                       // short display label
  "category": "",                    // user or suggested category
  "category_source": "user",         // user | rule | community | none
  "merchant_hint": null,             // wrapper-supplied name
  "hint_source": null,               // wallet that supplied the hint

  // provenance/audit
  "session_id": "uuid",
  "edited": false
}
```

### Field rules

- **Money is integer minor units.** `amount_minor` / `balance_after_minor` are signed integers
  (100 = 1.00 major unit) — never JSON floats, which break equality in match tiers. Presentation
  layers format minor units to decimal strings; storage/wire format stays integer. The minor-unit
  exponent is currency-defined (ISO 4217); do not assume 100 for every currency.
- `amount_minor` sign is resolved by normalization from an explicit source direction
  (debit/credit column or signed amount) or from the running balance (`sign_inferred: true`).
  When it cannot be resolved, the row keeps the unsigned amount, sets `sign_inferred: false`, and
  is marked `warning`; it is excluded from confirmed totals and is never defaulted to debit
  (D-022, `RECONCILIATION.md` §9).
- `account_key` is a non-reversible, per-install-salted hash of institution + account/card
  identifier (D-017). It is internal identity for transfer pairing and coverage; never exported,
  never placed in evidence `detail`, logs, or community payloads. It is sensitive metadata.
  When a source has no identifier, `account_key` is `null`: rows fall back to `account_label`,
  pairing is disabled, and a `pairing_disabled` warning is recorded (D-017).
- `source_file_id` references the session input entry (`sha256` + adapter); `source_file_label` is
  optional and user-editable. Raw filenames/paths are never stored, logged, or exported (D-023) —
  they routinely contain account/card digits or names.
- `refs` are **typed and normalised**: the 12-digit UTR plus the de-prefixed form of HDFC's 16-digit
  variant. Types (`utr`, `rrn`, `bank_ref`, `provider_txn_id`) are distinct namespaces — a match on
  `ref` requires the same type on both rows; cross-type equality does not count.
- `id` is a **content hash** of canonical core fields (`source_kind`, institution,
  `account_id`/`account_label`, `date`, `amount_minor`, `currency`, typed `refs`, normalised
  description/payee, `balance_after_minor`), plus an `occurrence` index among byte-identical rows
  within one import so two genuine identical payments stay distinct. File name and line number are
  **excluded** (renames/re-exports must not change identity); file provenance is carried by the
  session input hash instead. Re-import of the same logical row yields the same `id`.
  **Open question:** `occurrence` is scoped to one import; its behavior across overlapping or
  superset re-imports (and the resulting effect on edit survival) is undecided — see
  `ARCHITECTURE.md` §8.
- **Split children** get their own `id`: a content hash of the parent row `id` plus the child's
  split fields (`amount_minor`, `category`/`label`) plus an `occurrence` index among
  byte-identical siblings. Deterministic across re-runs; never a random UUID (RECONCILIATION.md
  §8.2).
- `account_id` links the row to an Account entity. When no account exists yet it is null and
  `account_label` carries the display fallback; pairing and coverage then use `account_key`
  directly, so Phase 0 works without a store (D-017).
- `source_status` records what the source reported; `disposition` records what the engine decided.
  They are independent (a `failed` wrapper row can still be `merged`; a `success` bank row can be
  `dropped` as a reversal). Dedupe ordering keys off `source_status`, not `disposition`.
- `disposition` and `evidence` make every machine decision inspectable.

## 2. Evidence

Attached to any merge/drop/pair decision. Designed to be shown in the "why?" panel.

```jsonc
{
  "kind": "merge_wrapper",          // dedupe | merge_wrapper | reversal | own_transfer
                                     // | card_settlement | filter | split | manual_link | warning
  "rule": "ref",                    // ref | exact | discount:marker+name | discount:marker
                                     // | discount:name | reversal:ref | own_transfer:ref
                                     // | own_transfer:amount+date | dedupe:txn | dedupe:date+amount
                                     // | settlement:ref | settlement:issuer+amount
                                     // | settlement:marker+amount | settlement:partial
                                     // | filter:date_window | split | manual_link
  "related_ids": ["id-a", "id-b"],  // rows involved
  "detail": "shared UTR 41583…, same sign, Δ amount 0 minor units",
  "confidence": "high",             // high | medium | low
  "engine_version": "0.1.0",        // engine that produced this decision
  "rule_version": "2026-01"         // version of the match-tier/rule set (see §7)
}
```

Principles:

- Every dropped or merged row references at least one evidence record.
- `confidence` lets the UI sort ambiguous cases to the top of review.
- Evidence is **data**, not log text, so it can be rendered and tested.
- `engine_version` + `rule_version` are recorded per decision so a stored session stays
  interpretable (and re-runnable) after tiers or thresholds change.

## 3. Import session

One import run / batch. Import sessions make reconciliation repeatable and reversible.

```jsonc
{
  "session_id": "uuid",
  "created_at": "2026-12-07T10:00:00Z",
  "app_version": "0.1.0",
  "engine_version": "0.1.0",
  "rule_version": "2026-01",
  "inputs": [
    // input id is what rows reference via source_file_id; no raw path/name is stored (D-023)
    { "id": "input-1", "label": "HDFC savings (Jan)", "adapter": "hdfc_savings_pdf@1.0.0",
      "sha256": "..." }
  ],
  "rows_in": 412,
  "rows_out": 388,
  "stats": {
    "merged": 120, "reversed_pairs": 2, "own_transfers": 6,
    "unmatched": 4, "warnings": 3
  },
  "coverage_gaps": [                 // internal per-account gaps (RECONCILIATION.md §14);
    { "account_key": "opaque-hash",  // service/FFI views replace this with account_id/label
      "missing": ["2026-03-01/2026-03-31"] }
  ],
  "warnings": [],                    // session-level input/coverage warnings
  "status": "reviewed",             // imported | reviewed | committed | undone
  "notes": ""
}
```

Rules:

- Raw parsed rows are retained so a session can be re-reviewed, amended, or undone.
- File hashes support re-import detection and overlap warnings.
- Sessions are local; nothing is uploaded.
- `coverage_gaps` is advisory session metadata (missing statement periods, RECONCILIATION.md
  §14); it never mutates rows and is shown as a review warning. Stored gaps key by opaque
  `account_key`, but service/FFI session views emit `account_id` + display label instead (never
  `account_key`).
- `stats` counts are derived, not recomputed at export: `merged` = consumed rows,
  `reversed_pairs` = dropped reversal rows / 2, `own_transfers`/`unmatched` = surviving rows by
  disposition, `warnings` = session warning count.
- **Retention/deletion:** deleting a session wipes its rows and evidence (and any re-runnable
  raw payloads). There is no implicit retention period — data lives until the user deletes it
  or wipes the store.
- **Edits survive re-runs:** user edits are keyed by stable row `id` in `edits` (§6), so
  re-importing/re-running a session re-applies them where the `id` still matches; orphaned
  edits (row gone) are surfaced in review, never silently discarded.
- **Partial failure:** if one input file cannot be read/parsed, the session still records that
  input (with `sha256` + warning) and the reason; the run never silently omits a file. The session
  status makes failed inputs visible.
- **Sign-unknown rows:** stored but flagged `warning`; they do not contribute to confirmed totals
  until confirmed (D-022).

### 3.1 Ledger across sessions (D-021)

Sessions are batches; the **ledger** is the deterministic union of `committed` sessions in commit
order.

- Lifecycle: `imported → reviewed → committed`, undo `committed → undone`, and
  `undone → reviewed`; same-status transitions are idempotent (D-028). Only `committed` sessions
  feed the default export; pending sessions are visible in review but excluded from the ledger.
- Cross-session dedupe is by stable content `id`: re-importing the same logical row updates it in
  place instead of duplicating; the ledger union follows commit order, so later committed
  sessions win duplicate ids.
- Undo returns the ledger to the previous committed set; nothing is hard-deleted implicitly.
  Deleting a session removes its rows/evidence but leaves edits keyed to lost rows orphaned and
  surfaced, never silently dropped; re-importing a matching id re-applies them.
- **Open:** `occurrence` scope across overlapping/superset imports and cumulative balance
  continuity across sessions (closing N vs. opening N+1) must be resolved before Phase 2 ships.

## 4. Account

```jsonc
{
  "account_id": "uuid",
  "display_name": "HDFC savings",   // user-supplied; no account numbers stored
  "kind": "bank_savings",           // bank_savings | bank_current | credit_card | wallet | cash
  "institution": "HDFC",
  "currency": "INR"
}
```

Never store full account numbers, card numbers, IFSC+account combos, or credentials.
Rows reference the account via `account_id`; `account_label` is only the pre-match display
fallback and must never be populated with a real account/card number. Opaque salted
`account_key`s may be linked to an account inside the store only through an explicit core
binding operation; they are never exposed by service/FFI views or exports, and FFI does not
expose key derivation/binding until a confirmation flow is designed (D-017, D-028).

## 5. Provider / rule

Local merchant mapping (replaces the personal `providers.csv`).

```jsonc
{
  "rule_id": "uuid",
  "match": { "type": "regex", "pattern": "BLINKIT", "on": "payee+description" },
  "name": "Blinkit",
  "label": "Groceries",
  "category": "Groceries",
  "priority": 10,                   // specific rules above generic ones
  "source": "user"                  // user | community | builtin
}
```

Rules are ordered; the first matching rule wins (same semantics as the original script).

## 6. Storage (conceptual)

| Table | Purpose |
|---|---|
| `accounts` | user accounts (institutions), no sensitive identifiers |
| `account_keys` | local mapping `account_id` ↔ opaque salted `account_key` (D-017) |
| `sessions` | import batches + stats |
| `rows` | normalized rows with disposition/evidence JSON |
| `rules` | provider/category rules |
| `edits` | user overrides + audit trail |
| `catalog_cache` | optional community catalogue cache (Phase 4) |

Backend: SQLite embedded (D-015), implemented opt-in in `core/src/sqlite_store.rs` (D-029);
`MemoryStore` remains the default/test backend.

Phase 1 implementation (`core/src/store.rs`; D-028): the `Store` trait + `MemoryStore` provide
these tables in memory: sessions/rows, append-only edits with orphan detection, accounts +
opaque account-key links, rules, and the per-install salt.

Phase 2 SQLite implementation (`core/src/sqlite_store.rs`; D-029): `SqliteStore` persists the
same tables in a local database behind the opt-in `sqlite` feature, with transactional
`schema_migrations` (version 1), commit-order ledger tracking, and no raw filenames/passwords.
Rows/evidence/rules/session metadata chunks use JSON columns; edits remain append-only without a
foreign key so deleted-session edits survive as orphans. Database encryption and backup (D-014),
D-021 occurrence/balance semantics, and shell wiring remain open.

## 7. Versioning & compatibility

- `schema_version` on rows and a global DB migration version.
- Adapters carry semantic versions; stored sessions record which adapter version produced them.
- Sessions and evidence records record `engine_version` and `rule_version` so old decisions stay
  interpretable after match tiers/thresholds change; re-running uses the then-current versions
  and records the new ones.
- Unknown/newer fields must be preserved on round-trip where feasible.

## 8. Privacy constraints baked into the model

- No credentials, OTPs, PINs, full account/card numbers.
- `account_label` is a user label, not an account number; `account_id` is an opaque local ID.
- `account_key` is a salted, non-reversible hash (D-017): internal only, never exported or logged.
- Raw statement filenames/paths are never stored or exported; only an input hash and an optional
  sanitized label (D-023).
- The store must be excluded from platform cloud backup/sync (see `ARCHITECTURE.md` §7) so local
  data is not silently copied off-device.
- Evidence/detail strings must never embed sensitive numbers beyond normalized refs needed for
  matching — no account/card numbers, raw filenames, or `account_key`.
- Community contributions use a **separate minimal shape** (see PRIVACY.md), never this row.

## Related docs

- [ARCHITECTURE](ARCHITECTURE.md) · [RECONCILIATION](RECONCILIATION.md) · [PARSERS](PARSERS.md) · [PRIVACY](PRIVACY.md)
