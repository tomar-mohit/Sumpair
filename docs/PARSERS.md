# Parsers (Source Adapters)

> Status: Phase 0. Contract defined; `generic_csv`, `hdfc_savings_pdf`, and `icici_savings_pdf`
> are implemented in the Rust core (PDF text extraction behind a core-owned trait, D-018;
> pure-Rust backend retained after the Phase 0 benchmark, D-026 / `PDF_BACKEND_BENCHMARK.md`).

## 1. What an adapter is

A small, isolated module that turns **one source family** (a bank + document type + format)
into normalized rows. Adapters do **not** reconcile, categorize, or dedupe across sources.

Examples:

- `hdfc_savings_pdf`
- `icici_savings_pdf`
- `sbi_savings_pdf`
- `hdfc_creditcard_pdf`
- `cred_pdf`
- `phonepe_pdf`
- `generic_csv`

## 2. Adapter contract

```text
Adapter:
  name: string                      e.g. "hdfc_savings_pdf"
  version: semver                   e.g. "1.0.0"
  source_kind: bank|wrapper|card|generic
  formats: [pdf, csv, xlsx]

  detect(input) -> confidence 0..1  // can this adapter read this file?
  parse(input, opts) -> ParsedResult
```

`ParsedResult`:

```jsonc
{
  "source": "HDFC",
  "source_kind": "bank",
  "account": { "display_name": "HDFC savings", "institution": "HDFC", "currency": "INR" },
  "rows": [ /* normalized rows, see DATA_MODEL */ ],
  "meta": {
    "source_file_id": "input-1",       // session input entry; no raw filename (D-023)
    "source_file_label": null,         // optional sanitized display label
    "opening_balance_minor": 100000,   // if available; integer minor units (100 = 1.00 INR)
    "closing_balance_minor": 500000,   // if available
    "period": ["2026-06-01", "2026-11-30"],
    "adapter_version": "hdfc_savings_pdf@1.0.0"
  },
  "warnings": [ "first row sign unknown (not defaulted)", "..." ]
}
```

Requirements:

- Return normalized rows; never leak adapter-specific types into the core. Sign is derived by the
  core (`RECONCILIATION.md` §9); a row whose sign cannot be derived keeps its unsigned amount,
  sets `sign_inferred: false`, and is flagged — never defaulted (D-022).
- Emit the opaque `account_key` (D-017) or `null` plus the `pairing_disabled` warning when a
  source has no identifier; reference the session input via `source_file_id`; adapters never
  carry raw filenames or account numbers into rows (D-023).
- Extract refs (UTR/12-digit, bank-specific variants) into `refs`.
- Provide `balance_after_minor` when the format has it (enables sign inference + integrity checks).
- PDF text extraction is core-owned (D-018): adapters parse text, not raw PDFs, so every shell
  gets identical extraction. A password is passed transiently, never persisted.
- Report `opening_balance_minor`/`closing_balance_minor` when available, for a **statement
  integrity check**. All balances are integer minor units with the currency's ISO 4217 exponent —
  never floats (see `DATA_MODEL.md` §1).
- Report warnings rather than throwing, unless the file cannot be read at all. An unreadable file
  returns a failure result that the session records (with `sha256` + reason); the batch never
  silently omits it (`DATA_MODEL.md` §3).

## 3. Detection

- `detect()` inspects text headers, column titles, and structure (no side effects).
- Multiple adapters may match; pick the highest confidence, allow a manual override.
- Never auto-detect by file name alone (users rename files).

## 4. Integrity check

Where balances exist:

- Verify `prev ± amount_minor == balance_after_minor` per row and
  `opening_balance_minor ± sum == closing_balance_minor`.
- Run this check on **raw parsed rows, before reconciliation** (reconciliation legitimately
  consumes/removes rows).
- Mismatch -> warning + row flagged for review; never silently accept.

This is the single best guard against parser drift and missed rows.

## 5. Fixtures & golden tests

Every adapter ships with:

- Synthetic statements covering common layouts (multi-page, wrapped narrations, footers,
  encrypted PDF sample, credit vs. debit, reversals, discounts).
- A **golden output** file of normalized rows.
- Tests for detection confidence and integrity-check behavior.

Fixture rules:

- **Never** commit real statements, names, account numbers, or passwords.
- Fabricated or fully anonymized data only.
- Keep fixtures small but representative; add a case for every bug fixed.
- **Budget fixture-generation tooling** (2026-12-10 review): hand-authoring synthetic PDFs
  that exercise wrapped narrations, multi-page footers, and encrypted samples is real work.
  Use `tools/fixture_builder/` (specs in `fixtures/specs/`), which emits deterministic
  synthetic statement PDFs/CSVs from declarative row data so contributors are not
  hand-crafting PDFs per case. See its README and `ROADMAP.md` Phase 0.

## 6. Adding a bank (contributor flow)

1. Create an anonymized/synthetic sample (mask all identifiers).
2. Implement the adapter against the contract.
3. Add fixtures + golden output + tests.
4. Run the full suite; confirm no regressions.
5. Document known quirks in the adapter's own `README`/comments.
6. Open a PR with the bank, format, and statement type stated clearly.

Coverage is community-driven. See [`CONTRIBUTING.md`](../CONTRIBUTING.md).

## 7. Common format challenges (to standardize handling)

- Multi-line / wrapped narrations.
- Dates in multiple formats (`DD/MM/YY`, `DD.MM.YYYY`, `DD Mon YYYY`).
- Debit/credit sign not explicit (derive from balance; else warn).
- Missing opening balance.
- Password-protected PDFs (transient password, never persisted).
- Scanned/image PDFs (OCR — later, flagged as unsupported for now).
- Footer/header noise and page breaks splitting a row.
- Format changes over time (versioned adapters).

## 8. Security rules

- Never log statement contents in production.
- Never persist PDF passwords.
- Passwords come from transient user input, not a committed `.env`.
- Reject/ignore any instructions to upload the file.

## 9. Coverage matrix

Maintained here as adapters land:

| Institution | Savings PDF | Savings CSV | Credit card | Status |
|---|---|---|---|---|
| HDFC | `hdfc_savings_pdf` | planned | planned | implemented (Rust core) |
| ICICI | `icici_savings_pdf` | planned | planned | implemented (Rust core) |
| SBI | planned | planned | planned | — |
| Axis | planned | planned | planned | — |
| Kotak | planned | planned | planned | — |
| PhonePe | — | — | — | planned (wrapper) |
| CRED | — | — | — | planned (wrapper) |
| Generic CSV | — | `generic_csv` | — | implemented (Rust core) |

## Related docs

- [DATA_MODEL](DATA_MODEL.md) · [RECONCILIATION](RECONCILIATION.md) · [TESTING](TESTING.md) · [CONTRIBUTING](../CONTRIBUTING.md)
