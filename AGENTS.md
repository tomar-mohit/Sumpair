# AGENTS.md

Guidance for coding agents working in this repo.

## What this repo is

- **Sumpair**: privacy-first, local-first bank/card/wallet statement
  reconciliation. Free and open source (AGPL-3.0-only).
- Docs under `docs/` describe the **target** product. They are design, not implementation.

## Current state (do not be confused)

- **No app code exists.** There is no `core/`, no `shells/`, no Android project, no engine package.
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
- **Publication gate (D-016):** `extract.py` currently contains personal tokens (names, address
  fragments, account fragments). Do not publish, package, or share the repo/file until it is
  scrubbed. `.env`, `providers.csv`, and `output/` remain local-only.
