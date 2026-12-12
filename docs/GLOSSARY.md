# Glossary

Shared vocabulary used across the docs.

- **Adapter** — A plug-in module that parses one source family (bank + format) into normalized rows.
- **Bank row** — A transaction parsed from a bank statement; authoritative for amount and date.
- **Wrapper** — A payment app/export layered over a bank (PhonePe, Google Pay, Paytm, CRED).
- **Wrapper row** — A transaction from a wrapper, matched to a bank row for merchant context.
- **Own transfer** — Money moved between the user's own accounts; excluded from income/expense.
- **Reversal** — A transaction that cancels an earlier one (same ref, opposite amount).
- **Discount (wrapper)** — Case where the wrapper's face value differs from the bank charge
  (e.g. CRED coins/vouchers); the bank amount wins.
- **Merge** — Attaching a wrapper row to its bank row (wrapper row is consumed, not double-counted).
- **Dedupe** — Removing duplicate/overlapping copies of the same movement across exports.
- **Evidence** — Structured data explaining a merge/drop/pair decision (shown in review).
- **Match tier** — A ranked matching strategy (`ref`, `exact`, `discount:*`); stronger first.
- **Unmatched** — A wrapper row with no bank row; kept and flagged (may be real unbacked spend).
- **Provider / rule** — Local mapping from a narration/payee pattern to name/label/category.
- **Normalized row** — Canonical transaction shape used by the engine (see `DATA_MODEL.md`).
- **Session** — One import batch; reviewable, amendable, and reversible.
- **Fixture** — A synthetic/anonymized statement used for testing.
- **Golden test** — Test comparing engine output to a fixed expected file.
- **Invariant** — A property that must always hold (e.g. each movement appears once).
- **Sign inference** — Deriving debit/credit from the running balance. If it fails, the row stays
  `warning` and is excluded from confirmed totals; never defaulted (D-022).
- **Account key** — Internal, per-install-salted hash identifying a statement account for pairing
  and coverage without storing the account/card number; never exported (D-017).
- **Committed session** — An import batch the user has committed; only committed sessions feed the
  default ledger/export (D-021).
- **Confirmed vs pending totals** — Headline totals count only reconciled rows; sign-unknown,
  `unmatched`, and `warning` rows are reported separately as pending review (`EXPORT.md` §2.1).
- **Integrity check** — Verifying rows against opening/closing balances to catch parser drift.
- **FIU / AA** — Financial Information User / Account Aggregator; India's regulated data-sharing roles.
- **Local-first** — Data and processing stay on the user's device by default.
- **Settlement** — A bank debit paying a credit-card bill; settles card spend already counted, not new spend.
- **Split** — A user-created division of one posted row into child rows summing to the parent; the parent stays `posted`.
- **Source status vs. disposition** — `source_status` is what the source reported (success/failed/pending); `disposition` is what the engine decided.
- **Residual** — Remaining spend after a partial reversal; representation is an open decision (ARCHITECTURE §8).
- **Posted** — Disposition of a normal surviving ledger row (renamed from `kept` in the 2026-12-10 review so the enum value does not collide with the `surviving` aggregate; D-013).
- **Surviving row** — Aggregate over dispositions `posted`, `card_settlement`, `own_transfer`, `unmatched`, `warning`; the `rows_in`/`rows_out` accounting invariant counts this set (RECONCILIATION §11).
- **Merge guard** — Ref-conflict / load-claim rules inside `merge_wrappers` that block false matches (notably wallet top-up vs. equal-amount payment); load-bearing, do not remove (D-013). Load-claim applies only to cross-account opposite-sign rows (D-020).
- **Merge reserve** — Load-narration / settlement-target exclusions that keep ref-less rows out of wrapper merge and route them to own-transfer or settlement classification (D-020).
- **Settlement tier** — Ranked card-bill match: `settlement:ref`, `settlement:issuer+amount`,
  `settlement:marker+amount`, `settlement:partial` (D-019).
- **Wallet load** — Bank debit funding a wallet credit; paired as an own transfer, reserved from wrapper merge (RECONCILIATION §5.1, §7).
- **Coverage check** — Session-level annotation of missing statement periods per account (`coverage_gaps`); warns, never mutates rows (RECONCILIATION §14).

## Related docs

- [VISION](VISION.md) · [ARCHITECTURE](ARCHITECTURE.md) · [DATA_MODEL](DATA_MODEL.md) · [RECONCILIATION](RECONCILIATION.md)
