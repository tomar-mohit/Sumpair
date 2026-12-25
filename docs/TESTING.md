# Testing Strategy

> Status: Phase 0 complete plus Phase 1 foundation and Phase 2 SQLite backend. Core unit tests,
> fixture integration tests, reconciliation vector tests, golden reconciliation fixtures,
> date-window filtering, the in-memory pipeline, canonical export, target mappings, CLI
> integration tests, store/service/FFI boundary tests, and SQLite persistence/migration tests
> exist (account identity, sign inference, integrity checks, row IDs, generic CSV, HDFC/ICICI PDF
> extraction/parsing, dedupe, merge guards, reversals, own transfers, settlements,
> JSON/CSV/hledger/Firefly/Actual export, ordered rule enrichment, coverage-gap checks, CLI
> `--rules`/`--target-map`, in-memory session lifecycle/ledger/edits, privacy-safe service views,
> JSON-over-C envelope/C ABI, SQLite reopen survival and migrations); this doc defines how the
> full suite will grow. `extract.py` is a prototype (D-011) and not the test target.

## 1. Goals

- Prove reconciliation **correctness** (not just "it runs").
- Catch parser drift when banks change formats.
- Guard the privacy promise (no network, no leaked data).
- Keep every machine decision explainable and reproducible.

## 2. Test pyramid

```
        +---------------------+
        |  End-to-end / UI    |  few, critical user flows
        +---------------------+
        |  Integration        |  adapter -> pipeline -> export
        +---------------------+
        |  Unit               |  parsers, matchers, sign logic, evidence
        +---------------------+
        |  Golden / fixtures  |  deterministic expected outputs
        +---------------------+
        |  Property/invariant |  "each movement once", "no silent drops"
        +---------------------+
```

## 3. Fixtures

- **Synthetic and anonymized only.** No real statements, names, account numbers, passwords.
- One fixture set per adapter, plus shared wrapper/bank scenarios for reconciliation.
- Include adversarial cases: wrapped narrations, missing balances, reversals, discounts,
  duplicate exports, masked merchant names, empty/degenerate files.
- Fixtures are small and versioned; add one for every fixed bug.

Layout (target):

```
fixtures/
  hdfc_savings/
    basic.pdf
    wrapped-narration.pdf
    expected.json
  icici_savings/
    ...
  cred/
    overlapping-a.pdf
    overlapping-b.pdf
    expected.json
  phonepe/
    ...
  reconcile/
    shared-utr/
    discount-tiers/
    reversals/
    own-transfers/
    duplicates/
```

## 4. Golden tests

- Each source fixture has an expected normalized/exported output.
- `core/tests/reconcile_golden.rs` loads every scenario under `fixtures/reconcile/<scenario>/`
  from compact `input.json`, reconciles it twice, checks determinism, row accounting, evidence
  on removed rows, versioned evidence, and stable sorting, then compares the exact projection
  with `expected.json`. The suite currently requires at least 10 scenario directories and covers
  merge guards/reserves, reversals, own transfers, duplicates, and all settlement tiers
  (`fixtures/README.md` documents the schemas).
- Compare deterministically (stable ordering and IDs).
- Golden updates require review; never auto-accept to "make it green".

## 5. Property & invariant tests

Generate variation and assert invariants from `RECONCILIATION.md` §11:

- Each underlying movement appears at most once.
- Every merge/drop/pair has evidence.
- No silent drops: `rows_in == surviving + consumed + dropped`, where `surviving` includes every
  surviving disposition (`posted`, `card_settlement`, `own_transfer`, `unmatched`, `warning`) and
  `consumed` counts rows merged into another. (`kept` → `posted` and the aggregate rename to
  `surviving` happened in the 2026-12-10 review — D-013.)
- Splits add children: `rows_out = surviving + split_children`; the parent stays `posted` with
  `split` evidence (see `RECONCILIATION.md` §11).
- Bank amount/date unchanged by wrappers.
- Re-running the same import is idempotent (no duplicates).
- Deterministic output for identical inputs.
- Sign-unknown rows are `warning` and absent from confirmed totals (D-022).
- Target mappings never turn transfers or card settlements into income/expense, sign-unknown rows
  stay pending review, and decimal targets never assume a currency exponent (D-027).
- Committed-session union: the ledger contains only `committed` sessions, and cross-session
  re-import does not duplicate a row with the same `id` (D-021).
- No raw filename or `account_key` appears in rows, evidence, logs, or exports (D-017, D-023).

### 5.1 Ground-truth labeling (precision/recall)

`VISION.md` §8 needs a measurable threshold before Phase 0 exit:

- Maintain a labeled fixture corpus of **underlying movements** (not source rows), each with the
  expected set of source rows that represent it.
- Score at the movement level: a movement is correct only if exactly the intended rows are
  merged/dropped/paired and the surviving amount equals the bank-authoritative amount.
- Report precision/recall per stage (dedupe, merge, reversal, own-transfer, settlement) so a
  strong stage cannot mask a weak one.
- Agree the numeric threshold and minimum corpus size **before** Phase 0 exit; publish the fixture
  count and score in CI output.

## 6. Unit tests

- Sign inference: success cases; unknown sign stays `warning`, `sign_inferred: false`, excluded
  from confirmed totals, never defaulted to debit (D-022).
- Ref extraction/normalization; typed refs never match cross-type.
- `account_key` derivation is stable for the same normalized identifier and differs across
  institutions/identifiers; it is never exposed in output (D-017).
- Each matching tier, in isolation, including negative cases.
- Reversal pairing and lone-reversal warning.
- Own-transfer pairing (ref, amount+date) and unpaired warning, using `account_key` without a
  store.
- Rule ordering / word-boundary matching (`core/src/enrich.rs` unit tests cover source/priority
  order, first match, word boundaries, user-edit/category protection, invalid patterns, and the
  `DATA_MODEL.md` §5 JSON shape; `pipeline_fixture` and CLI tests cover wiring/`--rules`).
- Dedupe one-to-one semantics.
- Merge guards (D-013/D-020): ref-conflict blocks `exact` when both sides have refs and none are
  equal; load-claim compares only cross-account/source opposite-sign rows; load-narration and
  settlement-target reserves exclude ref-less rows; all fail closed to `unmatched` + flag, never
  to a silent drop (`RECONCILIATION.md` §5.1).
- Settlement tiers (D-019): `ref`, `issuer+amount`, `marker+amount`, `partial`; multi-card
  ambiguity and no-card-statement cases warn rather than guess.
- Date window (D-025): inclusive bounds, open-ended windows, invalid/empty/inverted rejection,
  serde round-trip, out-of-window `filter:date_window` evidence, and pairing-before-filter
  (`core/src/filter.rs`, `core/tests/reconcile_vectors.rs`).
- Target mappings (D-027): `core/tests/export_targets.rs` covers hledger balanced postings,
  Firefly transaction groups/types/tags, Actual minor-unit transactions and `cleared` state,
  account/category mappings, transfer/settlement isolation from income/expense, sign-unknown
  pending flags, privacy exclusions, unknown-currency errors, option defaults, and determinism.
- Store/service foundation (D-028): `core/tests/store_sessions.rs` covers lifecycle transitions
  and invalid/empty/duplicate validation, commit-order ledger union with in-place dedupe, edits
  overlay/orphan surfacing/re-import re-application, account-key linking/salt redaction, and
  rules; `core/tests/service_import.rs` covers import/redaction/rejections, stored rules,
  committed-only ledger export across formats with per-session hashes, and coverage-gap mapping
  without keys. FFI boundary tests (`ffi/tests/ffi_boundary.rs`) cover envelope success/errors,
  sanitized messages, C ABI ownership/round-trips, and null/invalid inputs.
- SQLite backend (D-029): `core/tests/sqlite_store.rs` (run with
  `cargo test -p sumpair-core --features sqlite`) covers close/reopen persistence of salt,
  accounts/keys, rules, sessions/inputs/stats/warnings/gaps, committed order, edits, and ledger
  rows; contract parity for validation/lifecycle/commit-order dedupe/orphan edits/key conflicts;
  and transactional migration version recording/idempotence. `StoreError::Storage` carries
  sanitized backend messages and maps to FFI `storage_error`.

## 7. Integration tests

- Core pipeline on committed fixtures: `core/tests/pipeline_fixture.rs` runs CSV + HDFC/ICICI PDF
  bytes through detection/extraction/parsing/reconciliation/date-window/export, checks
  determinism, input SHA-256 provenance, privacy exclusions, surviving/dropped accounting, and
  window boundaries. CLI end-to-end coverage lives in `shells/cli/tests/cli.rs`.
- Overlapping re-import across sessions.
- Export round-trip (CSV/JSON) preserves provenance/evidence. Implemented baseline:
  `core/tests/export_ledger.rs` covers surviving-only projection/order, full-vs-ids JSON,
  account-key/ref/detail exclusions, JSON row round-trip, CSV header/evidence flattening, empty
  exports, custom versions/file hashes, and reconcile -> export. `core/tests/export_targets.rs`
  covers hledger/Firefly/Actual mappings and privacy; `shells/cli/tests/cli.rs` covers
  `--format` targets and `--target-map`.
- **Top-up scenario (D-013):** wallet load + same-day equal-amount wallet payment across
  bank + wallet statements — load pairs as own transfer, payment stays spend, nothing merges
  into the top-up row (`RECONCILIATION.md` §16).
- **Wrapper → card:** card-funded wallet payment merges into the card row when the card
  statement is loaded; no double-count with the later bill settlement.
- **Reversed wrapper payment (D-020):** bank debit + reversal credit + wrapper row sharing a ref
  — the reversed payment must not survive as spend.
- **Ref-less reserves (D-020):** a top-up reserved by load-narration and a card-bill row reserved
  by the settlement-target marker are not claimed by ref-less wrapper rows.
- **Settlement (D-019):** partial/multi-cycle payment keeps all card rows `posted`; multiple
  cards with the same total stays ambiguous + `warning`; no card statement → kept + `warning`.
- **Cross-session ledger (D-021, D-028):** only committed sessions export; re-import updates in
  place; undo restores the previous committed set; deleting a session leaves its edits orphaned
  and visible.
- **Partial failure (deferred until shell persistence wiring):** once sessions persist through a
  shell, an unreadable input should be recorded with a warning and not silently omit the rest of
  the session. The current pipeline/CLI and `Service::import` fail fast with an opaque input
  index/error and do not create a partial session, even when a `SqliteStore` is provided.
- **EMI warning:** card EMI + bank EMI in the same period produces a session warning, rows kept.
- **Coverage:** missing statement month produces a session `coverage_gaps` warning; contiguous
  imports produce none (`RECONCILIATION.md` §14; unit coverage in `core/src/coverage.rs`,
  no-false-gap check on committed fixtures in `pipeline_fixture`).

## 8. Privacy & security tests

- **Network guard**: run the default pipeline with outbound network disabled/asserted; test must
  fail if any call is attempted.
- Grep/assert no secrets or real identifiers in fixtures, logs, or committed files.
- Assert no raw statement filename/path or `account_key` appears in rows, evidence, logs, or
  exports (D-017, D-023).
- Assert PDF passwords are never persisted.
- Assert community-contribution payloads contain only allowed fields (Phase 4).
- **Hostile-file resource limits** (matches `SECURITY.md` scope): pathological page counts,
  deeply nested/malformed PDFs, decompression bombs, and truncated files must produce warnings
  or a clean parse error — never unbounded memory, hangs, or a crash that loses imported data.

## 9. Manual QA

- Real (personal, uncommitted) statements in a local-only run before releases.
- Verify totals against official closing balances and spot-check unmatched rows.
- Test password-protected PDFs, very large statements, and malformed files.

## 10. CI

- Implemented (`.github/workflows/ci.yml`): `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and
  `tools/fixture_builder/build_fixtures.py --check`.
- Golden-diff review required for fixture changes.
- Planned: lint + golden + integration once stages land; network-egress guard and secret-scan
  gates; coverage target high on reconcile/normalize, adapters covered by fixtures.

## 11. Test data policy

- Never commit or upload real financial data.
- Anonymize by hand; do not rely on automated masking of a real statement.
- If a bug needs a real sample, reproduce it with synthetic data that has the same shape.

## Related docs

- [RECONCILIATION](RECONCILIATION.md) · [PARSERS](PARSERS.md) · [PRIVACY](PRIVACY.md)
