# Project Vision

> Project name: **Sumpair**. Status: planning.

## 1. The problem

A single rupee can appear as many lines:

- the **bank** row (`UPI/PHONEPE/XXXX123` or `POS TXN` — merchant often missing),
- the **wallet** row (PhonePe / Google Pay / Paytm — has the merchant, but is only a wrapper),
- the **card / rewards** row (CRED, card statements — face value differs from what the bank charged),
- and the **settlement** row (a card bill paid from the bank, which is not new spending).

Existing tools break in predictable ways:

1. **Double counting.** Importing bank + wallet counts the same payment twice.
2. **Fake income/expense.** Moving money between your own accounts looks like a credit in one
   and a debit in the other.
3. **Ghost spend.** Reversed transactions remain in the ledger.
4. **Discount drift.** CRED shows the face value; the bank is charged post-discount.
5. **Garbage names.** UPI narrations do not reliably identify the merchant.
6. **Privacy tax.** The convenient apps want SMS inbox, email, or net-banking access.
7. **Manual fatigue.** Excel works for about three days.

## 2. Evidence this is worth building

Research snapshot (to be refreshed before public launch):

- **Open-source personal finance has durable demand.** Firefly III (~25k GitHub stars) and
  Actual Budget (~31k) show people will self-host and contribute to money tools.
- **India-specific statement parsing is attempted but unsolved.** Several open-source parsers
  exist (`local-finance`, `india2actual`, `indian-bank-statement-parser`,
  `Bank_statement_analysis`) but all are small and explicitly fragile. The niche is real *and*
  the hard part is parsing/reconciliation, not the idea.
- **People pay for this.** Commercial statement converters (DocuClipper, BankConvert, etc.)
  charge meaningfully per page/statement — mostly for accounting volume, but it proves the pain.
- **Community complaints match the feature set.** Public threads repeatedly cite bad UPI
  merchant names, distrust of SMS/net-banking access, failure of manual tracking, and lack of
  actionable insight.
- **Account Aggregator is not the accessible path.** RBI's AA framework is regulated; a free
  open-source project cannot be an FIU. PDF/CSV import is therefore the durable entry point.

## 3. Who this is for

Primary:

- Privacy-conscious people with **multiple accounts, cards, and wallets**.
- Power users who already export statements and reconcile monthly.
- NRIs / expats juggling accounts across countries.
- Light professional use (freelancers, small firms) — not full accounting suites.

Explicit **non-users**:

- People who want zero-effort automatic tracking and will grant SMS access (SMS apps own this).
- Users who want a bank-connecting app with credentials (we will never do this).

## 4. Differentiation

The moat is **not** "we parse PDFs." It is:

1. **Reconciliation truth** — wrappers, reversals, own transfers, discounts, overlapping exports.
2. **Explainability** — every match carries evidence; nothing is silently dropped.
3. **Local-first privacy** — files never leave the device by default.
4. **A community merchant catalogue** — privacy-preserving payee → category knowledge
   (no amounts, dates, or user IDs).
5. **Portability** — export to open formats; no lock-in.

## 5. Principles

- Local-first; offline by default.
- The bank is the source of truth for amount and date.
- Fail loudly; surface ambiguity instead of hiding it.
- Human-in-the-loop review before anything is final.
- No telemetry, no credentials, no background network calls.
- Copyleft engine (AGPL-3.0-only) so improvements stay open.

## 6. Non-goals (for now)

- Account Aggregator / direct bank API integration (regulated; partner-dependent; later).
- Holding user data on a server.
- Moving money, payments, or credit.
- SMS/notification scraping.
- Full double-entry accounting or tax filing.
- Financial advice.

## 7. Long-term vision (horizon)

- **Community merchant catalogue**: crowd-sourced, privacy-preserving mapping from normalized
  payee/UPI handle to category. Optional, opt-in, moderated, locally overridable.
- **Import sessions**: repeatable monthly workflows with history, diffs, and undo.
- **Habits & insights**: budgets, recurring detection, "what changed" reviews — computed locally.
- **Optional AI**: bring-your-own-key or on-device only; never a default upload.
- **Integrations**: partner-mediated AA / bank feeds *if and only if* they can be done without
  compromising the privacy model. Parked, not promised.

## 8. Success signals

Qualitative:

- A user can reconcile a messy month across bank + card + wallet and **trust the total**.
- The headline total is confirmed-only; unmatched/ambiguous/sign-unknown rows are visibly
  separated as pending review, never folded into the headline number.
- Unmatched/ambiguous rows are rare and explainable.
- Contributors add banks via fixtures without touching the core.

Quantitative (tentative):

- Reconciliation precision/recall measured at the **underlying-movement** level against labeled
  fixture ground truth, above a threshold agreed before Phase 0 exit (method and labeling plan in
  `TESTING.md` §5.1; threshold TBD).
- Zero network egress by default (verifiable).
- Time-to-first-ledger under a few minutes for a new user.

## 9. Risks

- **Parser fragility** across banks/formats/years — mitigated by fixtures, adapters, community.
- **Trust** — any hint of data exfiltration kills the project; privacy must be provable.
- **Scope creep** (AI, integrations, budgets) before reconciliation is solid.
- **Legal** — data handling, trademarks, license enforcement (see DECISIONS and PRIVACY).
- **Adoption** — mass consumers may not download PDFs monthly; aim at power users first.
