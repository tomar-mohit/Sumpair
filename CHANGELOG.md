# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Project skeleton: vision, roadmap, architecture, data model, reconciliation spec, parsers,
  testing, decisions, release, privacy, glossary, and community docs.
- AGPL-3.0-only license.
- `AGENTS.md` and D-011 documenting that `extract.py` is a local prototype, not product code.
- Design-review hardening pass (2026-12-10, docs only):
  - D-013 merge-stage hardening: ref-conflict and load-claim guards against the wallet
    top-up false-merge, plus wrapper→card merge targeting (`RECONCILIATION.md` §5.1–§5.2).
  - D-014 encrypted full-store backup export (proposed) resolving the no-cloud-backup vs.
    user-backup-responsibility tension.
  - Coverage checks: session-level `coverage_gaps` for missing statement periods
    (`RECONCILIATION.md` §14).
  - Explicit handled/deferred movement-type table (refunds, cashback, EMI — `RECONCILIATION.md` §13)
    and cross-currency policy (`RECONCILIATION.md` §15).
  - Engine-language decision: Rust single core, Android first (D-006 accepted; no formal spike).
  - Storage decision: SQLite embedded, deferred to Phase 2 (D-015).
  - `extract.py` personal-data scrub required before code work (D-016).
  - Phase 0 fixture-builder tooling (`ROADMAP.md`, `PARSERS.md`).
  - Export income/expense derivation rules (`EXPORT.md` §2.1); split-child `id` rule
    (`DATA_MODEL.md` §1); hostile-file resource-limit tests (`TESTING.md` §8).
  - `AGENTS.md` guardrail: do not remove review-encoded guards/rationale without reading the
    linked ADR.
- Doc-review hardening (2026-12-11, docs only):
  - D-017 account identity via local salted `account_key` (pairing works without a store).
  - D-018 PDF text extraction owned by the Rust core (resolves the core-vs-shell contradiction).
  - D-019 card-bill settlement matching tiers (ref / issuer+amount / marker+amount / partial).
  - D-020 merge-guard refinements: load-claim scoped to cross-account rows, plus load-narration
    and settlement-target reserves for ref-less rows.
  - D-021 cross-session ledger as the union of committed sessions.
  - D-022 sign inference fails closed (no silent debit default); confirmed vs. pending totals.
  - D-023 file provenance by hash/sanitized label, never raw filename.
  - Name screening for D-009 (domains/GitHub/npm); ground-truth labeling plan in `TESTING.md`; session
    partial-failure rules; fixture-PII `.gitignore` caveat.
- Phase 0 kickoff:
  - Deterministic fixture-builder (`tools/fixture_builder/build_fixtures.py`, pinned
    `reportlab==5.1.3`) generating synthetic PDF/CSV statements from declarative JSON specs in
    `fixtures/specs/` (`hdfc_savings`, `icici_savings`, `generic_csv`), with `--check` mode for CI.
  - Rust workspace: `core/` (`sumpair-core`) with the normalized row/evidence wire model
    (`DATA_MODEL.md` §1–§2) and `shells/cli/` (`sumpair`) version stub.
  - GitHub Actions CI: Rust fmt/clippy/test and fixture `--check`.
- Normalization & adapter foundations (Phase 0):
  - `account` (D-017): per-install salted SHA-256 `account_key` derivation (digits-only
    identifier, normalized institution, redacted debug) and missing-identifier fallback warning.
  - `normalize` (D-022): fail-closed sign inference from explicit direction or the running
    balance chain, plus statement integrity checks (per-row running balance and
    `opening + rows = closing`).
  - `identity`: deterministic content-based row IDs with a per-import `occurrence` index.
  - `adapter`: `SourceAdapter` contract (`detect`/`parse`, `ParsedResult`, registry) and
    `GenericCsvAdapter` parsing the committed `fixtures/generic_csv/sample.csv`; fixture
    integration test covers amounts, balances, refs, deterministic IDs, and integrity checks.
  - `money`: exact integer minor-unit decimal parsing/formatting (no floats).
- Reconciliation baseline (Phase 0, `core/src/reconcile.rs`):
  - `reconcile(ReconcileInput, ReconcileConfig) -> ReconcileOutput` with explicit row accounting
    (`surviving + consumed + dropped`) and evidence on every automatic decision.
  - One-to-one dedupe (content id, provider txn id, overlap date+amount, manual/provider),
    guarded `merge_wrappers` (D-013/D-020 ref-conflict, load-claim scope, load-narration and
    settlement-target reserves, bank-before-card, wrapper→card, discount tiers), full-ref
    reversal pairing with lone/partial warnings, own-transfer ref and amount+date pairing on
    distinct opaque accounts, and ranked card-bill settlement tiers (ref, issuer+amount,
    marker+amount, partial) from caller-supplied card statement summaries.
  - `reconcile_vectors` integration suite covers merge guards, D-020 reserves/reversed wrapper,
    wrapper→card, discount tiers, all settlement tiers, ambiguity/no-card warnings, reversals,
    own transfers, cross-currency/sign-unknown fail-closed cases, evidence versions, and row
    accounting.
  - Golden reconciliation fixtures (`fixtures/reconcile/*/{input,expected}.json`,
    `reconcile_golden` integration test): 13 reviewed scenarios cover shared-UTR merge,
    wrapper→card merge, merge guards, ref conflict, load and settlement reserves, ref-less
    top-up, reversed wrapper, reversals, own transfers, duplicates, all settlement tiers,
    partial settlements, and ambiguity/no-match warnings. Serialization on reconciliation
    input/output types supports fixture projections; tests assert determinism, row accounting,
    evidence on removals, evidence versions, stable sorting, and exact projections.
- Canonical ledger export baseline (Phase 0, `core/src/export.rs`; D-024):
  - `export_json`/`export_csv` project surviving rows only (`merged`/`dropped` excluded) in
    deterministic `(date, id)` order, never emitting `account_key` or raw filenames.
  - JSON defaults to full provenance (refs, evidence detail/versions, opaque file id, sanitized
    label, optional hash from caller map) with opt-in `ids` level; `ExportOptions` supplies
    session versions and file hashes.
  - CSV is a fixed 24-column LF/UTF-8 lossy projection: integer minor units, warnings retained,
    evidence flattened to kinds/rules/pipe-separated related ids, no refs/detail/account key.
  - `export_ledger` integration suite covers stable ordering, privacy exclusions, provenance
    levels, JSON row round-trip, empty exports, CSV headers/degradation, and reconcile -> export;
    `Disposition::is_surviving` and evidence enum wire-string helpers added.
- Date-window filtering, in-memory pipeline, and CLI harness (Phase 0; D-025):
  - `DateWindow` (`core/src/filter.rs`) validates inclusive ISO date bounds, rejects empty/
    inverted windows, and round-trips through serde.
  - Reconcile stage 6 filters post-matching surviving rows into `dropped` with `filter` /
    `filter:date_window` evidence, preserving row accounting and keeping cross-boundary pairings
    first; unit/vector coverage added.
  - `core/src/pipeline.rs` runs file bytes through built-in adapter detection, core PDF
    extraction/CSV parsing, reconciliation/date-window filtering, and export, recording opaque
    `input-N` file IDs, SHA-256 input hashes, and prefixed parse warnings; input errors fail fast.
  - `core/tests/pipeline_fixture.rs` exercises CSV/HDFC/ICICI fixtures end to end (determinism,
    provenance, privacy exclusions, inclusive window boundaries) and `shells/cli/tests/cli.rs`
    covers the real `sumpair` CLI (JSON/CSV output, `--from`/`--to`, error exit codes).
- PDF backend benchmark (Phase 0, D-026; `docs/PDF_BACKEND_BENCHMARK.md`):
  - Compared pure-Rust `pdf-extract`/`lopdf` against PDFium on text parity, extraction speed, and
    WASM size using committed synthetic fixtures plus a generated 600-row PDF; both produced
    identical adapter rows on the HDFC/ICICI fixtures.
  - Pure Rust stays selected: 1.41 MB raw / 535 KB gzip WASM vs PDFium 5.30 MB / 2.46 MB gzip +
    256 KB JS, avoiding a 7.9 MB native DLL, despite PDFium being ~1.26x faster on 600 rows.
  - Core builds for `wasm32-unknown-unknown` (target-scoped `getrandom` `js` feature).
- Rule enrichment and session coverage checks (Phase 0):
  - `core/src/enrich.rs`: ordered provider/category rules (user before community/builtin, higher
    priority first, stable tie order) with case-insensitive word-boundary regex matching and
    fail-loud pattern validation; first match fills non-empty `name` → `payee`, `label`, and
    `category` (`category_source: rule`), never overwriting `edited` or `user`-categorized rows;
    unmatched rows stay visible. `Rule`/`RuleMatch` serialize the `DATA_MODEL.md` §5 shape.
  - `core/src/coverage.rs`: groups imported statement periods (or row date spans) by opaque
    `account_key`, reports missing calendar months as session `coverage_gaps`
    (`YYYY-MM-01/YYYY-MM-DD`) plus warnings without exposing `account_key`; accounts without a
    key are skipped.
  - `core/src/pipeline.rs`: applies enrichment after reconciliation and returns `coverage_gaps`;
    `PipelineOptions`/`PipelineError` gain rules/enrichment handling.
  - `shells/cli/`: `--rules <PATH>` loads a JSON array of rules (repeatable); malformed files
    fail without leaking paths.
- Target export mappings (Phase 0; D-027):
  - `core/src/targets.rs`: `TargetFormat`/`TargetOptions` + `export_target_with` map surviving
    rows in canonical `(date, id)` order to hledger (balanced two-posting journal per row),
    Firefly III (bulk-API array of one-transaction groups), and Actual Budget (transactions with
    integer minor-unit amounts, `imported_id`, and `cleared` state).
  - Account/category mapping via `accounts`/`categories` plus default expense/income, transfer,
    settlement, pending-review, and uncategorized names; unmapped accounts fall back to sanitized
    `Assets:{source}:{account_label}`. No `account_key`, raw filenames, full numbers, or evidence
    detail are emitted; provenance/evidence kind/rule/related ids are carried in tags/notes.
  - `own_transfer` and `card_settlement` map to transfer/settlement accounts (`Equity:Transfers`,
    `Equity:CardSettlements`), never income/expense; sign-unknown rows route to
    `Equity:PendingReview` and pending metadata instead of defaulting to debit. Decimal targets use
    explicit `currency_exponents` and fail loudly on unknown currencies; Actual keeps minor units.
  - `core/tests/export_targets.rs` covers all three mappings, mappings/privacy, pending flags,
    transfer/settlement isolation, unknown-currency errors, option defaults, and determinism;
    `shells/cli/` adds `--format hledger|firefly|actual` and `--target-map <PATH>` with tests.
- Phase 2 SQLite persistence backend (D-029):
  - `core/src/sqlite_store.rs` behind the opt-in `sqlite` feature (`rusqlite 0.37` bundled):
    `SqliteStore::open`/`open_in_memory`, transactional versioned schema migrations
    (`schema_migrations`, version 1), foreign keys/busy timeout, and local tables for install
    salt, sessions/inputs/rows, append-only edits, accounts/account-key links, rules, and
    commit-order ledger tracking.
  - Contract parity with `MemoryStore`: validation order, lifecycle/idempotence, commit-order
    dedupe by row id, surviving-only ledger ordering, edit overlay/orphans, sorted accounts/keys,
    key conflicts, and rule update ordering.
  - `StoreError::Storage` sanitized backend failures mapped to FFI `storage_error`; default/WASM
    builds remain pure-Rust without SQLite.
  - Tests: `core/tests/sqlite_store.rs` (reopen persistence, contract parity, migration
    idempotence/version); CI now runs clippy/tests with `--all-features`.
  - Docs updated: D-029, `AGENTS.md`, `README.md`, `ROADMAP.md`, `ARCHITECTURE.md`,
    `DATA_MODEL.md`, `TESTING.md`, and this changelog.
- Phase 1 foundation (D-028):
  - `core/src/store.rs`: object-safe fallible `Store: Send` trait plus in-memory `MemoryStore`
    covering sessions, rows, append-only edits with orphan detection, accounts/rules,
    account-key links, install salt, lifecycle transitions, and commit-order ledger union with
    in-place duplicate-id updates. SQLite remains Phase 2.
  - `core/src/service.rs`: `Service` orchestration for import, session lifecycle/edits,
    accounts/rules, ledger rows/export (JSON/CSV/hledger/Firefly/Actual), privacy-safe views
    (redacted `account_key`, coverage gaps mapped to account id/label), derived stats, and
    per-session export versions/hashes.
  - `ffi/` (`sumpair-ffi`): versioned JSON-over-C ABI (`include/sumpair_ffi.h`), C ABI
    lifecycle/call/string-free functions, mutex-serialized panic-safe handle, base64 inputs,
    stable sanitized error codes, and ops for import, sessions, edits, ledger, accounts/rules,
    and export. No account-key binding/list ops yet; no UniFFI dependency.
  - `ExportOptions.source_file_hashes_by_session` resolves full-JSON `input_hash` per session
    before falling back to the flat map; `Row.account_key` omits null when serialized.
  - Tests: `core/tests/store_sessions.rs`, `core/tests/service_import.rs`,
    `core/tests/export_ledger.rs` per-session hash test, and `ffi/tests/ffi_boundary.rs`.
  - Docs updated: D-028, `AGENTS.md`, `README.md`, `ROADMAP.md`, `ARCHITECTURE.md`,
    `DATA_MODEL.md`, `EXPORT.md`, `TESTING.md`, and this changelog.
- PDF extraction & statement adapters (Phase 0):
  - `extract`: core-owned `PdfTextExtractor` trait and pure-Rust `pdf-extract` backend with
    transient-password handling, password-required/invalid-password errors, and unsupported
    scanned/empty PDF detection (D-018; backend benchmark resolved by D-026).
  - `hdfc_savings_pdf` and `icici_savings_pdf` adapters: header/detection, opening/closing
    balance and period metadata, masked-identifier `account_key` derivation, wrapped-narration
    reconstruction, typed bank refs + 12-digit UTR extraction, fail-closed sign inference from
    the running balance chain, and integrity warnings.
  - Fixture integration tests extract and parse the committed HDFC/ICICI PDFs, asserting rows,
    signs, metadata, refs, deterministic IDs, and clean integrity reports.

### Changed

- Project named **Sumpair** (D-009); `expense` was the working title. Formal trademark clearance
  and domain purchase are still pending.
- `Cargo.toml`/`core/Cargo.toml`: added `csv`, `getrandom`, `sha2`, `serde_json`, and
  `pdf-extract` dependencies for the Phase 0 normalization/adapter/extraction layers.
- `extract.py` stays local-only (gitignored) in the public repo; it is not scrubbed and not
  ported (D-011, D-016).
- `Row.account_key` is nullable when a source has no account/card identifier (D-017 fallback:
  label + `pairing_disabled` warning); `sign_inferred` documented as "normalization resolved
  the sign (explicit direction or running balance)", with `false` still fail-closed (D-022).
- README, ROADMAP, TESTING, PARSERS, ARCHITECTURE, CONTRIBUTING, AGENTS, and `fixtures/README.md`
  updated for the Phase 0 workspace and fixture-builder.

- Shell direction: Android app accepted as first user-facing shell (D-006); Rust single core
  accepted (D-006); iOS via FFI later.
- Disposition renamed `kept` → `posted`; row-accounting aggregate renamed `kept` → `surviving`
  (D-013; `DATA_MODEL.md`, `RECONCILIATION.md` §11, `EXPORT.md`, `TESTING.md`, `GLOSSARY.md`).
- Sign-unknown rows now fail closed and are excluded from confirmed totals (D-022, replacing the
  prior "assume debit + warn" rule).
- Default ledger export includes only `committed` sessions (D-021).
- `DECISIONS.md` reordered numerically (D-015/D-016 moved after D-014); stale "platform/language
  pending" wording updated to reflect D-006/D-018; personal tokens removed from doc examples.

### Fixed

- Nothing yet (pre-alpha).

### Security

- Established privacy/security principles (no telemetry, no credentials, local-first).

## [0.0.0] - TBD

- Planning phase. No functional release.
