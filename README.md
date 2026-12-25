# Sumpair

> Privacy-first, local-first reconciliation for bank, card, and wallet statements.
>
> Status: **pre-alpha, Phase 0 complete + Phase 1 foundation + SQLite backend** — design docs
> finalized; Rust engine, synthetic fixture-builder, statement adapters, reconciliation baseline,
> target exports, in-memory session store/service, JSON-over-C FFI, and an opt-in SQLite store
> backend with migrations implemented.

Import PDF/CSV statements from your banks, credit cards, and payment apps, reconcile the
overlapping copies into **one truthful ledger**, and keep every byte on your own machine.

---

## Why this exists

The same payment shows up in three places:

- your bank statement (`UPI/PHONEPE/XXXX123` — no merchant name),
- the wallet that made it (PhonePe, Google Pay, Paytm),
- and sometimes a card or rewards app (CRED).

Each source is individually incomplete and collectively overlapping. Naively importing all
of them **double-counts** your spending, turns **self-transfers** into "income + expense",
and leaves **reversals** in the books. Generic budgeting tools do not solve this; they assume
one clean account feeding one clean ledger.

This project exists to solve the reconciliation problem first, and to do it **without
uploading your financial life to someone else's server**.

See [`docs/VISION.md`](docs/VISION.md) for the problem statement and evidence of demand.

## What it is

- A **local-first** reconciler: files in, one normalized ledger out.
- A **PDF/CSV importer** for many Indian and international statement formats.
- An engine that understands **wrappers, reversals, own-account transfers, discounts, and
  overlapping exports**.
- **Offline by default**. No accounts, no cloud, no telemetry.
- **Open source** under AGPL-3.0-only.

## What it is not (yet, and maybe never)

- Not a bank or a payment app. It never moves money and never asks for credentials, OTPs, or PINs.
- Not an SMS/notification scraper.
- Not an Account Aggregator (AA) app. AA access is regulated and requires FIU status; it is a
  far-future, partner-dependent integration (see [`docs/ROADMAP.md`](docs/ROADMAP.md)).
- Not a "connect your bank with your password" service.
- Not financial advice.

## Current state: pre-alpha (Phase 0 complete, Phase 1 foundation + SQLite backend)

The design docs in [`docs/`](docs/) are finalized. Phase 0 is implemented; the Phase 1
foundation (D-028) and Phase 2 SQLite persistence backend (D-029) add:

- `core/` (`sumpair-core`): in-memory Rust engine — normalized row/evidence wire model
  ([`docs/DATA_MODEL.md`](docs/DATA_MODEL.md) §1–§2), salted `account_key` identity (D-017),
  fail-closed sign inference and integrity checks (D-022), content-based row IDs, the
  `SourceAdapter` contract, `generic_csv`, and HDFC/ICICI savings PDF adapters behind
  core-owned PDF text extraction (D-018).
- `core/src/reconcile.rs`: in-memory reconciliation baseline — one-to-one dedupe, guarded
  wrapper merge (D-013/D-020), full-reference reversals, own-transfer pairing, card-bill
  settlement tiers from caller-supplied card summaries (D-019), fail-closed warnings, evidence,
  and stable ordering, with golden reconciliation fixtures under `fixtures/reconcile/`
  (`core/tests/reconcile_golden.rs`).
- `core/src/filter.rs`: validated inclusive ISO date windows (`DateWindow`) and evidence rules
  for stage-6 filtering.
- `core/src/export.rs`: canonical ledger export of surviving rows — default full-provenance JSON
  (opt-in `ids` level) and lossy CSV, with sensitive-field exclusions, stable ordering, and
  round-trip/privacy tests (D-024; `core/tests/export_ledger.rs`).
- `core/src/targets.rs`: target mappings for hledger (balanced two-posting journal), Firefly III
  (bulk-API transaction groups), and Actual Budget (integer minor-unit transactions), with
  explicit account/category mapping (`TargetOptions`/`--target-map`), pending-review flags, and
  transfer/settlement isolation from income/expense (D-027; `core/tests/export_targets.rs`).
- `core/src/pipeline.rs`: in-memory fixture pipeline over caller-supplied file bytes — adapter
  detection, core PDF extraction, parsing, reconciliation/date-window filtering, enrichment,
  coverage checks, and export with recorded input SHA-256 hashes. `core/tests/pipeline_fixture.rs`
  covers all committed CSV/PDF fixtures end to end, including inclusive window boundaries and
  privacy checks (D-025).
- `shells/cli/` (`sumpair`): reference CLI harness that runs the pipeline over local `.pdf`/`.csv`
  files and writes JSON, CSV, hledger, Firefly III, or Actual Budget output, with
  `--from`/`--to`, `--provenance`, `--own-name`, `--rules`, `--target-map`, `--session-id`,
  `--account-label`, and `--output` options (D-025, D-027; tested in `shells/cli/tests/cli.rs`).
  For a synthetic fixture run:
  `cargo run -p sumpair-cli -- --from 2026-06-02 --to 2026-06-11 fixtures/generic_csv/sample.csv fixtures/hdfc_savings/sample.pdf fixtures/icici_savings/sample.pdf`.
- `core/src/enrich.rs`: ordered user provider/category rules (user rules first, higher priority
  first, case-insensitive word-boundary regex, first match wins) that fill payee/label/category
  without overwriting user edits; `core/src/coverage.rs` reports missing statement months per
  opaque account identity as session `coverage_gaps` plus warnings (never naming `account_key`).
- `core/src/store.rs` + `core/src/service.rs`: `Store` trait with an in-memory `MemoryStore`
  and `Service` orchestration for import, session lifecycle/edits, accounts/rules, commit-order
  ledger union, privacy-safe session views, and committed-ledger export across
  JSON/CSV/hledger/Firefly/Actual (D-028; `core/tests/store_sessions.rs`,
  `core/tests/service_import.rs`).
- `core/src/sqlite_store.rs` (opt-in `sqlite` feature): local SQLite persistence with versioned
  migrations, reopen survival for sessions/rows/edits/accounts/rules/salt, and the same
  lifecycle/ledger contract as the in-memory store. It is not yet wired into the CLI/FFI/Android
  shell (D-029; `core/tests/sqlite_store.rs`; run `cargo test -p sumpair-core --features sqlite`).
- `ffi/` (`sumpair-ffi`): versioned JSON-over-C ABI with a C header
  (`ffi/include/sumpair_ffi.h`) and panic-safe handle calls; ops mirror the service for import,
  sessions, edits, ledger, accounts/rules, and export. Account-key binding is intentionally not
  exposed yet; no UniFFI dependency (D-028; `ffi/tests/ffi_boundary.rs`).
- `tools/fixture_builder/`: deterministic synthetic PDF/CSV fixture generator driven by JSON
  specs in `fixtures/specs/` ([`tools/fixture_builder/README.md`](tools/fixture_builder/README.md)).

The Android app has not started; SQLite persistence exists as a backend but is not yet wired
into a user-facing shell. Next milestones: wire persistence into a shell (Android first; also
resolve D-021 cross-session occurrence/balance semantics), add the UI review/export flow, and
settle encrypted backup/at-rest protection (D-014). A personal, local-only script (`extract.py`,
not committed) was used to validate the idea on real statements; it is **not** the product and
will not be ported as-is (D-011).

**Publication note:** the repo excludes the prototype and personal artifacts — `extract.py`,
`.env`, `providers.csv`, and `output/` are gitignored and must never be committed (D-011, D-016).

## Principles

1. **Local-first.** Your statements never leave your device by default.
2. **Truth over tidiness.** Reconcile to real money movement, not to pretty categories.
3. **Explain every match.** Every merged or dropped row must say *why*.
4. **The bank is the source of truth** for amount and date; wrappers supply merchant context.
5. **No surprises.** No telemetry, no background calls, no hidden uploads.
6. **Fail loudly.** Unmatched, ambiguous, and unreconciled rows are surfaced, never silently dropped.
7. **Copy-left.** Improvements to the engine stay open (AGPL-3.0-only).

## How it works (target pipeline)

```
  PDF/CSV files
       |
       v
  [ source adapters ]   detect format, parse rows, extract refs + balances
       |
       v
  [ normalize ]         date, amount sign, description, payee, refs, source
       |
       v
  [ reconcile ]         dedupe -> merge wrappers (guarded) -> drop reversals -> pair own
                        transfers -> classify settlements
       |
       v
  [ enrich ]            provider mapping, categories (user rules first)
       |
       v
  [ review UI ]         show evidence, allow edits, confirm/dismiss
       |
       v
  one ledger  ->  CSV / JSON / Actual / Firefly / hledger
```

The stage order matters. See [`docs/RECONCILIATION.md`](docs/RECONCILIATION.md).

## Supported sources (planned, not final)

Started from HDFC + ICICI savings, CRED, and PhonePe. Coverage is **not limited to these**;
the long-term goal is a community-contributed adapter catalogue.

| Type | Examples (aspirational) |
|---|---|
| Bank savings/current (PDF, CSV, XLS) | HDFC, ICICI, SBI, Axis, Kotak, IDFC, Federal, ... |
| Credit cards (PDF) | ICICI, HDFC, Axis, SBI, Amex, ... |
| Wallets/UPI apps | PhonePe, Google Pay, Paytm, CRED |
| Generic | any CSV/Excel with a date + amount + narration |

## Repository layout

```
.
├── Cargo.toml              Rust workspace (one engine, thin shells — D-012)
├── README.md
├── AGENTS.md
├── LICENSE                 AGPL-3.0-only
├── CONTRIBUTING.md
├── CODE_OF_CONDUCT.md
├── SECURITY.md
├── CHANGELOG.md
├── .github/workflows/      CI: Rust fmt/clippy/test + fixture check
├── core/                   engine library + schemas (sumpair-core)
├── shells/
│   └── cli/                reference CLI harness (sumpair)
├── fixtures/               synthetic statements + specs only (no real data)
├── tools/
│   └── fixture_builder/    deterministic PDF/CSV fixture generator
└── docs/
    ├── VISION.md
    ├── INTENT.md
    ├── ROADMAP.md
    ├── ARCHITECTURE.md
    ├── DATA_MODEL.md
    ├── RECONCILIATION.md
    ├── EXPORT.md
    ├── PARSERS.md
    ├── PDF_BACKEND_BENCHMARK.md
    ├── TESTING.md
    ├── DECISIONS.md
    ├── RELEASE.md
    ├── PRIVACY.md
    └── GLOSSARY.md
```

`shells/android/`, `shells/ios/`, and `shells/web/` will arrive later over the same core. The
local prototype (`extract.py`, not committed) and personal artifacts (`.env`, `providers.csv`,
`output/`) are gitignored.

## Documentation index

| Doc | What it covers |
|---|---|
| [VISION](docs/VISION.md) | Problem, users, differentiation, non-goals |
| [ROADMAP](docs/ROADMAP.md) | Phases, deliverables, exit criteria |
| [ARCHITECTURE](docs/ARCHITECTURE.md) | Components, boundaries, data flow |
| [DATA_MODEL](docs/DATA_MODEL.md) | Normalized schema, evidence, sessions |
| [RECONCILIATION](docs/RECONCILIATION.md) | The core algorithm, rules, edge cases |
| [EXPORT](docs/EXPORT.md) | Canonical export shape, target mappings, provenance |
| [PARSERS](docs/PARSERS.md) | Adapter interface + how to add a bank |
| [TESTING](docs/TESTING.md) | Fixtures, golden tests, CI |
| [DECISIONS](docs/DECISIONS.md) | Architecture/decision log (ADRs) |
| [INTENT](docs/INTENT.md) | Origin story, market intent, and why the technical choices were made |
| [RELEASE](docs/RELEASE.md) | Versioning, artifacts, checklist |
| [PRIVACY](docs/PRIVACY.md) | Data handling, community catalog, AI |
| [GLOSSARY](docs/GLOSSARY.md) | Shared vocabulary |

## Contributing

Contributions are welcome — especially **statement format fixtures** (synthetic or fully
anonymized) and **parser adapters**. Read [`CONTRIBUTING.md`](CONTRIBUTING.md) first. Never
submit real statements, account numbers, names, or passwords.

## License

Licensed under the **GNU Affero General Public License v3.0 only (`AGPL-3.0-only`)**.
See [`LICENSE`](LICENSE) and the rationale in [`docs/DECISIONS.md`](docs/DECISIONS.md) (D-001).

AGPL is chosen for **maximum protection**: anyone who distributes the software, *or runs a
modified version as a network service*, must release their source under the same terms.
The license does **not** grant rights to the project name or logo (see trademark note in
[`docs/DECISIONS.md`](docs/DECISIONS.md)).

## Disclaimer

This software is provided "as is", without warranty of any kind. It is a bookkeeping aid, not
financial, tax, or legal advice. Always verify reconciled output against your official
statements before making decisions.
