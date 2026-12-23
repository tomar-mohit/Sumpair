# Reconciliation

> Status: planning plus Phase 0 implementation (`core/src/reconcile.rs`, `core/src/filter.rs`).
> This is the **core algorithm spec**, generalized from the original single-user script. Names
> refer to the design, not final code. The Phase 0 baseline covers in-memory stages 1–6 (dedupe,
> guarded wrapper merge, reversal drop, own-transfer pairing, settlement tiers from caller-supplied
> card summaries, inclusive date-window filtering), stable sort, golden reconciliation fixtures
> (`fixtures/reconcile/`), marker sets in `ReconcileConfig`, stage 7 enrichment
> (`core/src/enrich.rs`), and session coverage checks (`core/src/coverage.rs`); broader
> per-source tuning remains to come (D-024, D-025).

## 1. Objective

Given rows from many sources (banks, cards, wallets), produce a ledger where **each underlying
money movement appears exactly once**, self-transfers are not income/expense, reversals are
cancelled, and every decision is explainable.

## 2. Sources of truth

- **Bank statement is authoritative** for amount and date.
- **Wrapper apps** (PhonePe, Google Pay, Paytm, CRED) are views over banks. Their rows supply
  **merchant context**, not independent money.
- **Credit-card statements** are authoritative for card spend; the bank row for the *bill
  payment* is a settlement, not new spending.

## 3. Stage order (correctness-critical)

```
1. dedupe            collapse overlapping exports / duplicates
2. merge_wrappers    attach wrapper rows to the bank/card row they paid through (guarded, §5)
3. drop_reversals    cancel originals with their reversals
4. pair_own_transfers mark self-transfers
5. classify_settlements mark card-bill payments as settlement (not spend)
6. filter/sort       apply date window, stable ordering
7. enrich            provider/category mapping (user rules first)
```

Why this order:

- **merge before reversals**: a wrapper row for a payment that was later reversed must be used
  up *with* the reversal; otherwise it survives as spend.
- **reversals before own transfers**: a reversed self-transfer must not pair with a real one.
- **settlements after merge/pairing**: the bank row paying a card bill must first lose any
  wrapper attachment and any own-transfer pairing, then be classified as settlement — otherwise
  it is double-counted as spend on top of the card rows it settled.
- **dedupe first**: duplicate copies otherwise claim multiple bank rows.
- **filter last**: matching stages 1–5 must see the whole imported history, including rows just
  outside the requested window. Hiding rows first would leave cross-boundary transfer/settlement
  halves unpaired and could misclassify them as income or spend.

> **Why the order is *not* further optimized (D-013):** it is tempting to run own-transfer
> pairing before `merge_wrappers` to fix the wallet top-up hazard (see §5 Guards). That was
> considered and rejected: it collides with the merge-before-reversals and
> reversals-before-transfers constraints above (a reversed self-transfer would be claimed
> before its reversal is cancelled). The hazard is closed by **guards inside merge instead**
> — never by reordering these stages.

### 3.1 Date window (`filter`, D-025)

`ReconcileConfig.date_window` optionally carries a validated `DateWindow`: an inclusive range over
ISO `YYYY-MM-DD` dates (`from`, `to`, or both; `from <= to`; invalid/empty bounds are rejected at
construction/deserialization). Filtering runs at stage 6 **after** stages 1–5 and sign-unknown
warning classification, then stable sort follows.

- Rows whose date lies outside the window become `disposition: dropped` with a
  `filter:date_window` evidence record (`kind: filter`, detail names the window, `related_ids`
  contains the row's own id) — never silently removed. `rows_in == surviving + consumed + dropped`
  remains true, and excluded rows are absent from the surviving ledger/export.
- Boundaries are inclusive. Matching itself uses all imported rows; a cross-boundary
  own-transfer/settlement pair is resolved first and only then are out-of-window survivors
  filtered.
- Phase 0 pipeline/CLI applies this window per run; committed-session-wide filtering remains a
  Phase 2 store concern.

## 4. Dedupe

Cases:

- **Same source, overlapping exports** (e.g. two CRED PDFs): drop by provider transaction id.
- **Provider row already present** (e.g. CRED PDF vs. a manually transcribed entry): match by
  date + amount, one-to-one, so two genuine equal payments need two entries to cancel two rows.
- **Re-import** of the same file/session: detect by file hash + row `id`.

Rules:

- One-to-one matching; never cancel more than the number supplied.
- Source-status-aware where available (`source_status`): `success` rows claim first, then
  `failed` rows; `disposition` is never an input to dedupe ordering.
- Never dedupe across genuinely different sources without a reference/date+amount basis.
- Warn on rows that fall inside an overlapping range but were not matched (possible duplicates).
- **Open question:** distinguish true duplicate rows inside one statement from two genuine
  identical payments kept apart by `occurrence` — needs a per-source policy (tracked in
  `ARCHITECTURE.md` §8).

Generalization note: CRED-specific logic must become a **per-source dedupe policy**, not a
special case in the core.

## 5. Merge wrappers (attach to bank or card)

Match stronger evidence first; a looser pass must never take a row a stricter pass would claim.
A target row is consumed at most once. Candidate targets, in claim order: **bank rows first,
then card rows** (see Wrapper → card below). The card/bank row being attached to is always the
authoritative one for amount and date (§2).

Tiers (strongest first):

1. **`ref`** — shared reference of the **same type** (UTR vs UTR; see `DATA_MODEL.md` typed
   refs), same sign, same amount, same currency.
2. **`exact`** — same amount + sign + currency, bank date within 1 day (for wrappers without refs).
3. **`discount:*`** — wrapper shows face value, bank charged post-discount:
   - `discount:marker+name` — wrapper marker in bank text **and** payee name match.
   - `discount:marker` — wrapper marker in bank text only (card bills, gift cards).
   - `discount:name` — payee name match only (merchant checkout, no marker).
   - Candidate: unclaimed debit within 1 day, lower than face value, at least half of it.
   - Bank amount wins. Smallest gap, then closest date.

### 5.1 Guards (D-013 — load-bearing; do not remove as "over-specification")

Two hazards were found in review (2026-12-10). Both are closed here, **inside** merge, not by
reordering stages (see §3):

**Guard 1 — ref-conflict.** The `exact` tier does **not** fire when both rows carry typed refs
and none are equal (type + value). The `ref` tier already requires same-type equality; `exact`
previously ignored refs entirely, which is the hole.

- Scenario it closes: wallet payment debit −1000 (ref R′) vs bank top-up debit −1000 (ref R),
  same day → `exact` would have matched them. Conflicting refs now block the claim; the wrapper
  row falls through to `unmatched` + flag (fail loud, never silent).
- Also protects: a bank row that is a **card-bill payment** from being claimed by an unrelated
  wrapper row whose amount happens to equal the bill total (refs differ).

**Guard 2 — load-claim.** A bank row that shares a typed ref with an **opposite-sign** row on a
**different source/account** is a wallet-load / transfer leg; it is excluded from wrapper merge
entirely. That ref is reserved for `pair_own_transfers` (§7), which will pair the bank debit with
the wallet credit. A same-account reversal credit shares a ref with an opposite sign too, so it
must **not** count as a load leg (D-020) — otherwise the guard would block the wrapper merge that
must happen before reversals (§3) and a reversed payment could survive as spend.

- Scenario it closes: load ₹1000 (bank debit −1000, ref R; wallet credit +1000, ref R) then
  spend ₹1000 from the wallet the same day (wallet debit −1000, ref R′). Guard 2 reserves the
  bank row for the true transfer pair; Guard 1 blocks the payment row if refs conflict.
  Without both guards the payment row silently disappears as "context" on the top-up row and
  the ledger undercounts spend — the exact failure this project exists to prevent.

Both guards fail closed: blocked claims become `unmatched`/`own_transfer` candidates, which are
visible in review. Cost: wrappers *with* refs that legitimately differ from the bank's ref
(rare, format-specific) no longer auto-merge on `exact` — they surface for manual linking
(Phase 3) instead of guessing.

**Reserves (D-020).** The two guards depend on refs and on the mirror row being loaded, which
leaves two ref-less holes. Two positive reserves close them:

- **Load-narration reserve.** A bank row whose narration matches a per-source load/top-up marker
  is excluded from wrapper merge even when no ref/mirror row exists. It surfaces as an unpaired
  own-transfer candidate (`warning`), never as wrapper context.
- **Settlement-target reserve.** A bank row whose narration matches a settlement marker (CRED /
  bill-pay / issuer / autopay) is excluded from wrapper merge; only `classify_settlements` (§8.1)
  may consume it. This protects card-bill rows that carry no ref.

Both reserves fail closed like the guards: a blocked claim stays visible as
`unmatched`/`warning`, never silently dropped.

### 5.2 Wrapper → card targeting (D-013)

Wrapper rows may attach to **card rows** (`source_kind: card`) using the same tiers, when the
spend was funded by that card rather than by a bank account:

- A wallet payment funded by a credit card has **no bank row for the spend** — the bank only
  sees the later bill payment (which is a settlement, §8.1, and must not absorb the wrapper
  row). With the card statement loaded, the wrapper row merges into the **card row**; the card
  row stays `posted`, the wrapper row is consumed.
- Claim order: bank rows before card rows; a target row is consumed at most once across both.
- Without the card statement loaded, the wrapper row is retained (disposition `unmatched`) +
  flagged as before (§5 tail).
- Evidence uses the existing `merge_wrapper` kind; `detail` names the target kind
  (bank vs card).

Unmatched wrapper rows are **retained** (disposition `unmatched`; may be real spend from an
unloaded account) and flagged.

Sign check is mandatory (a reversal carries the original's ref and amount). Currency must match
on every tier — cross-currency rows are never auto-merged (no FX conversion in the engine);
they stay `unmatched`/`warning` with evidence (see §15). All amount comparisons are in integer
minor units; discount gaps are computed in minor units, never floats. The "within 1 day" window
is a current default; per-source windows and T+1 posting lag are an open question
(`ARCHITECTURE.md` §8).

Evidence details: see `DATA_MODEL.md` §2.

## 6. Reversals

- Detect reversal narrations per bank (e.g. HDFC `REV-…`, ICICI `UPI/RVSL…`).
- A reversal cancels an original with **same reference** and **opposite amount**.
- Pair one-to-one; both rows are dropped.
- **Partial reversal/refund** (reversal amount < original): the pair is *not* fully dropped.
  The original is reduced to the residual (or kept with a reversal-link evidence record) and
  the reversal is consumed; the residual stays visible as spend. Full-amount pairs drop both.
  **Open question:** the residual representation must preserve stable content-based `id`s and the
  bank-authoritative amount; the choice is tracked in `ARCHITECTURE.md` §8.
- A reversal with no matching original is a **warning** and is kept.
- Returned NEFT and other unusual forms are explicit, documented exceptions until handled.

## 7. Own-account transfers

- Identify candidate rows: own name + transfer mode (IMPS/NEFT/UPI) on two different accounts,
  joined on distinct account identity — `account_key` or the mapped `account_id` (D-017), never on
  display-label text alone.
- Pair opposite amounts on different sources:
  1. shared reference first (IMPS/UPI),
  2. else same amount within 1 day, closest date.
- **Wallet loads / top-ups are own transfers.** A bank debit and the opposite-sign wallet
  credit sharing a typed ref is a load pair. These pairs are *reserved* here by the load-claim
  guard (§5.1): the merge stage must not consume either leg as wrapper context. Without the
  wallet statement loaded there is no wallet credit row — the bank load row simply stays
  unpaired (warning), never absorbed by an unrelated wrapper row.
- Marked rows are relabeled as transfer, excluded from income/expense.
- Unpaired candidates are surfaced as warnings.
- **Open question:** the 1-day pairing window is a default; IMPS/NEFT settlement lag may need
  per-source windows (`ARCHITECTURE.md` §8).

Note: own-name detection must be **user-configured**, never hardcoded.

## 8. Card settlements & splits

### 8.1 Card-bill settlements

A bank debit paying a credit-card bill (e.g. `CRED`/`CARD BILL PAYMENT` narrations, or a debit to
the card issuer matching the card statement total) settles card spend already counted from the
card statement. It is **not new spending**.

Classification runs as stage 5 (§3), after merge/reversal/own-transfer pairing: matched bank rows
get `disposition: card_settlement` with evidence (opaque card `account_key` + amount + date window
vs. the card statement). The card rows stay `posted`.

**Matching tiers (strongest first, D-019).** Match by `account_key`/per-card identity where
available; never by amount alone across different cards.

1. `settlement:ref` — shared typed ref with a card-statement payment row.
2. `settlement:issuer+amount` — debit to the card issuer / known bill-pay payee matching a card
   statement total **exactly** in integer minor units, within a window around the due date
   (default ±5 days, rule-versioned). No amount tolerance until a fixture justifies one.
3. `settlement:marker+amount` — settlement narration marker (`CRED`, `BILLPAY`, `AUTOPAY`, issuer
   name) plus a matching total.
4. `settlement:partial` — several bank debits in the window sum to a card total; link all, keep
   the card rows `posted`. Payments spanning two statement cycles use the same rule.

Guards and failure modes:

- A card-bill bank row must **not** be claimed by `merge_wrappers` as wrapper context. Both the
  ref-conflict guard (§5.1) and the settlement-target reserve (D-020) protect it; settlement
  classification owns it.
- Ambiguity (multiple candidate cards/totals, or no card statement loaded) is kept and flagged
  `warning` — with a suggested settlement when a marker is present — never guessed.
- Never drop card rows to make a settlement balance.
- Credit-card-funded wallet payments with no bank row stay as the card rows (authoritative); only
  the later bank bill payment is the settlement.
- Evidence `kind: card_settlement`; `rule` is the tier above; `detail` names the opaque card
  identity and amounts, never the card number.

### 8.2 Split transactions (manual only)

- The engine never auto-splits a row. Splitting is a user action (Phase 3 UX): the user splits
  a posted row into N child rows (categories/merchants) summing to the parent amount, linked by
  evidence (`kind: split`). The parent stays `posted`; children add rows, so
  `rows_out = surviving + split_children` while `rows_in == surviving + consumed + dropped`
  still holds (§11).

## 9. Sign inference (fail closed — D-022)

- When a running balance is available, derive sign by
  `prev ± amount_minor == balance_after_minor` (integer minor units).
- If unavailable (e.g. no opening balance), do **not** assume a default. Keep the parsed unsigned
  amount, set `sign_inferred: false`, and mark the row `warning`.
- Sign-unknown rows are excluded from **confirmed** totals; they appear only in **pending-review**
  totals until the user confirms the direction. Matching stages must not pair a sign-unknown row
  (direction is ambiguous).
- Never guess silently, and never default to debit.

## 10. Enrichment

- Apply user rules first, ordered (specific above generic), word-boundary matching.
- Suggestions (e.g. community catalogue) never overwrite user edits.
- Unmatched merchants remain visible, not force-categorized.
- Implemented in `core/src/enrich.rs`: rules are ordered user → community → builtin, higher
  `priority` first, stable on ties; patterns are case-insensitive word-bounded regexes that must
  compile (empty/invalid patterns fail the run). The first match fills non-empty `name` → `payee`,
  `label`, and `category` (`category_source: rule`). Rows with `edited: true` or
  `category_source: user` are never overwritten; other rows without a match stay untouched.

## 11. Invariants

- Each underlying movement appears at most once.
- Every merge/drop/pair/settlement has evidence (with engine/rule versions).
- No silent drops.
- Row accounting: `rows_in == surviving + consumed + dropped`, where `surviving` is every
  surviving row — the aggregate over dispositions `posted`, `card_settlement`, `own_transfer`,
  `unmatched`, `warning` — and `consumed` counts rows merged into another (including wrapper
  rows). Manual splits add child rows, so `rows_out = surviving + split_children`; the parent
  stays `posted` and links children with `split` evidence (§8.2). (The disposition was renamed
  `kept` → `posted` in the 2026-12-10 review so the enum value no longer collides with the
  `surviving` aggregate — D-013.)
- Stable, deterministic ordering and content-based IDs; re-import is idempotent.
- Bank amount/date never changed by a wrapper.
- Matching never crosses currency or ref type; amounts compare in integer minor units.

## 12. Known limitations (from the original script, to generalize carefully)

- Bank export without opening balance -> first-row sign inferred (warn).
- Some bank line wraps split names (e.g. own name) — normalization must be robust.
- Transfers to an account whose statement is not loaded stay unpaired.
- Some wrapper/payer mappings are inferred from data, not documented.
- Only some sources are de-duplicated (generalize per-source policies).
- Credit-card-funded wallet payments have no bank row; with the card statement loaded the
  wrapper row merges into the card row (§5.2), otherwise only the later bill payment is handled
  by §8.1 settlement classification (imprecise when the card statement is not loaded).
- Discounted payments need the discount tiers or spend is double-counted.
- Reversal detection is format-specific; new forms need explicit handling.
- Multi-currency accounts: cross-currency movements are never auto-matched (no FX); both sides
  stay visible with a warning until manually linked (see §15).

## 13. Movement types: handled vs deferred (2026-12-10 review)

Explicit status list so contributors do not rediscover these as bugs. "Deferred" means the
engine does nothing special **yet** — behavior is whatever the generic stages produce, and the
gap is known.

| Movement | Status | Behavior / note |
|---|---|---|
| Full reversal (same ref, opposite amount) | **Handled** (§6) | Pair dropped one-to-one. |
| Partial reversal / refund < original | **Open** | Residual representation is an open question (`ARCHITECTURE.md` §8). |
| Merchant refund to card/bank with a **different ref** than the original | Deferred | Not detected as a reversal; stays a normal credit. Candidate for a future `refund` tier; test vector tracked in §16. |
| Cashback / rewards credited to bank | Deferred (safe) | Ordinary credit row; no special handling — user categorizes as income. |
| EMI (card + bank EMI debit in the same period) | Deferred (warning) | Potential double-count when both statements are loaded. The engine emits a session warning when EMI-like rows appear on both a card and a bank; a per-source policy is required before claiming it handled. |
| UPI autopay / e-mandate recurring debits | Handled as normal spend | No separate stage; they are ordinary debits. |
| Cheque returns / unusual NEFT returns | Explicit exception (§6) | Documented, not generalized. |
| Wallet load / top-up | **Handled** (§5.1 guard 2 + §7) | Paired as own transfer; protected from wrapper merge. |

## 14. Coverage checks (2026-12-10 review)

"Trust the total" (VISION §8) requires knowing what is *missing*, not just what matched:

- **Period gaps.** Per account (identified by `account_key`/mapped `account_id`, D-017), the engine
  tracks the date ranges of imported statements.
  A gap (e.g. no March statement imported while Feb and Apr are present) produces a
  **session-level warning** and is listed in session stats as `coverage_gaps`
  (`DATA_MODEL.md` §3). Never silently assumed complete.
- Runs after import, before review; it does not mutate rows — it annotates the session.
- Implemented in `core/src/coverage.rs` and wired into the in-memory pipeline: statement periods
  (falling back to row date spans when metadata has none) are grouped by opaque `account_key`;
  uncovered calendar months between each account's earliest and latest period become
  `coverage_gaps` entries (`YYYY-MM-01/YYYY-MM-DD`) plus session warnings that never include the
  `account_key`. Accounts without an `account_key` (e.g. generic CSV) are skipped.
- **Cumulative balance continuity across sessions** (closing balance of session N vs opening
  of session N+1) is **deferred** — it needs multi-session store semantics (Phase 2) first.
- Per-statement integrity (opening ± Σrows = closing) remains the parser-level check
  (`PARSERS.md` §4); this is the *cross-file* complement.

## 15. Cross-currency policy (2026-12-10 review)

- **No auto-matching across currencies, ever** (§5): different `currency` on either side blocks
  every tier. No FX conversion exists in the engine.
- Cross-currency rows stay `unmatched`/`warning` with evidence; both sides remain visible.
- **Manual linking of a cross-currency pair is a Phase 3 user action**: it creates a link
  evidence record (`kind: own_transfer` or a future `manual_link`) *without* converting or
  changing either amount. Bank amounts stay authoritative as recorded.
- Exports keep per-row `currency`; **totals are per-currency** — the engine never sums across
  currencies into one number.
- Forex-markup rows on cards (original currency + markup fee line) are ordinary rows; no
  special tier until a fixture proves a pattern worth automating.

## 16. Test vectors (to be authored)

- shared-UTR merge; same-amount/no-UTR merge; each discount tier.
- masked wrapper name -> fall back to bank payee.
- reversal pair; lone reversal warning.
- own-transfer by ref; by amount+date; unpaired warning.
- duplicate across two provider exports; provider vs. manual.
- sign inference success; unknown sign → `warning` + excluded from confirmed totals, never
  defaulted to debit (D-022).
- `account_key` pairs a transfer across two statements with no store/Account entity (D-017).
- idempotent re-import (no duplicates).
- card-bill settlement classification; settlement with no card statement loaded (warning);
  partial card payment spanning cycles.
- partial reversal leaves residual spend; full reversal drops both rows.
- cross-currency non-match; typed-ref mismatch (UTR vs bank_ref) does not merge on `ref`.
- manual split preserves row accounting (parent + children sum to parent amount).
- **Guards (D-013):** wallet top-up + same-day equal-amount wallet payment does NOT merge
  (ref-conflict and/or load-claim); load pair (bank debit ↔ wallet credit, shared ref) is
  claimed by own-transfer, not merge; bank card-bill row not claimed by a wrapper row whose
  amount equals the bill total; wrapper row merges into a **card** row when funded by that card
  (bank row absent); bank row claimed before card row when both could match; blocked claim
  surfaces as `unmatched` + flag (fail loud, never dropped).
- **Guard refinements (D-020):** reversed wrapper payment (bank debit + reversal credit + wrapper
  row, shared ref) must not survive as spend; a ref-less wrapper row must not merge into a
  top-up reserved by load-narration when the wallet statement is absent; a ref-less wrapper row
  must not claim a card-bill row reserved by the settlement-target marker.
- **Settlement tiers (D-019):** each tier (`ref`, `issuer+amount`, `marker+amount`, `partial`);
  multiple cards with the same total stays ambiguous + `warning`; no card statement → kept +
  `warning`; multi-cycle partial payment keeps all card rows `posted`.
- **Cross-session ledger (D-021):** only `committed` sessions feed the default export; re-import
  of the same logical row keeps its `id`; undo restores the previous committed set.
- **File provenance (D-023):** rows reference `source_file_id`/hash; no raw filename appears in
  rows, evidence, logs, or exports.
- **EMI warning (§13):** card EMI + bank EMI in the same period → session warning, rows kept.
- **Parser partial failure (§PARSERS):** one unreadable file does not silently disappear; the
  session records the failed input and a warning.
- **Coverage (§14):** missing month across an account's imports → session `coverage_gaps`
  warning; contiguous imports → no gap.
- **Refund with foreign ref (§13):** stays a normal credit, not dropped, not merged.
- **Cross-currency (§15):** same amount/date, different currency → no merge, both visible;
  manual link (Phase 3) does not alter either amount.

## 17. Related docs

- [DATA_MODEL](DATA_MODEL.md) · [ARCHITECTURE](ARCHITECTURE.md) · [PARSERS](PARSERS.md) · [TESTING](TESTING.md)
