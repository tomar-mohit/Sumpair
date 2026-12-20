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
    <scenario>/
      input.json              compact synthetic rows + optional config/card_statements
      expected.json           golden reconciliation projection
```

Current reconciliation scenarios: `shared-utr`, `guard-ref-conflict`, `guard-load-claim`,
`guard-ref-less-topup`, `guard-reversed-wrapper`, `guard-settlement-target`, `wrapper-card`,
`reversals`, `own-transfers`, `duplicates`, `settlements-tiers`, `settlements-partial`, and
`settlements-ambiguous`.

### Golden reconciliation fixtures

`core/tests/reconcile_golden.rs` treats every directory under `fixtures/reconcile/` as a
scenario and requires at least 10 scenarios. It builds `Row` values from `input.json`, runs
`reconcile` twice to check determinism, verifies row accounting (`rows_in == surviving +
consumed + dropped`), requires evidence on every consumed/dropped row and stable surviving-row
ordering, then compares the full projection (`rows_in`, `rows`, `consumed`, `dropped`) exactly
with `expected.json`. Both schemas reject unknown fields so fixture typos fail loudly.

- **`input.json`:** optional `config` (`ReconcileConfig` overrides; omitted fields use defaults),
  optional `card_statements`, and `rows`. Each row requires `id`, `date` (ISO), `amount_minor`,
  `source`, `source_kind`, and `account` (used as the synthetic opaque `account_key`). Optional
  fields: `description` (`""`), `payee`, `refs` (`[]`), `currency` (`"INR"`), `source_file_id`
  (`"file-<id>"`), `sign_inferred` (`true`), `source_status` (`"success"`), `disposition`
  (`"posted"`), and `warnings` (`[]`). The harness attaches adapter `fixture@1.0.0` and session
  `session-golden`.
- **`expected.json`:** `rows_in` plus `rows`, `consumed`, `dropped`. Each projected row has `id`,
  `date`, `amount_minor`, `sign_inferred`, `currency`, `disposition`, `warnings`, and `evidence`
  entries with `kind`, `rule`, `related_ids`, and `confidence`. Internal fields such as evidence
  `detail` and version metadata are validated by the harness but not projected.

Golden updates are manual and reviewed, never auto-accepted. Run the harness with
`cargo test -p sumpair-core --test reconcile_golden`; workspace tests also cover the unit-vector
contracts in `core/tests/reconcile_vectors.rs`.

## Adding a fixture

1. Add or extend a spec under `fixtures/specs/<source>/` and run
   `python tools/fixture_builder/build_fixtures.py` (see
   [`../tools/fixture_builder/README.md`](../tools/fixture_builder/README.md)); never hand-craft
   PDFs. If no template fits the format yet, add one there first.
2. Add the expected normalized output (`expected.json`).
3. Add a test referencing it (when code exists).
4. Keep it minimal but representative; add a case for each bug fixed.

See [`../docs/TESTING.md`](../docs/TESTING.md) and [`../docs/PARSERS.md`](../docs/PARSERS.md).
