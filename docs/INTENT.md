# Project Intent & Origin Story

> Status: accepted context. This doc exists so a future review session (human or LLM) understands
> **why** the project is shaped this way without re-litigating decisions already made.

## 1. How it started

The author started `extract.py` as a personal, local-only script because there were many
transactions across various apps and banks, and there was **no way to sequence them by date
except manually checking each one**. The script parsed statement PDFs into one CSV and applied a
reconciliation pipeline (dedupe, wrapper merge, reversals, own-transfers, discounts, evidence).

This was a **eureka moment**: the same reconciliation problem affects anyone with multiple bank
accounts, cards, and wallets — generic budgeting tools assume one clean account feeding one
clean ledger and do not solve overlapping exports, double-counting, self-transfers, or
reversals. The author decided to build it as a **free, open-source Android app** for others to
use.

## 2. Market / scope intent

- **First market:** India (the author's own statements are Indian: HDFC, ICICI, CRED, PhonePe).
  The design is not India-exclusive, but the initial fixtures and parser focus reflect that.
- **Later:** iPhone possible via the same Rust core FFI; a "complete reconciliation and fully
  evolved finance app" is a far-horizon idea.
- **Monetization:** not ruled out ("how doesn't like money?"), but explicitly **way beyond the
  horizon**. The near-term focus is a trustworthy, local-first reconciliation engine and app,
  not revenue, charts, AI, or integrations.
- **Non-goals (firm):** Account Aggregator / direct bank feeds (regulated, partner-dependent),
  SMS scraping, moving money, credentials, cloud storage, telemetry.

## 3. Why the technical shape looks like it does

| Decision | Reason (from intent) |
|---|---|
| Rust single core | One implementation serves Android (JNI/UniFFI), iOS (FFI), CLI, and WASM. Avoids a Python/TS rewrite when a second shell arrives. |
| Android first (Kotlin/Compose) | Fastest path to real users; Play Store later. |
| Local-first, no network | Privacy is the product; statements never leave the device by default. |
| AGPL-3.0-only | Maximum protection so improvements to the engine stay open. |
| Reconciliation engine as core IP | PDF parsing is commoditized; wrapper merge, reversals, own-transfers, discounts, and explainable evidence are the defensible, hard-won value. |
| `extract.py` is a prototype, not product | It validates the idea on real personal data; product code starts fresh with synthetic fixtures and no personal assumptions. |

## 4. What a future session should NOT re-ask

- "Should we build an Android app?" — Yes, decided (D-006, D-012).
- "Should the engine be Python or Rust?" — Rust, decided (D-006). No spike needed.
- "Should we use cloud sync / Accounts / AA?" — No, decided (D-002, D-003, D-007).
- "Should we port `extract.py`?" — No, decided (D-011, D-016).
- "Where does PDF extraction live?" — In the Rust core, not the shells (D-018).
- "How do we identify accounts without storing numbers?" — local salted `account_key` (D-017).
- "Is monetization planned?" — Not now; far horizon only, not a design constraint.

## 5. Related

- `docs/VISION.md` — problem statement, differentiation, non-goals.
- `docs/DECISIONS.md` — D-001 (license), D-002 (local-first), D-003 (AA parked), D-006 (shell),
  D-011 (prototype), D-012 (core+shells), D-013/D-020 (merge guards), D-015 (storage),
  D-016 (extract.py scrub), D-017 (account identity), D-018 (PDF extraction), D-019 (settlement),
  D-021 (ledger across sessions), D-022 (fail-closed sign), D-023 (file provenance),
  D-028 (Phase 1 Store/Service/FFI foundation), D-029 (SQLite backend + migrations).
- `docs/ROADMAP.md` — phases and current implementation snapshot; Phase 0 is complete, the
  Phase 1 foundation and Phase 2 SQLite backend are started, and the Android MVP is next.
