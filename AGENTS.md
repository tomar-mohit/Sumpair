# AGENTS.md

Guidance for coding agents working in this repo.

## What this repo is

- **Sumpair**: privacy-first, local-first bank/card/wallet statement
  reconciliation. Free and open source (AGPL-3.0-only).
- Docs under `docs/` describe the **target** product. They are design, not implementation.

## Current state (do not be confused)

- **Phase 0 only.** A Rust workspace exists: `core/` (`sumpair-core`: row/evidence wire model,
  salted account identity, sign inference/integrity checks, row IDs, adapter contract,
  `generic_csv` adapter, core-owned PDF extraction, `hdfc_savings_pdf`/`icici_savings_pdf`
  adapters, and an in-memory reconciliation baseline in `core/src/reconcile.rs` with merge
  guards, reversals, own transfers, and settlement vectors) and `shells/cli/` (`sumpair`, a
  version stub), plus the Python `tools/fixture_builder/`. Enrichment, date-window filtering,
  storage, export, coverage checks, and the Android project do not exist yet.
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
- **Publication gate (D-016):** `extract.py` still contains personal tokens (names, address
  fragments, account fragments) and is gitignored. Never force-add it, never package it, and
  never copy its personal assumptions (own-name regex, `.env`/password dependency, hardcoded
  `--from` date, personal `providers.csv` seed) into product code. `.env`, `providers.csv`, and
  `output/` remain local-only.
