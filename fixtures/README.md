# Fixtures

Synthetic and anonymized sample statements used for tests and parser development.

## Hard rules

- **No real financial data.** Never commit or upload real statements, names, account/card
  numbers, UPI IDs, passwords, emails, or addresses.
- Create synthetic statements that reproduce the *shape* of a format (columns, wrapping,
  footers, page breaks), not real values.
- If you must anonymize a real statement, do it by hand and verify every field. Do not rely on
  find/replace alone.
- Passwords used to open fixture PDFs are fake and safe to commit.
- `.gitignore`'s `!fixtures/**/*.pdf` rule is **not** a privacy guarantee: a real statement
  renamed into a fixture folder would be committed. Review every PDF before `git add`; a
  pre-commit PII/secret scan is planned and required before the repo is public.

## Layout

```
fixtures/
  specs/
    <source>/<case>.json    declarative builder input (tools/fixture_builder)
  <source>/                 e.g. hdfc_savings, icici_savings, cred, phonepe, generic_csv
    <case>.pdf | <case>.csv generated from the matching spec
    expected.json           normalized rows (golden)
  reconcile/
    shared-utr/             inputs/..., expected.json
    discount-tiers/         inputs/..., expected.json   (marker+name, marker, name)
    reversals/              full, partial, lone-warning
    own-transfers/          by-ref, by-amount+date, unpaired-warning
    duplicates/             overlapping exports, provider vs manual
    guards/                 top-up-false-merge, ref-conflict, load-claim, wrapper->card
```

## Adding a fixture

1. Add or extend a spec under `fixtures/specs/<source>/` and run
   `python tools/fixture_builder/build_fixtures.py` (see
   [`../tools/fixture_builder/README.md`](../tools/fixture_builder/README.md)); never hand-craft
   PDFs. If no template fits the format yet, add one there first.
2. Add the expected normalized output (`expected.json`).
3. Add a test referencing it (when code exists).
4. Keep it minimal but representative; add a case for each bug fixed.

See [`../docs/TESTING.md`](../docs/TESTING.md) and [`../docs/PARSERS.md`](../docs/PARSERS.md).
