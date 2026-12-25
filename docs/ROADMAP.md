# Roadmap

> Status: Phase 0 engine extraction implemented; Phase 1 foundation started (store abstraction,
> session service, JSON-over-C FFI; D-028) and the Phase 2 SQLite backend/migrations landed
> (D-029). The Android MVP, shell persistence wiring, and remaining Phase 2 semantics remain
> plans. Checkboxes reflect current implementation state; later phases remain plans.

## Guiding rule

Ship **one trustworthy flow** before adding breadth. Reconciliation correctness outranks bank
count, charts, AI, and integrations.

## Milestone overview

| Phase | Theme | Core outcome |
|---|---|---|
| 0 | Engine extraction | Pure, testable reconciliation library with no personal data |
| 1 | MVP app | Local drag-drop app: import -> reconcile -> review -> export |
| 2 | Coverage | More banks/cards/formats, CSV/Excel, persistence, sessions |
| 3 | Trust UX | Evidence, undo, split/merge, import history |
| 4 | Community | Opt-in merchant catalogue (privacy-preserving) |
| 5 | Insight | Budgets, recurring, habits, optional local/BYO-key AI |
| 6 | Integrations (parked) | Partner-mediated AA/bank feeds only if privacy holds |

## Implementation snapshot (through D-029)

**Done now:**
- Phase 0 engine: adapters (generic CSV, HDFC/ICICI savings PDFs), core PDF extraction,
  normalization/sign/integrity, reconcile stages 1-6 with golden fixtures, ordered rule
  enrichment, coverage-gap checks, canonical JSON/CSV export, hledger/Firefly/Actual targets,
  in-memory pipeline, and the reference CLI harness.
- Phase 1 foundation: `Store` trait + `MemoryStore` (D-028), `Service` import/session/edits/
  accounts/rules/ledger/export orchestration, privacy-safe views, and the JSON-over-C FFI crate
  with C header and boundary tests.
- Phase 2 backend start: feature-gated SQLite `SqliteStore` with transactional versioned
  migrations, reopen persistence, and contract parity with `MemoryStore` (D-029). Default/WASM
  builds exclude SQLite.

**Next up:**
- Wire persistence into a shell (FFI/CLI first, then Android UI) so a non-developer can import,
  review/edit, commit/undo, and export across restarts.
- Build the Android/Compose review-and-export flow over the existing FFI ops.
- Resolve D-021 `occurrence`/superset-import and cumulative balance-continuity semantics before
  calling Phase 2 persistence shippable; settle at-rest protection and encrypted backup (D-014).

**Not yet started/landed:**
- Android/iOS/WASM/desktop shells, SQLite wiring in FFI/CLI, partial-failure sessions, at-rest
  encryption, encrypted backup, rules/accounts UI, OCR for scanned PDFs, and Phase 2+ catalogue
  breadth.

---

## Phase 0 — Engine extraction

**Goal:** Rewrite the pipeline demonstrated by the personal script as a clean, general library —
informed by the prototype, not ported from it (D-011).

> The current personal script (`extract.py`, local-only, not committed) is a prototype, not the
> app. It will not be ported as-is (see D-011).

Deliverables:

- **Engine language decision (D-006, accepted):** Rust single core with a stable C/FFI boundary;
  Kotlin/Compose Android shell first, iOS via FFI later, WASM/desktop later. No formal spike
  required; the choice is validated by intent (one core, every shell; reconciliation as moot;
  offline-first).
- Extract the pipeline into modules: `adapters/`, `normalize/`, `reconcile/`, `enrich/`, `export/`.
  Adapters, normalization, reconcile stages 1–6 (including date-window filtering), the canonical
  JSON/CSV export baseline, and the in-memory pipeline/CLI harness (`export.rs`, `filter.rs`,
  `pipeline.rs`; D-024, D-025), ordered user-rule enrichment (`enrich.rs`), session coverage-gap
  checks (`coverage.rs`), and target export mappings (`targets.rs`; hledger, Firefly III,
  Actual Budget; D-027) have landed.
- Define the `SourceAdapter` interface and the normalized row schema.
- **Fixture-builder tooling (priority):** a script that emits synthetic statement PDFs/CSVs from
  declarative row data, so fixtures for wrapped narrations, multi-page footers, and encrypted
  samples are generated, not hand-crafted (`PARSERS.md` §5). Contributors must not hand-craft
  PDFs per edge case.
- Remove all personal and environment-specific data from any reference use of `extract.py`
  (D-016): own-name regex, `.env` statement password, hardcoded default `--from` date, personal
  `providers.csv` seed. Product code starts fresh with synthetic fixtures and user-configured
  own-name patterns.
- Author synthetic fixtures for every supported source (see `fixtures/README.md` layout).
- Golden-file tests for the reconcile stages — **including the D-013 merge-guard vectors**
  (`RECONCILIATION.md` §16): top-up false-merge, ref-conflict, load-claim, wrapper→card.
  Implemented for the Phase 0 reconciliation baseline in `fixtures/reconcile/` with 13 reviewed
  scenarios (`core/tests/reconcile_golden.rs`).
- Document the algorithm in `RECONCILIATION.md` (done at spec level).
- **Storage (D-015):** SQLite embedded behind the `Store` abstraction, Phase 2. Phase 0 ran
  in-memory only; the Phase 1 foundation added `Store` + `MemoryStore` (D-028), and the Phase 2
  SQLite backend/migrations are behind the opt-in `sqlite` feature (D-029). No shell opens it
  yet.
- **Account identity (D-017):** local salted `account_key` so pairing/coverage work without a
  store; never exported.
- **PDF extraction ownership (D-018):** core-owned extraction trait; Phase 0 benchmark keeps
  the pure-Rust backend (D-026, [`PDF_BACKEND_BENCHMARK.md`](PDF_BACKEND_BENCHMARK.md)).
- **Fail-closed sign (D-022)** and **hash-based file provenance (D-023)** in the row schema.

Exit criteria:

- [x] Engine language set to Rust (D-006 accepted; shells: Android CLI-first reference, Kotlin/Compose first UI).
- [x] Engine runs on fixtures only; no real-data dependency.
- [x] Deterministic output for a given fixture set.
- [x] Every pipeline stage is unit-testable in isolation.
- [x] Merge-guard test vectors green (D-013) **and** the D-020 refinements (reversed wrapper,
      ref-less top-up, ref-less wrapper vs card bill).
- [x] Settlement-tier test vectors green (D-019), including partial and multi-card ambiguity
      (unit vectors; card statement summaries are caller-supplied until a card adapter exists).
- [x] Account identity works without a store (D-017); sign-unknown rows fail closed (D-022).
- [x] `extract.py` personal assumptions scrubbed from any product reference (D-016); the file
      itself stays local-only/gitignored and is never published or packaged.
- [x] Fixture-builder can emit at least one PDF per supported source from declarative row data.
- [x] PDF extraction backend benchmarked (text quality, WASM size, performance — D-018/D-026;
      [`PDF_BACKEND_BENCHMARK.md`](PDF_BACKEND_BENCHMARK.md)).
- [x] No secrets or personal identifiers anywhere in the repo (tracked-file scan; synthetic
      fixtures only; local prototype/artifacts never tracked).
- [x] No storage dependency in Phase 0 (in-memory engine only).
- [x] Target mappings implemented for hledger, Firefly III, and Actual Budget (D-027).

Risks: over-fitting to the original two banks; premature abstraction; hand-crafted PDF fixtures
scaling poorly without the fixture-builder.

---

## Phase 1 — MVP app

**Goal:** A local-first app that a non-developer can run.

Deliverables:

- [x] Foundation slice (D-028): `Store` trait + in-memory `MemoryStore`, `Service` session
      lifecycle/edits/accounts/rules/committed ledger/export, and versioned JSON-over-C FFI
      (`ffi/`, C header, boundary tests).
- [ ] Local UI: **Android app (Kotlin/Compose)** as the first user-facing shell (D-006). The CLI
      exists from Phase 0 as the reference wrapper/test harness; browser WASM and Tauri desktop
      are later shells, not Phase 1 deliverables.
- Drag-and-drop import with automatic source detection.
- Reconciliation across **2–3 banks + 1 wrapper**.
- Review table: edit merchant/category, confirm/dismiss matches, see evidence.
- Export: normalized CSV + JSON; open-in / export-for Actual, Firefly, hledger.
- No network calls by default (documented and testable).

Exit criteria:

- [ ] A new user can go from PDFs to a trustworthy ledger with no docs.
- [ ] Ambiguous rows are surfaced with a reason, never dropped silently.
- [ ] Default run performs zero network egress (verified in tests).
- [ ] Reconcile output matches golden expectations on fixtures.

Risks: PDF layout variance; password-protected PDFs; large-file memory.

---

## Phase 2 — Coverage & durability

**Goal:** Make the catalogue useful and the workflow repeatable.

**Status:** started — SQLite backend/migrations landed (D-029); shell wiring, D-021 semantics,
encrypted backup, and catalogue breadth remain planned.

Deliverables:

- Community adapter model: fixtures + parser per bank/format, versioned.
- CSV/Excel generic adapter with column mapping.
- Credit-card statements (annual + monthly layouts).
- Overlapping-export de-duplication generalized beyond CRED.
- Manual entries and cash.
- [x] SQLite store backend + versioned migrations behind `Store` (D-029); default/WASM builds
      exclude it via the opt-in `sqlite` feature.
- [ ] Shell wiring for local persistence and **import sessions**: each import is a reviewable
      batch (CLI/FFI/Android do not open SQLite yet).
- **Cross-session ledger** (D-021): settle `occurrence`/superset-import semantics and cumulative
  balance continuity; default export includes committed sessions only.
- **Encrypted full-store backup export** (D-014): format/KDF settled before this phase ships;
  user-initiated, local-only, restores sessions/rows/edits/rules.
- Rules UI for provider/category mapping.

Exit criteria:

- [ ] >= 6 sources supported (banks + wrapper + generic CSV).
- [ ] Re-importing an overlapping period does not duplicate rows.
- [ ] A user can undo or amend an import session.
- [ ] New adapter requires only a fixture + adapter, no core changes.

---

## Phase 3 — Trust UX

**Goal:** Make reconciliation explainable and reversible.

Deliverables:

- Side-by-side source vs. ledger view.
- "Why did this match?" panel (ref, exact, discount tier, name, reversal pair, transfer pair).
- Split/merge, manual linking, and bulk review.
- Full undo/redo per session; change log.

Exit criteria:

- [ ] Every auto-decision is inspectable and overridable.
- [ ] Any session can be fully rolled back.
- [ ] No silent drops anywhere in the pipeline.

---

## Phase 4 — Community merchant catalogue

**Goal:** Solve the UPI-name problem without collecting personal data.

Deliverables:

- Opt-in contribution of **normalized payee/UPI-handle -> category** mappings only.
- Client-side normalization; no amounts, dates, refs, IDs, or free-text narration.
- Moderation and abuse controls; local overrides always win.
- Offline-first local cache; contribution never blocks the app.

Exit criteria:

- [ ] Contributions provably contain no personal fields.
- [ ] Users can opt out and still get full functionality locally.
- [ ] Catalogue improves coverage on a held-out fixture set.

Risks: privacy leakage, spam, moderation burden, legal review.

---

## Phase 5 — Insight

**Goal:** Turn a clean ledger into decisions.

Deliverables:

- Monthly review, budgets, recurring/subscription detection.
- "What changed" and outlier detection, computed locally.
- Optional AI insights: on-device or bring-your-own-key; opt-in and off by default.

Exit criteria:

- [ ] Insights work fully offline.
- [ ] Opt-in AI sends only explicitly approved data (documented threat model).
- [ ] No default telemetry.

---

## Phase 6 — Integrations (parked)

**Goal:** Explore regulated data feeds without breaking the privacy model.

Notes:

- Account Aggregator requires FIU status/partnership; not viable solo.
- Direct bank/card APIs are inconsistent and often credential-based (rejected).
- Only pursue partner-mediated, consent-based, read-only options that preserve local-first.

No commitments. See DECISIONS D-003.

## Explicitly out of scope for now

- Cloud sync, accounts, or hosted processing of user statements.
- SMS scraping.
- Payments/credit.
- ~~Mobile-native app~~ — reopened: an Android app is now the leading shell candidate (D-006).

## Related docs

- [ARCHITECTURE](ARCHITECTURE.md)
- [RECONCILIATION](RECONCILIATION.md)
- [DECISIONS](DECISIONS.md)
- [RELEASE](RELEASE.md)
