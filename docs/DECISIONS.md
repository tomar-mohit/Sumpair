# Decisions (ADR log)

> Architecture/Decision Records. Each decision gets an ID, context, decision, and consequences.
> Add a new entry rather than editing history; supersede explicitly.

## How to use

- Format: `D-XXX: Title` with **Status**, **Context**, **Decision**, **Consequences**.
- Status: `proposed`, `accepted`, `superseded by D-YYY`, `rejected`.
- One decision per concern; link related docs.

---

## D-001: License — AGPL-3.0-only

**Status:** accepted (pending final copyright-holder name)

**Context:** The goal is *maximum legal protection* for the project and its reconciliation engine,
including against closed-source forks and against re-hosting as a proprietary network service.

**Options considered:**

| License | Copyleft | Network/SaaS clause | Patent grant | Notes |
|---|---|---|---|---|
| MIT / Apache-2.0 | No (permissive) | No | Apache yes | Anyone can take it private. Not "maximum protection". |
| GPL-3.0 | Strong | **No** | explicit | A company could run a modified version as SaaS without publishing. |
| **AGPL-3.0** | Strong | **Yes** | explicit | Closes the SaaS loophole; strongest standard copyleft. |
| AGPL-3.0-only | Strong | Yes | explicit | Same as above, no auto-upgrade to future versions. |

(Note: there is no "Apache v3"; the current Apache license is 2.0.)

**Decision:** Use **AGPL-3.0-only**. Full text in [`../LICENSE`](../LICENSE).

**Consequences:**

- Anyone distributing the software, or **running a modified version as a network service**, must
  release source under AGPL.
- Maximum protection, but **lower adoption** than permissive licenses; some companies ban AGPL.
- To keep the option of future **dual licensing**, all contributors must assign or sign a CLA
  (open question, see D-008). Without a CLA, dual licensing is not possible.
- The license does **not** protect the **name/logo**; a trademark policy is separate (see D-009).
- This is a legal choice, not a security measure.

---

## D-002: Local-first, no telemetry

**Status:** accepted

**Context:** The core value and trust proposition is privacy. Any server-side data or telemetry
undermines it.

**Decision:** No accounts, no cloud processing, no outbound network calls by default. Optional
features that need the network (community catalogue, AI) are opt-in and documented.

**Consequences:** Harder to gather analytics; must design for offline first; privacy is testable
and provable. Related: `PRIVACY.md`, `TESTING.md` §8.

---

## D-003: PDF/CSV import first; Account Aggregator parked

**Status:** accepted

**Context:** India's Account Aggregator framework is regulated (FIU status, capital, compliance).
A free open-source project cannot realistically be an FIU.

**Decision:** Build the product on user-provided statement files (PDF/CSV/Excel). Treat AA and
direct bank feeds as far-future, partner-dependent, and **not promised**.

**Consequences:** Parsing/reconciliation robustness becomes the moat; no regulatory burden now.
Related: `VISION.md` §2, `ROADMAP.md` Phase 6.

---

## D-004: Reconciliation engine is the core IP

**Status:** accepted

**Context:** PDF→CSV is commoditized. The defensible, hard-won value is wrapper merging, reversal
handling, own-transfer pairing, discount reconciliation, and explainable evidence.

**Decision:** Invest in a clean, tested reconciliation core before breadth (banks) or features
(charts/AI).

**Consequences:** Phase 0/1 focus on the engine + one flow. Related: `RECONCILIATION.md`.

---

## D-005: Fixtures are synthetic/anonymized only

**Status:** accepted

**Context:** Committing real statements would leak personal data and break user trust.

**Decision:** Only synthetic or fully anonymized fixtures enter the repo; every bug fix adds a
synthetic repro.

**Consequences:** Some bugs need synthetic reproduction; test data policy enforced in review.

---

## D-006: Application shell — ACCEPTED (Android-first, Rust core)

**Status:** accepted

**Context:** Need a local-first UI that non-developers can use. The project began as a personal
script (`extract.py`) to sequence transactions by date across multiple banks/wallets; the
reconciliation engine (dedupe, wrapper merge, reversals, own-transfers, discounts, evidence)
is the defensible core IP, not PDF parsing or a UI framework. Target users: privacy-conscious
people with multiple accounts/cards/wallets, starting in India, iPhone possible later, and a
possible evolved finance app far beyond the horizon (monetization not ruled out but not the
near-term focus).

**Options considered:** Android app (Kotlin/Compose); browser-only WASM; Tauri desktop; CLI-first.
Engine-language candidates: Rust single-core vs Python throwaway spike vs TS/WASM-first.

**Decision:**
- **Shell:** Android app (Kotlin/Compose) is the first user-facing shell; CLI exists from Phase 0
  as the reference wrapper and test harness. iPhone/iOS is a later shell via the same core FFI.
- **Engine language:** Rust as a single portable core (CLI + Android via JNI/UniFFI + WASM +
  iOS via FFI). No formal spike is required; the choice is validated by intent (one core, every
  shell; PDF/reconciliation logic as moot; offline-first; small APK; no runtime to bundle).
  A Python spike would require a rewrite for iOS and is not pursued.

**Consequences:**
- Engine stays shell-agnostic behind a stable C/FFI boundary; shells only present/edit, never
  re-implement parsing or reconciliation (see D-012).
- Android is the first user-facing shell; CLI is the reference wrapper/test harness from Phase 0.
- The core must compile to a static library callable from Kotlin (JNI/UniFFI), Swift/Obj-C (iOS
  FFI), and WASM; keep the core pure logic (integer minor units, deterministic IDs, evidence)
  and platform-specific PDF extraction in the shell/JNI layer where needed.
- This ADR replaces the previous "time-boxed spike" language; no spike exit criteria remain.

## D-007: No credentials, ever

**Status:** accepted

**Decision:** The product never requests or stores bank credentials, OTPs, PINs, or net-banking
passwords. Statement PDF passwords are used transiently, never persisted.

**Consequences:** No credential-based bank integrations, now or later. Related: `PRIVACY.md`, `SECURITY.md`.

---

## D-008: Contributor licensing — OPEN

**Status:** proposed

**Context:** AGPL is the base license. A CLA would enable future dual licensing; a DCO is lighter.

**Decision:** TBD — choose CLA vs. DCO (and copyright ownership) before accepting code.

**Consequences:** If CLA desired, add it to `CONTRIBUTING.md` before the first code PR.

---

## D-009: Trademark / brand — Sumpair

**Status:** accepted (name chosen 2026-12-11; formal clearance pending)

**Context:** A license does not protect the project name/logo; forks could misrepresent.

**Decision:** Adopt **Sumpair** ("sum + pair": totals plus transaction pairing) as the project
name, retiring the `expense` working title. It was screened on 2026-12-11 via IANA/registry RDAP
(domain registration), `github.com/<name>`, and npm: `.com`, `.app`, `.org`, `.dev`, the GitHub
handle, and the npm package were all free, and no finance product of that name was found (only a
C++ function name and SUMPAR, an aerospace firm one letter off).

Screening evidence:

| Candidate | Idea | `.com` | `.app` / `.org` / `.dev` | GitHub / npm | Collision notes |
|---|---|---|---|---|---|
| **Sumpair** | sum + pair (totals + transaction pairing) | available | all available | available / available | only a C++ function name and SUMPAR (aerospace, one letter off); no finance product — **chosen** |
| **Sumkira** | coined, "sum" + soft ending | available | all available | available / available | no direct hit; Sumira (healthcare) and Sumikura (manufacturing) are adjacent |
| **Reconpair** | recon + pair | available | all available | available / available | no product found; "recon" reads security/military |
| **Pairjoin** | pair + join | available | all available | available / available | generic programming phrase; no product |
| ~~Koncila~~ | coined from "concile" | available | all available | available / available | **rejected** — KONCILIA is established bank-reconciliation software |
| Samanjas | literal "reconciliation" | taken | app + dev available | taken / available | best meaning, but namespace blocked |
| Tulan | "weighing / balance" | taken | dev only | taken / available | blocked |

**Decision rule:** If formal clearance fails for Sumpair, fall back to the next clean candidate
(**Sumkira**), then **Reconpair** / **Pairjoin**.

Earlier rejects (existing finance products): `Lekh`/`Lekha`/`Lekhhaa`, `Jod`, `Sahi`, `Hisab`,
`Praman`, `Sthir`, `Ledgerly`, `Khata`/`KhataBook`/`Vyapar`/`Milaap`/`Tally`; `expense` is generic
and effectively untrademarkable.

**Consequences:** Before public use, run a formal trademark search (IN class 9/36/42, US class
9/42), check the Play Store name, and register `sumpair.com` (plus `.app`/`.org`/`.dev`) promptly.
Domain checks are a snapshot, not legal advice. The local repo folder and package identifiers can
keep `expense` until code starts. Related: `README.md`.

---

## D-010: Community catalogue privacy shape — OPEN (Phase 4)

**Status:** proposed

**Context:** Crowd-sourcing merchant categories risks leaking personal data.

**Decision sketch:** Contribute only normalized `payee/UPI-handle -> category` mappings; no
amounts, dates, refs, IDs, or free-text. Opt-in, moderated, locally overridable.

**Consequences:** Requires normalization + moderation design before Phase 4.

---

## D-011: `extract.py` is a local prototype, not product code

**Status:** accepted

**Context:** The reconciliation idea was first validated with a personal Python script
(`extract.py`) run manually on real statements in this folder. It assumes personal data
(own-name regex, statement password from `.env`, personal `providers.csv`) and was written
before the decision to build an app.

**Decision:** Keep `extract.py` at the repo root as a reference prototype only. It is **not**
ported as-is into the Android app or engine; product code starts fresh with synthetic fixtures.
Its local inputs and outputs stay gitignored.

**Consequences:** A new session must not mistake `extract.py` for the app or expect the
documented `core/`/`shells/` structure to exist. The prototype can be moved or deleted once
the engine exists. Related: `../AGENTS.md`, D-006, D-012.

---

## D-012: Core engine + thin shells in one repo

**Status:** accepted

**Context:** The engine must serve several shells (CLI, Android, iOS via FFI, browser WASM,
desktop) without forking reconciliation logic. Two separate repos were considered.

**Decision:**

- One repo, `core/` (engine library + schemas + fixtures contract) plus `shells/` (thin
  wrappers: `cli`, `android` first, later `ios`, `web`/desktop). Shells only present/edit;
  they never re-implement parsing or reconciliation.
- The cross-shell contract is the versioned schema (`DATA_MODEL.md`) plus golden fixtures,
  not a language-specific API. Engine language is Rust (D-006) with a stable C/FFI boundary.
- Android is the first user-facing shell (D-006); CLI exists from Phase 0 as the reference
  wrapper and test harness.

**Consequences:**

- One repo avoids contract duplication and version skew between engine and shells; revisit
  splitting only if team/tooling needs diverge.
- Engine language portability becomes a hard constraint (see D-006): pick an implementation
  that can target CLI + Android + WASM, or budget for a rewrite.
- Fixtures and schemas are the long-lived assets; shell code is disposable by comparison.

---

## D-013: Merge-stage hardening — guards instead of reordering

**Status:** accepted (spec-level; implementation lands with Phase 0)

**Context:** The 2026-12-10 design review found two double-count / mis-merge hazards in the
spec as written:

1. **Wallet top-up false-merge.** `merge_wrappers` runs before `pair_own_transfers`, and the
   `exact` tier matches same sign + same amount + bank date within 1 day. Scenario: load
   ₹1000 into a wallet (bank debit −1000), then spend ₹1000 from that wallet the same day
   (wallet debit −1000). The wallet **payment** row can claim the bank **top-up** row via
   `exact` — same sign, same amount, same day — even though the two rows are unrelated (the
   top-up's true counterpart is the wallet *credit*, which has the opposite sign and never
   matched `exact` in the first place).
2. **Card-funded wrapper spend has no target.** `merge_wrappers` only attaches wrapper rows to
   *bank* rows, but a wallet payment funded by a credit card has no bank row for the spend
   (the bank only ever sees the later bill payment). If the user loads both the wallet and
   the card statement, the wallet row and the card row can both survive as spend — the exact
   double-count this project exists to prevent.

**Alternatives considered:**

| Option | Verdict | Why |
|---|---|---|
| Reorder: run a ref-based own-transfer pre-pass before merge | **Rejected** | Interacts badly with `drop_reversals` (which must run after merge but before the main transfer pass): a reversed self-transfer could be claimed as a transfer before its reversal is cancelled, or the pre-pass would need reversal-awareness — i.e. it re-implements ordering constraints inside a sub-pass. Higher blast radius (stage list in `RECONCILIATION.md` §3 and `ARCHITECTURE.md` §3.3/§4) for the same protection. |
| Guards inside `merge_wrappers` (chosen) | **Accepted** | No stage order changes; the two hazards are closed by tightening *when* `exact` may fire and *which bank rows* are eligible. Fail-closed: blocked claims fall through to `unmatched`/`own_transfer`, which are surfaced — never silently dropped. |

**Decision:** two guards in `merge_wrappers` plus a second merge target:

1. **Ref-conflict guard** — the `exact` tier does not fire when both rows carry typed refs and
   none are equal. (The `ref` tier already requires same-type equality; `exact` previously
   ignored refs entirely, which is the hole.)
2. **Load-claim guard** — a bank row that shares a typed ref with an opposite-sign row (a
   wallet-load / transfer leg) is excluded from wrapper merge; that ref is reserved for
   `pair_own_transfers`.
3. **Wrapper→card targeting** — wrapper rows may also attach to card rows (`source_kind: card`)
   using the same tiers; bank rows are claimed first, then card rows; a row is consumed at most
   once across all targets. The card row is authoritative for amount/date, consistent with
   `RECONCILIATION.md` §2.

Full spec: `RECONCILIATION.md` §5 (Guards). Test vectors: `RECONCILIATION.md` §16.

**Consequences:**

- The guards are **load-bearing, not redundant commentary** — do not remove them as
  "over-specification" (see the rule added to `AGENTS.md`).
- `exact` becomes stricter: wrapper rows without refs still match as before; rows *with*
  conflicting refs now stay `unmatched` + flagged, which is the correct fail-loud outcome.
- New test vectors are mandatory in Phase 0 (top-up scenario, ref conflict, load claim,
  wrapper→card, bill-payment non-claim).
- **Extended by D-020:** load-claim applies only to cross-account/source opposite-sign rows, and
  two ref-less reserves (load-narration, settlement-target) protect the same hazards.

---

## D-014: Encrypted full-store backup export

**Status:** proposed (format TBD; must be settled before Phase 2 persistence ships)

**Context:** `ARCHITECTURE.md` §7 deliberately disables platform cloud backup so statements are
not silently copied off-device, while `PRIVACY.md` §7 told users to handle "their own backup
responsibility" with no mechanism defined. That is a tension: users who lose their device lose
every session, edit, and rule, and there was no safe alternative to cloud backup.

**Decision sketch:** a **user-initiated, local-only, encrypted export of the whole store**
(accounts, sessions, rows, edits, rules) as a single file the user stores wherever they want
(e.g. their own encrypted drive). Distinct from the ledger export in `EXPORT.md` (a data
projection) — this is a full restore artifact.

- Never automatic, never scheduled, never uploaded; produced only on explicit user action.
- Encryption format and key handling are TBD (candidate: age/passphrase-based); must not store
  the passphrase in the exported file or in logs.
- Restore path must round-trip row ids, edits, and evidence (same compatibility rules as
  `DATA_MODEL.md` §7).

**Consequences:** schema work in Phase 2 must keep the store exportable/restorable; opens a
follow-up design (format, KDF, migration). Tracked as an open question in
`ARCHITECTURE.md` §8. Related: `PRIVACY.md` §7.

---

## D-015: Local store — SQLite embedded, deferred to Phase 2

**Status:** accepted

**Context:** The engine must be pure and testable without a storage dependency in Phase 0, but
the app ultimately needs import sessions, undo/redo, review history, and user-edits keyed by
stable row IDs.

**Options considered:** SQLite embedded vs plain JSON/CSV files for v1.

**Decision:** SQLite embedded, introduced behind an abstraction in Phase 1/2. Phase 0 engine
runs in-memory only; no storage dependency. The row/session schema (`DATA_MODEL.md`) is fixed
now so the store can land later without migration churn.

**Consequences:**
- Phase 0 deliverables are adapter/normalize/reconcile/export on fixtures; no `store/` module.
- `DATA_MODEL.md` §3 (sessions), §6 (storage tables) describe the target; implementation is
  deferred.
- An abstraction over the store lets a future swap (e.g. plain files) be mechanical, not
  architectural.

**Implementation note:** the abstraction landed in D-028 (`Store` + `MemoryStore`) and the
feature-gated SQLite backend/migrations in D-029 (`SqliteStore`). Shell wiring, D-021
occurrence/balance semantics, and at-rest/backup (D-014) remain open.

---

## D-016: `extract.py` — reference prototype only; scrub personal data before code work

**Status:** accepted

**Context:** `extract.py` is a personal local-only script that validates the reconciliation idea on
real statements. It bakes in personal data: a hardcoded own-name regex, a statement password
from `.env`, a hardcoded default `--from` date, and a personal `providers.csv` seed. This data is
present in the file today, not merely in gitignored artifacts (including name, address, and
account fragments in narration/footer filters).

**Decision:** Keep `extract.py` at the repo root as a reference prototype only (D-011). Do **not**
port it as-is into the engine or Android app. Before any product code is written, scrub the
personal assumptions from any reference use of it:
- remove the hardcoded own-name regex,
- remove `.env` / statement-password dependency,
- remove the hardcoded default `--from` date,
- do not seed `providers.csv` with personal labels.

**Consequences:** Product code starts fresh with synthetic fixtures and user-configured own-name
patterns (`RECONCILIATION.md` §7 note: own-name detection must be user-configured, never
hardcoded).

- **Publication gate:** the repository (including `extract.py`) must not be made public until the
  scrub above is complete. Name, address, and account fragments in narrations/footer filters count
  as personal data even though `.env`/`providers.csv` are gitignored.
- Until the scrub lands, treat `extract.py` as an unredacted local artifact: do not publish,
  package, or share it.

---

## D-017: Account identity — local hashed account key

**Status:** accepted (spec-level; hash algorithm and salt storage land in Phase 0)

**Context:** Own-account transfer pairing joins on `account_id`
(`RECONCILIATION.md` §7), but `account_id` is null until an Account entity exists and Phase 0 has
no store. Coverage checks and the cross-session ledger also need a stable identity per statement
account. The product must never store full account/card numbers (`DATA_MODEL.md` §8).

**Options considered:** (a) use `account_label` text — rejected: fragile and user-editable;
(b) store the full account number — rejected: violates the privacy model; (c) local salted hash —
chosen.

**Decision:**
- Adapters emit a non-reversible **`account_key`** = fixed-length hash of a per-install salt plus
  the normalized institution + account/card identifier (digits only, separators stripped).
- `account_key` is internal only: never exported, never placed in evidence `detail`, logs, or
  community payloads.
- A user-facing `account_id` (Account entity) maps to one or more `account_key` values once the
  user confirms an account. Before confirmation, pairing and coverage may use `account_key`
  directly, so Phase 0 works without a store.
- No identifier available (some CSV/Excel exports): fall back to a user label and mark pairing
  disabled with a warning. Never guess that two statements are the same account.
- Per-install salts mean identities do not survive a store wipe; that is acceptable and
  documented.

**Consequences:** `account_key` is added to the normalized row; pairing/coverage semantics stop
depending on user-created accounts; hash/salt implementation and rotation are Phase 0 tasks;
`account_key` must be treated as sensitive metadata in exports and tests.

---

## D-018: PDF text extraction lives in the Rust core

**Status:** accepted (library choice validated at Phase 0)

**Context:** D-006/D-012 require one engine that serves CLI, Android, iOS, and WASM. Earlier text
said platform-specific PDF extraction "lives in the shell/JNI layer," which would duplicate
extraction per shell and make outputs non-deterministic across platforms.

**Options considered:** (a) per-shell extraction — rejected as the default: duplicated logic,
divergent text extraction, weaker determinism; (b) extraction in the core behind a trait —
chosen.

**Decision:**
- The core owns **PDF text extraction** behind an internal trait. Shells pass file bytes plus a
  transient password and receive text/normalized rows; shells never extract text themselves.
- Encrypted PDFs are opened in-core using the transient password; the password is never persisted
  (D-007).
- Initial candidate: a Rust binding to PDFium (BSD-licensed) behind the trait; a pure-Rust backend
  may be evaluated if packaging/WASM constraints demand it.
- OCR of scanned/image-only PDFs remains explicitly unsupported (warning), as in `PARSERS.md`.

**Consequences:** one deterministic extraction path across shells; a native dependency enters the
build (licensing, packaging, and WASM support must be verified); Phase 0 needs text-quality and
performance benchmarks on synthetic fixtures; if PDFium cannot meet the WASM/size target, revisit
the backend behind the same trait (not the architecture).

**Implementation note (Phase 0):** the fixture text-quality path currently uses the pure-Rust
`pdf-extract`/`lopdf` backend behind `PdfTextExtractor` (encrypted PDFs use a transient password);
the PDFium/WASM-size/performance benchmark is recorded in
[`PDF_BACKEND_BENCHMARK.md`](PDF_BACKEND_BENCHMARK.md) and D-026.

---

## D-019: Card-bill settlement matching tiers

**Status:** accepted (spec-level; tolerances are rule-versioned defaults)

**Context:** `RECONCILIATION.md` §8.1 required matching a bank debit to "the card statement
total" without tiers, tolerance, window, or per-card identity. Exact-total matching breaks on
partial payments, fee/interest lines, multiple cards, and multi-cycle bills.

**Decision:** classify bank debits as settlement via ranked tiers (strongest first), matched by
`account_key`/per-card identity where available:

1. `settlement:ref` — a shared typed ref with a card-statement payment row.
2. `settlement:issuer+amount` — debit to the card issuer / known bill-pay payee matching a card
   statement total exactly in integer minor units (no tolerance until a fixture justifies one),
   within a window around the due date (default ±5 days, rule-versioned).
3. `settlement:marker+amount` — settlement narration marker (`CRED`, `BILLPAY`, `AUTOPAY`, issuer
   name) plus matching total.
4. `settlement:partial` — several bank debits in the window summing to a card total; link all,
   keep the card rows `posted`.

Rules:
- Never match by amount alone across different cards when more than one card could claim it;
  ambiguity stays `unmatched` + `warning` (or a suggested settlement, if a marker exists).
- No card statement loaded: keep the bank row and flag; never silently drop it.
- Settlement-target bank rows are reserved from `merge_wrappers` (`RECONCILIATION.md` §5.1,
  D-020) so only this stage consumes them.
- Evidence: `kind: card_settlement`, rule code as above, opaque `account_key`, amounts, window.

**Consequences:** settlement becomes testable and explainable; partial/multi-card fixtures are
mandatory; tolerances/windows live in `rule_version` and may change without rewriting stored
evidence.

---

## D-020: Merge-guard refinements (extends D-013)

**Status:** accepted (spec-level; implementation lands with Phase 0)

**Context:** Review of D-013 found three residual holes:

1. **Guard 2 over-fires.** Load-claim excluded a bank row sharing a ref with *any* opposite-sign
   row. A reversal credit on the same account also qualifies, which can block the wrapper merge
   that must happen before reversals and let a reversed wrapper payment survive as spend.
2. **Ref-less top-up claim.** Guard 1 needs refs on both sides and Guard 2 needs the mirror wallet
   credit loaded. A ref-less wrapper row can still `exact`-match a bank top-up when the funding
   wallet statement is absent.
3. **Settlement target not reserved.** A ref-less wrapper row can claim a card-bill bank row by
   amount/date before `classify_settlements` runs.

**Decision:**
1. **Guard 2 scope:** only opposite-sign rows on a **different account/source** count as a load
   leg. Same-account reversal credits do not trigger load-claim.
2. **Load-narration reserve:** bank rows whose narration matches a per-source load/top-up marker
   are excluded from wrapper merge even without a ref/mirror row; they surface as unpaired
   own-transfer candidates (`warning`).
3. **Settlement-target reserve:** bank rows whose narration matches settlement markers
   (`CRED`/bill-pay/issuer/autopay) are excluded from wrapper merge; only
   `classify_settlements` (D-019) consumes them.
4. All reserves fail closed: blocked rows become `unmatched`/`warning`, never silently dropped.

**Consequences:** D-013 remains; add the test vectors in `RECONCILIATION.md` §16 (reversed wrapper
payment, ref-less top-up, ref-less wrapper vs card bill). The reversed-wrapper case must prove no
phantom spend survives.

---

## D-021: Ledger across sessions — committed-session union

**Status:** accepted (Phase 2; `occurrence` scope and balance continuity remain open)

**Context:** Sessions are import batches (`DATA_MODEL.md` §3), but the product promises "one
truthful ledger." There was no spec for how N sessions combine, how overlapping/superset re-imports
reconcile across sessions, or what the default export contains.

**Decision:**
- The ledger is the deterministic **union of `committed` sessions** in commit order.
- Rows are deduped across sessions by stable content `id`; the same logical row re-imported keeps
  its `id` and updates in place instead of duplicating.
- Lifecycle: `imported → reviewed → committed`; only `committed` sessions feed the default export.
  Undo returns the ledger to the previous committed set.
- `occurrence` scope across overlapping/superset imports and cumulative balance continuity remain
  open (tracked in `ARCHITECTURE.md` §8) and must be resolved before Phase 2 ships.

**Consequences:** `DATA_MODEL.md` §3 and `EXPORT.md` §2 must state the committed-only default;
store work in Phase 2 owns dedupe/undo semantics; edits remain keyed by `id`.

---

## D-022: Sign inference fails closed

**Status:** accepted (spec-level)

**Context:** `RECONCILIATION.md` §9 allowed an assumed default (debit) plus a warning. A wrong
assumption can turn a deposit into spend and corrupt headline totals before anyone reviews it.

**Decision:**
- When a row's sign cannot be derived from a running balance, keep the parsed unsigned amount,
  set `sign_inferred: false`, and mark the row `warning`.
- Such rows are excluded from **confirmed** totals/exports; they appear only in **pending-review**
  totals until the user confirms the sign.
- Matching stages may not pair a sign-unknown row (direction is ambiguous); it stays
  `unmatched`/`warning`.
- Never default to debit silently.

**Consequences:** `DATA_MODEL.md` gains `sign_inferred`; `EXPORT.md` splits confirmed vs
pending-review totals; tests must cover both the warning and the totals split.

---

## D-023: File provenance — hash, not raw filename

**Status:** accepted (spec-level)

**Context:** Rows carried a raw `source_file` name, and `EXPORT.md` included it in `full`
provenance. Bank export filenames frequently contain account/card digits or the account holder's
name, contradicting `DATA_MODEL.md` §8 and the no-secrets rule.

**Decision:**
- Rows reference file provenance by `source_file_id` into the session's input entry (which already
  stores `sha256` + adapter), not by raw path/filename.
- A sanitized, user-editable `source_file_label` may be stored (default null; never auto-filled
  from a name containing digit runs).
- Raw filenames are never persisted in rows, evidence `detail`, logs, or exports. `full` export
  includes the input hash, not the original name.

**Consequences:** `DATA_MODEL.md` §1/§3 and `EXPORT.md` §4 updated; re-import detection still uses
the file hash; no filename-based identity anywhere.

---

## D-024: Canonical export baseline and provenance defaults

**Status:** accepted (Phase 0 baseline)

**Context:** `EXPORT.md` defined the canonical JSON/CSV projection but left the default provenance
level, exact CSV degradation, and hash lookup open. Phase 0 needs an in-memory export path over
`ReconcileOutput` before persistence/sessions exist.

**Decision:**
- `core/src/export.rs` projects caller-supplied rows only: skip `merged`/`dropped`, sort surviving
  rows by `(date, id)`, and never emit `account_key` or raw filenames/paths. Committed-session
  filtering remains the caller/store's responsibility until Phase 2 (D-021).
- JSON defaults to `full` provenance (round-trips all non-sensitive row fields plus evidence
  detail/versions and file provenance); `ids` is the minimal opt-in level (minimum ledger fields
  and evidence kind/rule/related ids/confidence only).
- CSV is always the lossy, fixed 24-column projection: evidence is flattened to kinds, rules, and
  pipe-separated related row ids; warnings are joined and retained; refs/detail/account-key are
  omitted. Output is UTF-8 with LF record terminators.
- `ExportOptions` supplies provenance, session/row `engine_version` and `rule_version` (defaults:
  current core constants), and an optional `source_file_hashes` map keyed by opaque
  `source_file_id`; full JSON emits the resolved hash (null when absent), never a filename.

**Consequences:** `docs/EXPORT.md`, `docs/TESTING.md`, `README.md`, and `CHANGELOG.md` updated;
target mappings (hledger/Firefly/Actual) remain planned; storage work must supply committed
sessions, recorded versions, and input hashes to preserve provenance across sessions.

---

## D-025: Date-window filtering, in-memory pipeline, and CLI harness

**Status:** accepted (Phase 0)

**Context:** Stage 6 specified a date window but the engine had none, and the `sumpair` CLI was
only a version stub, so no end-to-end fixture path existed from file bytes to canonical export.
Phase 0 needs precise filter semantics and a thin reference shell before the Android shell and
storage land.

**Decision:**
- `DateWindow` (`core/src/filter.rs`) represents a validated inclusive Gregorian ISO date
  range with optional `from`/`to` bounds; at least one bound is required and `from <= to`.
  Invalid/empty/inverted windows fail construction/deserialization.
- Reconciliation applies the window at stage 6, after matching stages 1–5 and sign-warning
  classification, before stable sort. Matching sees all imported rows so cross-boundary
  transfers/settlements resolve first. Out-of-window survivors become `disposition: dropped`
  with `filter` / `filter:date_window` evidence naming the window, preserving
  `rows_in == surviving + consumed + dropped`; exports omit them.
- `core/src/pipeline.rs` orchestrates in-memory caller bytes: built-in adapter detection,
  core-owned PDF extraction/UTF-8 CSV parsing, reconciliation with optional window, and canonical
  export with input SHA-256 hashes. Inputs receive opaque `input-N` `source_file_id`s in caller
  order; parse warnings are prefixed with that id. Phase 0 fails the whole run on any input error;
  partial-failure session behavior remains deferred to storage (D-021).
- `shells/cli/` is a thin harness: reads `.pdf`/`.csv` files, accepts `--from`, `--to`,
  `--format`, `--provenance`, `--output`, `--account-label`, `--session-id`, and repeatable
  `--own-name`, generates a per-run ephemeral account salt, prints warnings to stderr, and emits
  no raw filenames in rows/errors/exports. Encrypted PDF password input and `.xlsx` parsing are
  not exposed by the CLI yet.

**Consequences:** Evidence wire enums gain `filter` / `filter:date_window`; `README.md`,
`ARCHITECTURE.md`, `RECONCILIATION.md`, `DATA_MODEL.md`, `TESTING.md`, `ROADMAP.md`, and
`AGENTS.md` updated. Store work must supply committed sessions and recorded input hashes and
eventually handle partial input failures; the CLI's ephemeral salt is safe because account keys
are never exported and pairing is per run. PDF backend benchmarking (D-018) remains open.

---

## D-026: Phase 0 PDF backend stays pure-Rust after benchmark

**Status:** accepted (Phase 0)

**Context:** D-018 required the PDF backend choice to pass text-quality, WASM-size, and
performance benchmarks on synthetic fixtures before Phase 0 exit. The implemented backend is
`pdf-extract`/`lopdf`; PDFium was the candidate alternative.

**Decision:** Keep the pure-Rust `pdf-extract 0.12.1`/`lopdf` backend for Phase 0 (see
[`PDF_BACKEND_BENCHMARK.md`](PDF_BACKEND_BENCHMARK.md)). On the committed HDFC/ICICI fixtures it
produced 100% matching whitespace tokens and byte-identical adapter rows; its WASM footprint was
1.41 MB raw / 535 KB gzip vs PDFium 5.30 MB raw / 2.46 MB gzip plus a 256 KB JS loader. PDFium
was ~1.26x faster on a generated 600-row PDF but slower on tiny fixtures and requires shipping a
7.9 MB native DLL (or separate WASM module) with platform packaging/licenses.

**Consequences:** `core/src/extract.rs` stays on the pure-Rust implementation behind
`PdfTextExtractor`; the Phase 0 benchmark and publication-gate checks are recorded in
`PDF_BACKEND_BENCHMARK.md`. Revisit only if synthetic/real-shaped fixtures expose extraction
quality failures or a throughput regression, and re-run the text-parity/WASM-size/performance
benchmark before swapping.

---

## D-027: Target export mappings (hledger, Firefly III, Actual Budget)

**Status:** accepted (Phase 0)

**Context:** D-024 settled the canonical CSV/JSON projection but left target mappings planned.
Phase 0 needs deterministic, importable shapes that never reclassify a transfer or card
settlement as income/expense, need no floats, and preserve the privacy and pending-review rules.

**Decision:**
- `core/src/targets.rs` maps surviving rows in the canonical `(date, id)` order through
  `TargetFormat`/`TargetOptions` (`export_target_with`, plus per-target helpers). The CLI exposes
  `--format hledger|firefly|actual` and `--target-map <PATH>` (a JSON `TargetOptions` object).
- **Account/category mapping is explicit:** `accounts` maps `account_id` then `account_label` to
  target accounts, falling back to `Assets:{source}:{account_label}` sanitized display text;
  `categories` maps row categories. hledger uses mapped values as posting accounts (unmapped
  known-sign rows use `Expenses:`/`Income:` prefixes, with configurable default accounts);
  Firefly/Actual use mapped values as category names (fallback `Uncategorized`).
- **hledger:** one balanced two-posting transaction per row. Outflows post `row.amount_minor`
  to the source account and the opposite to `Expenses:*`; inflows post to `Income:*` and the
  source account. `own_transfer` uses `Equity:Transfers`, `card_settlement` uses
  `Equity:CardSettlements`, never income/expense.
- **Firefly III:** bulk-API array of one-transaction groups (`withdrawal`/`deposit`/`transfer`),
  decimal-string amounts formatted with `currency_exponents`, source/destination accounts,
  category names, tags (provenance + evidence + pending flags), `external_id` row id, and notes.
  Transfers/settlements emit type `transfer`; split grouping is deferred until split rows exist.
- **Actual Budget:** transaction array with `account`, `date`, `payee`, `category`, `notes`,
  integer minor-unit `amount`, `imported_id` row id, and `cleared`. Transfers, settlements, and
  sign-unknown rows get a null category; pending rows have `cleared: false`.
- **Sign-unknown rows fail closed:** `sign_inferred: false` rows route to
  `pending_review_account` (`Equity:PendingReview`) in hledger/Firefly and carry
  `pending-review:` + `sign-unknown:` metadata; Actual keeps the stored unsigned magnitude with a
  null category, notes flags, and `cleared: false`. They are never defaulted to debit or folded
  into confirmed income/expense. `unmatched`/`warning` rows with known signs keep their
  expense/income mapping but are flagged pending review.
- **No float assumptions:** decimal targets require a `currency_exponents` entry (defaults cover
  common ISO exponents) and return `TargetError::UnknownCurrencyExponent` for unknown currencies.
  Actual uses integer minor units directly.
- **Privacy and provenance:** every target includes row id, session id, source, disposition,
  engine/rule versions, and evidence kind/rule/related ids; none emit `account_key`, raw
  filenames/paths, full account/card numbers, or evidence `detail`.

**Consequences:** `docs/EXPORT.md`, `docs/ARCHITECTURE.md`, `docs/ROADMAP.md`, `docs/TESTING.md`,
`README.md`, `AGENTS.md`, and `CHANGELOG.md` updated; tests in `core/tests/export_targets.rs` and
`shells/cli/tests/cli.rs` cover mapping semantics, privacy exclusions, pending flags,
transfer/settlement isolation, currency exponent failures, option defaults, and CLI formats/maps.
OFX/QIF and Firefly split grouping remain later work.

---

## D-028: Phase 1 foundation - session service, in-memory store, and JSON-over-C FFI

**Status:** accepted (Phase 1 foundation)

**Context:** Phase 1 shells (Android first) need a stable boundary into the core and a reviewable
session lifecycle, but SQLite persistence is deliberately deferred to Phase 2 (D-015) and several
long-horizon questions (D-008, D-014, D-021 occurrence/balance scope) are still open. We need the
store contract, service orchestration, and cross-platform ABI now without picking a database,
UniFFI, or a shell framework prematurely.

**Decision:**
- **Store contract (`core/src/store.rs`):** add a fallible, object-safe `Store: Send` trait with
  opaque session IDs, accounts (display metadata only, never full numbers), rules, and append-only
  row edits, plus an in-memory `MemoryStore` with injectable install salt. Session lifecycle is
  `imported -> reviewed -> committed`, undo `committed -> undone`, and `undone -> reviewed`;
  same-status transitions are idempotent. Only `committed` sessions feed the ledger: union rows
  in commit order with later commits updating duplicate row IDs in place; only surviving rows
  (`posted`/`warning`) are included; edits overlay in insertion order and are re-applied by row
  ID; orphaned edits are surfaced, never dropped. Deleting a session removes its rows but leaves
  edits orphaned. Account-key binding is an explicit core operation, never guessed. No on-disk
  store or migration engine is introduced here; SQLite remains Phase 2 behind this trait.
- **Service (`core/src/service.rs`):** `Service` coordinates the existing pipeline and store for
  import, session lifecycle, edits, accounts/rules, ledger queries, and ledger export. Privacy
  views redact `account_key` and resolve coverage gaps to `account_id`/display label only. Raw
  filenames and passwords are not persisted; `Row.account_key` is omitted from serialized row
  views when absent. Import stats record merged, reversed pairs, own transfers, unmatched, and
  warning counts. Input errors fail the import without creating a partial session in this slice
  (partial-failure sessions remain future store work, D-021).
- **Per-session export provenance:** `ExportOptions.source_file_hashes_by_session` is additive;
  full JSON resolves `input_hash` from the row's session-specific map first, then the legacy flat
  `source_file_hashes` map. Service exports use the committed ledger's per-session hashes and the
  versions of the most recently committed session (falling back to current constants).
- **FFI crate (`ffi/`, `sumpair-ffi`):** expose a versioned JSON-over-C ABI
  (`sumpair_ffi_api_version`, `sumpair_ffi_new`, `sumpair_ffi_call`, `sumpair_ffi_free`,
  `sumpair_ffi_string_free`; header `ffi/include/sumpair_ffi.h`) rather than adopting UniFFI in
  Phase 1. Requests/responses are JSON envelopes (`{"op":...}` / `{"ok":...}` or
  `{"ok":false,"error":{"code","message"}}`); file bytes and PDF passwords are base64/JSON
  transient inputs. The handle owns a mutex-serialized `Engine`; calls are panic-safe
  (`catch_unwind`) and null/invalid-UTF-8 safe. Ops cover version, import, session queries and
  lifecycle, edits/orphan listing, ledger rows, accounts/rules, and ledger export. Account-key
  derivation/binding and listing keys are intentionally not exposed until a safe confirmation flow
  exists. Errors are sanitized and use stable machine codes; no raw filenames, `account_key`,
  passwords, or statement contents are logged or returned.
- **Explicit unsafe scope:** workspace lints keep `unsafe_code = "forbid"` for core/CLI; the FFI
  crate owns its C ABI `unsafe` with `unsafe_op_in_unsafe_fn = "deny"` rather than a blanket
  workspace opt-out.

**Consequences:** new `core` tests (`store_sessions`, `service_import`, updated `export_ledger`)
and `ffi` boundary tests (`ffi_boundary`) cover lifecycle, commit-order dedupe, edits/orphans,
export privacy and per-session hashes, envelope/C ABI round trips. Docs updated for the module,
crate, and still-planned SQLite backend. Phase 2 persistence/migrations, encrypted backup (D-014),
account-key confirmation UI, and D-021 cross-session occurrence/balance semantics remain open.

**Later note:** D-029 landed the SQLite backend/migrations behind the `sqlite` feature;
encrypted backup (D-014), account-key confirmation UI, D-021 semantics, and shell SQLite wiring
remain open.

---

## D-029: SQLite persistence backend and schema migrations

**Status:** accepted (Phase 2 foundation)

**Context:** D-015 chose embedded SQLite behind a `Store` abstraction, and D-028 landed the
fallible `Store` trait with an in-memory `MemoryStore`. The next durability step is a real
on-disk backend that preserves the accepted D-021 session/ledger semantics without coupling the
portable/WASM core to native SQLite. Encrypted at-rest protection and backup (D-014), D-021
cross-session occurrence/balance semantics, and shell persistence wiring remain open.

**Decision:**
- **Feature-gated backend:** add `core/src/sqlite_store.rs` behind the optional `sqlite` crate
  feature (`rusqlite 0.37` with bundled SQLite), so default/WASM builds remain pure-Rust and
  unchanged. `SqliteStore::open(path)` creates/migrates a local database and
  `SqliteStore::open_in_memory()` provides an ephemeral backend for tests/scratch use. No shell
  or FFI constructor is wired to SQLite yet; `Service::new` already accepts any boxed `Store`.
- **Versioned migrations:** `schema_migrations` records applied versions and migrations run
  transactionally on open (currently version 1). Connections enable `foreign_keys = ON` and a
  5-second `busy_timeout`. Migrations are append-only; never rewrite an applied version.
- **Schema version 1:** tables for `meta` (install salt), `sessions` (ordered metadata),
  `session_inputs`, `session_rows` (row JSON + position + indexes, preserving duplicates within
  a session like `MemoryStore`), `edits` (append-only sequence, no FK to rows so user edits
  survive deletion as orphans), `accounts`, `account_keys` (opaque internal links), `rules`
  (JSON + insertion/update sequence), and `committed_order` (commit-order ledger union).
- **Contract parity:** `SqliteStore` matches `MemoryStore` validation order and semantics:
  imported-only creation, lifecycle transitions/idempotent same-status, commit-order dedupe by
  row id (later committed wins in place), surviving-only ledger rows sorted by `(date, id)`,
  edits overlaid in insertion order, orphan surfacing/re-application, sorted account/key lists,
  first-write-wins account-key conflict, and rule update-in-place ordering.
- **Error/privacy handling:** backend failures surface as `StoreError::Storage` with sanitized
  messages; no `account_key`, raw filename/path, password, or statement bytes enter stored records
  or error text. FFI maps storage failures to the stable `storage_error` code. The database file
  itself is local data and must be excluded from platform cloud backup per `ARCHITECTURE.md` §7.
- **Out of scope:** database/page encryption, encrypted full-store backup (D-014), D-021
  occurrence/balance-continuity decisions, Android/desktop UI wiring, and raw input payload
  retention are not introduced here.

**Consequences:** `core/tests/sqlite_store.rs` covers reopen persistence (sessions, rows, edits,
accounts/keys/rules/salt), contract parity (validation, lifecycle, ledger commit order/dedupe,
orphan edits, key conflicts), and migration version/idempotence. CI runs the SQLite feature/tests.
`README.md`, `ROADMAP.md`, `ARCHITECTURE.md`, `DATA_MODEL.md`, `TESTING.md`, `AGENTS.md`, and
`CHANGELOG.md` updated. A shell still needs to choose/open the database path (and resolve D-021
before Phase 2 ships) to make persistence user-visible.

---

## ADR template

```markdown
## D-XXX: Title

**Status:** proposed | accepted | superseded by D-YYY | rejected
**Context:** why this came up
**Decision:** what we chose
**Consequences:** tradeoffs, follow-ups, related docs
```
