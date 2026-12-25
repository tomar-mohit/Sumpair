# AGENTS.md

Guidance for coding agents working in this repo.

## What this repo is

- **Sumpair**: privacy-first, local-first bank/card/wallet statement
  reconciliation. Free and open source (AGPL-3.0-only).
- Docs under `docs/` describe the **target** product. They are design, not implementation.

## Current state (do not be confused)

- **Phase 0 complete; Phase 1 foundation + Phase 2 SQLite backend started.** A Rust workspace
  exists: `core/` (`sumpair-core`: row/evidence wire model, salted account identity, sign
  inference/integrity checks, row IDs, adapter contract, `generic_csv` adapter, core-owned PDF
  extraction, `hdfc_savings_pdf`/`icici_savings_pdf` adapters, in-memory reconciliation stages 1–6
  including inclusive date-window filtering in `core/src/filter.rs`, canonical ledger export in
  `core/src/export.rs`, ordered enrichment in `core/src/enrich.rs`, session coverage checks in
  `core/src/coverage.rs`, target mappings in `core/src/targets.rs`, the in-memory orchestration
  pipeline in `core/src/pipeline.rs`, the Phase 1 foundation: `core/src/store.rs` with a `Store`
  trait + in-memory `MemoryStore`, and `core/src/service.rs` orchestrating import, session
  lifecycle/edits, accounts/rules, ledger union, and export; plus `core/src/sqlite_store.rs`
  behind the opt-in `sqlite` feature with versioned migrations and `SqliteStore::open`/
  `open_in_memory`), `shells/cli/` (`sumpair`, a real CLI harness over the pipeline with
  JSON/CSV/hledger/Firefly/Actual output, rules, target-map, and date-window/own-name flags),
  `ffi/` (`sumpair-ffi`, JSON-over-C ABI with versioned envelope/ops; no UniFFI), plus the Python
  `tools/fixture_builder/`. SQLite is not yet wired into FFI/CLI/Android; the Android project,
  D-021 occurrence/balance semantics, at-rest encryption, and encrypted backup do not exist yet.
- `extract.py` is a **local prototype only**: a personal Python script used to validate the
  reconciliation pipeline on real statements. It is **not** the app and must **not** be ported
  as-is. It assumes personal data (own-name patterns, statement password from `.env`, personal
  `providers.csv`). See D-011 in `docs/DECISIONS.md`.
- The product is a **free, open-source Android app** as the first user-facing shell (D-006);
  CLI is the reference harness, with iOS/WASM/desktop later over the same Rust core. Other
  shells remain possible.
- `.env`, `providers.csv`, `output/`, and statement PDFs are local personal artifacts from
  prototype runs. They are gitignored; never commit or upload them.

## Rules

- Never add real financial data. Fixtures must be synthetic/anonymized (`fixtures/README.md`).
- Keep the default pipeline offline (no telemetry, no network).
- Read `docs/DECISIONS.md` before proposing structural changes.
- Spec docs contain **deliberate guards and "Why" rationale** — e.g. the merge guards in
  `docs/RECONCILIATION.md` §5.1 (D-013), the stage-order note in §3, and the handled/deferred
  table in §13. These encode specific failure scenarios found in design review (wallet
  top-up false-merge, card-funded double-count). **Never remove, "simplify", or reorder them
  without first reading the linked ADR in `docs/DECISIONS.md`**; if a change seems to make a
  guard unnecessary, say so explicitly with reasoning rather than deleting it silently.
- The 2026-12-10 review pass (D-013/D-014, disposition rename `kept` → `posted`, aggregate
  `surviving`) is intentional and cross-referenced throughout the docs; do not "revert" it as
  inconsistency.
- The 2026-12-11 review pass (D-017–D-023: account identity, PDF-extraction ownership,
  settlement tiers, merge-guard refinements, cross-session ledger, fail-closed sign, file
  provenance) is likewise intentional. Read those ADRs before touching accounts, PDF handling,
  sign inference, or provenance.
- The Phase 1 foundation (D-028: `Store` trait + `MemoryStore`, `Service`, JSON-over-C FFI) and
  Phase 2 SQLite backend (D-029: feature-gated `SqliteStore`, migrations) are deliberate. SQLite
  remains opt-in (`sqlite` feature) so default/WASM builds stay pure-Rust. Keep
  `account_key`/raw filenames out of FFI responses/service views/errors, keep FFI unsafe scoped
  to the C ABI crate, and do not add account-key derivation/binding to FFI without a designed
  confirmation flow.
- Export defaults and date-window/pipeline/CLI contracts are settled by D-024/D-025. Do not
  reorder date-window filtering before matching stages 1–5, remove `filter:date_window` evidence,
  or leak raw filenames/`account_key` into rows, warnings, errors, or exports.
- Target export mappings are settled by D-027: transfers/settlements must never map to
  income/expense, sign-unknown rows stay pending review (never defaulted to debit), decimal
  targets must not assume a currency exponent, and no `account_key`/raw filename/evidence detail
  may be emitted.
- The Phase 0 PDF backend decision is D-026: keep pure-Rust `pdf-extract`/`lopdf` behind
  `PdfTextExtractor` unless a re-run of `docs/PDF_BACKEND_BENCHMARK.md` justifies swapping.
- Phase 0 pipeline/CLI fails fast on input errors (execution is in-memory, no session store yet);
  do not reintroduce prototype dependencies (`.env` passwords, hardcoded dates, personal provider
  seeds) to work around it.
- **Publication gate (D-016):** `extract.py` still contains personal tokens (names, address
  fragments, account fragments) and is gitignored. Never force-add it, never package it, and
  never copy its personal assumptions (own-name regex, `.env`/password dependency, hardcoded
  `--from` date, personal `providers.csv` seed) into product code. `.env`, `providers.csv`, and
  `output/` remain local-only.
