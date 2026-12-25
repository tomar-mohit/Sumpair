# Architecture

> Status: planning plus Phase 0 implementation, Phase 1 foundation, and Phase 2 SQLite backend.
> Target design; core modules exist under `core/` (rows/adapters, core PDF extraction,
> normalization, reconciliation stages 1–6 including date-window filtering, canonical export,
> the in-memory pipeline, the session `Store` contract with `MemoryStore` and feature-gated
> `SqliteStore` with migrations, and orchestration `Service`), `shells/cli/` runs the reference
> CLI over synthetic fixtures, and `ffi/` (`sumpair-ffi`) exposes the versioned JSON-over-C ABI
> (D-028, D-029).
>
> Current reality: only the CLI shell exists as a user-facing shell and it is still single-run
> in-memory. Android/iOS/WASM UI code and shell wiring to SQLite do not; the reference prototype
> (`extract.py`) is local-only and not committed (see D-011).

## 1. Architectural principles

1. **Local-first.** The default process reads local files and writes local output. No server,
   no account, no telemetry.
2. **Pure core, thin shell.** Parsing and reconciliation are pure functions over plain data,
   independent of UI and storage. The UI only presents and edits.
3. **Adapter pattern for sources.** Every bank/format is a plug-in adapter behind one interface.
4. **Explicit evidence.** Rows carry *why* they matched, were merged, or were dropped.
5. **Deterministic.** Same inputs -> same outputs; stable ordering and IDs.
6. **Fail loudly.** Ambiguity becomes a visible warning or an "unmatched" row, not silence.
7. **Versioned data.** Normalized schema and adapters are versioned for forward-compat.

## 2. Component map

```
+-------------------------------------------------------------+
|                         Shell / UI                          |
|   (Android  |  CLI  |  browser WASM  |  Tauri)  [D-006]     |
+-----------------------------+-------------------------------+
                              |
                     (in-process calls only)
                              |
+-----------------------------v-------------------------------+
|                        Core Engine                          |
|                                                             |
|  +---------+   +-----------+   +-----------+   +---------+  |
|  | Adapters|-->| Normalize |-->| Reconcile |-->| Enrich  |  |
|  +---------+   +-----------+   +-----------+   +---------+  |
|        |                              |              |      |
|   per-source                    evidence          rules    |
|   parsers                    (match/drop/merge)  providers |
+--------+----------------------------------------------------+
         |                         |
   +-----v------+           +------v------+
   |  Fixtures  |           |  Session    |
   |  (tests)   |           |  store      |
   +------------+           | (Memory now)|
                            | (SQLite opt)|
                            +-------------+
                                   |
                              +----v----+
                              | Export  |
                              | CSV/JSON|
                              | + targets|
                              +---------+
```

## 3. Modules

### 3.1 Adapters (`adapters/`)
- One adapter per source family (e.g. `hdfc_savings_pdf`, `icici_savings_pdf`, `cred_pdf`,
  `phonepe_pdf`, `generic_csv`).
- Responsibilities: detect applicability, parse raw rows from extracted text, extract
  refs/balances, emit the opaque `account_key` (D-017), classify as bank vs. wrapper.
- PDF text extraction is **not** an adapter concern: the core owns it behind a trait and handles
  password-protected PDFs with a transient password (D-018). Adapters receive text, not files;
  shells pass bytes.
- Contract: see [`PARSERS.md`](PARSERS.md).
- Must not perform reconciliation or categorization.

### 3.2 Normalize (`normalize/`)
- Canonicalize dates, amounts, and signs.
- Derive amount sign from running balance where possible (`sign_from_balance`).
- Extract references (UTR/12-digit, HDFC 16-digit form, etc.).
- Attach source metadata (session `source_file_id` + optional sanitized label, adapter
  name/version, `account_key` (D-017), `account_id`/`account_label`). Raw filenames are never
  carried into rows (D-023).
- Emit the normalized row (see [`DATA_MODEL.md`](DATA_MODEL.md)).

### 3.3 Reconcile (`reconcile/`)
- Ordered stages; order is part of correctness:
  1. `dedupe` — collapse overlapping exports / duplicate rows.
  2. `merge_wrappers` — attach wallet/card rows to the bank (or card) row they paid through.
     Subject to the **merge guards** (ref-conflict, load-claim, plus the load-narration and
     settlement-target reserves) and wrapper→card targeting defined in
     `RECONCILIATION.md` §5.1–§5.2 (D-013, D-020). These guards close the wallet-top-up
     false-merge and card-funded double-count hazards; they are load-bearing — do not remove
     them or "fix" the hazard by reordering stages (`RECONCILIATION.md` §3, `DECISIONS.md`
     D-013 explains why reordering was rejected).
  3. `drop_reversals` — cancel an original with its reversal.
  4. `pair_own_transfers` — mark self-transfers (incl. wallet loads) so they are not
     income/expense.
  5. `classify_settlements` — mark card-bill payments as settlement, not spend, using the
     `settlement:*` tiers (see `RECONCILIATION.md` §8.1, D-019).
  6. `filter/sort` — apply date window and stable ordering (implemented here, D-025).
- Stage 7, `enrich`, follows in module §3.4; `RECONCILIATION.md` §3 numbers it in the same pipeline.
- **Coverage checks** (`RECONCILIATION.md` §14) run at session level after import, before
  review: they annotate the session with missing statement periods and never mutate rows.
- Each stage emits **evidence** and **warnings**; no silent drops.
- Phase 0 stages 1–6 are in `core/src/reconcile.rs` (date window via `core/src/filter.rs`);
  stage 7 enrichment is in `core/src/enrich.rs`, and session-level coverage checks are in
  `core/src/coverage.rs`.
- Detailed spec: [`RECONCILIATION.md`](RECONCILIATION.md).

### 3.4 Enrich (`enrich/`)
- Merchant normalization and provider/category mapping via user rules.
- Local rules first; optional community catalogue later (Phase 4).
- Never overwrites user edits; suggestions are separate fields.
- Phase 0 implementation: `core/src/enrich.rs` compiles ordered rules (user before
  community/builtin, priority descending, stable order) with case-insensitive word-boundary
  regex matching/validation, fills `payee`/`label`/`category` (`category_source: rule`), skips
  edited or `user`-categorized rows, and leaves unmatched rows untouched. The CLI loads rule
  arrays via `--rules <PATH>`; malformed JSON or invalid patterns fail the run.

### 3.5 Storage / Sessions (`store/`)
- Persist accounts, import sessions, rows, edits, and evidence.
- Every import is a **session** that can be reviewed, amended, and undone.
- Sessions can be fully deleted (rows + evidence wiped); user edits key off stable row IDs and
  survive re-runs (see `DATA_MODEL.md` §3).
- The ledger is the union of `committed` sessions, deduped across sessions by stable id; sessions
  stay reviewable/undoable as batches (D-021, `DATA_MODEL.md` §3.1).
- Phase 1 foundation (`core/src/store.rs`, D-028): object-safe fallible `Store: Send` trait plus
  in-memory `MemoryStore`; session lifecycle transitions, commit-order ledger union, append-only
  edits overlaid by row id, orphaned-edit surfacing, account/rule storage, and install-salt
  injection. Rows/service views omit `account_key` and raw filenames.
- Phase 2 SQLite backend (`core/src/sqlite_store.rs`, D-029): opt-in `sqlite` feature with
  `SqliteStore::open`/`open_in_memory`, transactional versioned migrations, and schema parity
  for sessions/rows/edits/accounts/keys/rules/salt/commit order.  Default and WASM builds stay
  pure-Rust without SQLite. Encryption/at-rest protection (D-014) and D-021 occurrence/balance
  semantics remain open, and no shell opens SQLite yet.

### 3.6 Export (`export/`)
- Canonical CSV and JSON (Phase 0 baseline in `core/src/export.rs`; D-024).
- Import/export bridges: hledger, Firefly III, and Actual Budget mapped in `core/src/targets.rs`
  (D-027); generic OFX/QIF later.
- Always export provenance: source, match evidence, session id.
- Canonical row shape, target mappings, and provenance levels: [`EXPORT.md`](EXPORT.md).

### 3.7 Session service and FFI boundary (Phase 1 foundation; D-028)
- `core/src/service.rs`: `Service` coordinates the existing pipeline with the `Store` for import,
  session lifecycle, edits, accounts/rules, ledger queries, and ledger export. Service views are
  privacy-safe: `SessionView`/`SessionSummary` redact `account_key`, and coverage gaps resolve to
  `account_id`/display label only. `ExportLedgerRequest`/`LedgerExportFormat` cover canonical
  JSON/CSV and hledger/Firefly/Actual output; exports resolve per-session input hashes first
  (`ExportOptions.source_file_hashes_by_session`) and use the latest committed session versions.
- `ffi/` (`sumpair-ffi`): versioned JSON-over-C ABI (`ffi/include/sumpair_ffi.h`,
  `sumpair_ffi_api_version` = 1, `sumpair_ffi_new`/`free`/`call`/`string_free`). Requests use
  `{"op":"<name>", ...}`; responses use `{"ok":true,"result":...}` or
  `{"ok":false,"error":{"code","message"}}`. File bytes and transient PDF passwords are
  base64/JSON inputs; the handle serializes an `Engine` under a mutex and calls are panic-safe.
  Ops cover import, session queries/lifecycle, edits, ledger, accounts/rules, and export.
  Account-key derivation/binding/listing is deliberately not exposed until a confirmation flow is
  designed. No UniFFI dependency in Phase 1.
- Explicit unsafe scope: `unsafe_code = "forbid"` remains for core/CLI; only `sumpair-ffi` owns
  its C ABI `unsafe` with `unsafe_op_in_unsafe_fn = "deny"`. SQLite backend failures map to
  `StoreError::Storage` and the FFI `storage_error` code without exposing stored secrets.

### 3.8 In-memory pipeline and CLI harness (Phase 0)
- `core/src/pipeline.rs` (D-025) orchestrates caller-supplied file bytes in memory: built-in
  adapter detection, core-owned PDF extraction/UTF-8 CSV parsing, normalization, reconciliation
  with optional inclusive date window, rule enrichment, session coverage-gap checks, and
  canonical export. It assigns opaque `input-N` `source_file_id`s in input order, records input
  SHA-256 hashes, and aggregates parse/coverage warnings without naming `account_key`.
- Input errors abort the in-memory run with an opaque input index; partial-failure session
  semantics are deferred until storage exists (D-021). The pipeline makes no network calls.
- `shells/cli/` is a thin harness over the pipeline: file reading, argument parsing, transient
  passwordless PDF input, per-run account salt, stderr warnings, and stdout/`--output` export.
  Raw filenames are never copied into rows, evidence, warnings, or CLI errors; encrypted PDF
  passwords are not exposed by the CLI yet.

## 4. Data flow (single run)

```
files
  -> detect adapters
  -> parse (adapter)            -> raw rows + per-source metadata
  -> normalize                  -> normalized rows (signed amounts, refs, balances)
  -> dedupe                     -> drop duplicate/overlapping rows (+evidence)
  -> merge_wrappers             -> target rows (bank/card) gain merchant hint (+evidence;
                                  guards: ref-conflict, load-claim, reserves — D-013/D-020)
  -> drop_reversals             -> original+reversal removed (+evidence)
  -> pair_own_transfers         -> marked transfers incl. wallet loads (+evidence)
   -> classify_settlements       -> card-bill payments marked settlement (+evidence)
   -> filter/sort                -> date window + stable ordering
   -> enrich                     -> categories/labels (user rules)
  -> coverage check              -> session coverage_gaps warning (no row mutation)
  -> review (human)             -> edits
  -> persist session
  -> export
```

Invariant: **the bank row is authoritative** for amount and date; wrapper rows supply context
only. See `RECONCILIATION.md`.

## 5. Platform & technology (decisions)

Structure (see D-012): **one core engine, thin shells over it** — CLI first (reference wrapper
+ test harness), Android as the first user-facing shell, iOS later via FFI, WASM/desktop later.
Engine language: **Rust single core** (D-006 accepted). Layout (workspace scaffold started in
Phase 0 with `core/` and `shells/cli/`; `ffi/` added in the Phase 1 foundation, D-028):

```
core/                 engine library + schemas + fixtures contract
ffi/                  JSON-over-C ABI crate (`sumpair-ffi`) + C header/tests
shells/cli/           reference CLI wrapper
shells/android/       first user-facing shell (Kotlin/Compose)
shells/ios/           later (Swift/Obj-C via FFI)
shells/web/           later (WASM)
fixtures/             synthetic statements + golden outputs (long-lived assets)
docs/                 this design set
```

**Technology decisions:**
- **Core:** Rust, compiled to a static library with a stable C/FFI boundary. Kotlin (Android via
  JNI over the JSON-over-C ABI), Swift/Obj-C (iOS via FFI), and WASM shells call into the same
  core; UniFFI is not adopted in the Phase 1 foundation (D-028). The core is pure logic: integer
  minor units, deterministic IDs, evidence, no floats. **PDF text extraction
  is part of the core** behind an internal trait (D-018): shells pass file bytes + a transient
  password and never extract text themselves. This keeps one deterministic extraction path across
  platforms; the backend (candidate: PDFium bindings) remains swappable.
- **Storage:** SQLite embedded behind the `Store` trait (D-015). The Phase 1 `MemoryStore` and
  `Service` (D-028) are joined by a feature-gated `SqliteStore` with versioned migrations
  (D-029); SQLite is not yet wired into shells/FFI. At-rest encryption/encrypted backup (D-014)
  and D-021 occurrence/balance semantics remain before Phase 2 ships.
- **Why not Python/TS:** a Python core would require a rewrite for iOS and is not pursued; a
  TS/WASM-first core weakens the desktop/Android story and PDF perf in-browser.

Shells remain Android app (Kotlin/Compose), browser-only WASM, Tauri desktop, and CLI-first
(D-006). The core must target CLI + Android + iOS + WASM from one codebase; Schemas + golden
fixtures are the portable contract between implementations.

## 6. Non-functional requirements

- **Privacy:** no outbound network by default; verifiable in tests/CI.
- **Determinism:** stable sort keys and IDs.
- **Performance:** handle large statements (hundreds of pages) within reasonable memory.
- **Robustness:** malformed rows produce warnings, never crashes that lose data.
- **Portability:** export in open formats; no lock-in.
- **No silent off-device copies:** the local store must be excluded from platform cloud
  backup/sync (Android `allowBackup`/data-extraction rules, desktop sync folders are the
  user's choice) — see §7.
- **Accessibility:** review UI usable with keyboard and screen readers.

## 7. Security & privacy posture

- Never store or request credentials, OTPs, PINs, or net-banking passwords.
- Statement passwords are used transiently to open a PDF and never persisted.
- No logging of statement contents, account numbers, names, raw filenames, or `account_key` in
  production logs or evidence detail (D-017, D-023).
- Disable platform cloud backup of the store (e.g. Android `android:allowBackup="false"` /
  exclude databases from extraction rules) so statements are not silently copied off-device.
- **Encrypted full-store backup (D-014, proposed):** because cloud backup is disabled, the app
  provides a *user-initiated, local-only, encrypted export of the whole store* (sessions,
  rows, edits, rules) as a single restore file. Never automatic, never uploaded; distinct from
  the ledger export (`EXPORT.md`). Format/KDF TBD; must be settled before Phase 2 persistence
  ships. This is the mechanism behind PRIVACY.md §7's "user's own backup responsibility".
- Session deletion wipes rows and evidence; there is no hidden retention (see `DATA_MODEL.md` §3).
- **Open question:** at-rest protection of the local store beyond excluding cloud backup
  (e.g. OS keystore / encryption) is not specified.
- See [`PRIVACY.md`](PRIVACY.md) and [`SECURITY.md`](../SECURITY.md).

## 8. Open questions

**Resolved (see ADRs):**

- Engine language: Rust single core (D-006). No spike.
- PDF text extraction: owned by the core behind a trait (D-018); pure-Rust backend selected
  after the Phase 0 benchmark (D-026, [`PDF_BACKEND_BENCHMARK.md`](PDF_BACKEND_BENCHMARK.md)).
- Account identity: local salted `account_key` (D-017).
- Merge guards and reserves (D-013, D-020); settlement tiers (D-019).
- Storage backend: SQLite embedded behind `Store` (D-015, D-029); `MemoryStore` remains the
  default/test backend and SQLite is opt-in until a shell opens it.
- Sign inference fails closed (D-022); file provenance is hash-based (D-023).
- Canonical export defaults (D-024); inclusive date-window filtering and the in-memory
  pipeline/CLI harness (D-025); target mappings for hledger/Firefly III/Actual Budget (D-027).

**Still open:**

- Shell tech per platform, confirm at Phase 1 (order set: CLI -> Android -> WASM/desktop).
- Adapter-version compatibility with stored sessions.
- Community catalogue protocol (transport, moderation, trust).
- Encrypted backup export format, KDF, and restore/migration semantics (D-014).
- Cross-session ledger details (D-021):
  - Scope of `occurrence` across overlapping/superset re-imports, and the effect on edit survival
    (`DATA_MODEL.md` §1).
  - Cumulative balance continuity (closing N vs. opening N+1) across sessions
    (`RECONCILIATION.md` §14).
- Reconciliation semantics with no ADR yet:
  - How to represent a partial-reversal residual without breaking stable content-based `id`s or
    the bank-authoritative amount (`RECONCILIATION.md` §6, `DATA_MODEL.md` §1).
  - Policy for true duplicate rows inside one statement vs. two genuine identical payments kept
    apart by `occurrence` (`RECONCILIATION.md` §4).
  - Per-source match windows / T+1 posting lag; "within 1 day" is only a current default
    (`RECONCILIATION.md` §5, §7).
  - Meaning of `source_status: failed | pending` in the ledger and across sources
    (`DATA_MODEL.md` §1).
  - Precision/recall ground truth and threshold (`VISION.md` §8, `TESTING.md` §5).

## Related docs

- [ROADMAP](ROADMAP.md) · [DATA_MODEL](DATA_MODEL.md) · [RECONCILIATION](RECONCILIATION.md) ·
  [PARSERS](PARSERS.md) · [EXPORT](EXPORT.md) · [DECISIONS](DECISIONS.md)
