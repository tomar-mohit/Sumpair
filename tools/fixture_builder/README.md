# Fixture builder

Generates synthetic statement fixtures (PDF and CSV) from declarative JSON specs in
`fixtures/specs/`. It exists so contributors do not hand-craft PDFs for every edge case
(`docs/PARSERS.md` §5, `docs/ROADMAP.md` Phase 0).

**Synthetic data only.** Specs and generated fixtures are committed; never put real names,
account numbers, UPI handles, emails, addresses, or amounts in a spec or generated file.

## Setup

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r tools\fixture_builder\requirements.txt
```

POSIX: `.venv/bin/python`.

## Usage

```powershell
# (Re)build every spec under fixtures/specs/
.\.venv\Scripts\python.exe tools\fixture_builder\build_fixtures.py

# Verify committed fixtures match their specs without writing
.\.venv\Scripts\python.exe tools\fixture_builder\build_fixtures.py --check

# Build one spec
.\.venv\Scripts\python.exe tools\fixture_builder\build_fixtures.py fixtures\specs\hdfc_savings\sample.json
```

Output is deterministic for the pinned `reportlab` version. `--check` is intended for CI:
it fails if a committed fixture is missing, stale, or edited by hand.

## Spec shape

Every spec is a JSON object:

| Field | Meaning |
|---|---|
| `template` | One of the templates below |
| `output` | Repo-relative path; must be under `fixtures/` and match the template's format |
| `meta` | Header fields and balances (see templates) |
| `rows` | Declarative statement rows, in statement order |

Dates are `YYYY-MM-DD`; amounts are quoted strings with at most 2 decimal places. The builder
validates the running balance chain (`previous - debit + credit == balance`) and the opening /
closing balances, so balancing mistakes fail the build instead of producing a wrong fixture.

### `hdfc_savings_pdf`

Columns: Date, Narration (wraps), Chq./Ref.No., Value Dt, Withdrawal Amt., Deposit Amt.,
Closing Balance. Requires `meta`: `institution`, `title`, `holder`, `account_masked`, `ifsc`,
`period_start`, `period_end`, `currency`, `opening_balance`, `closing_balance` (`branch`
optional). Row keys: `date`, `value_date`, `narration`, `ref`, and exactly one of
`withdrawal` / `deposit`, plus `balance`.

### `icici_savings_pdf`

Columns: S No., Value Date, Transaction Date, Cheque No., Transaction Remarks (wraps),
Withdrawal Amt., Deposit Amt., Balance. Same `meta` requirements as HDFC. Row keys: `date`,
`value_date`, `cheque`, `remarks`, and exactly one of `withdrawal` / `deposit`, plus `balance`.

### `generic_csv`

Columns: `date,description,ref,amount,balance` with signed `amount` (negative = debit). Row
keys: `date`, `description`, `ref`, `amount`, `balance`. `opening_balance` / `closing_balance`
in `meta` are optional but validated when present.

## Adding a template

1. Add the renderer and validation in `build_fixtures.py`.
2. Add a spec under `fixtures/specs/<source>/`.
3. Run the builder, review the output visually, and commit the spec plus generated fixture.

Every page carries a `SYNTHETIC STATEMENT - NOT REAL FINANCIAL DATA` footer.
