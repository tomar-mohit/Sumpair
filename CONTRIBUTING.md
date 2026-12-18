# Contributing

Thanks for helping. This project is early (Phase 0): design docs plus a Rust engine scaffold
(`core/`, `shells/cli/`) and a synthetic fixture-builder (`tools/fixture_builder/`). The most
valuable contributions right now are **synthetic fixtures**, parser adapters, and doc review.

## Development

```powershell
cargo test --workspace
python tools/fixture_builder/build_fixtures.py --check
```

The fixture-builder needs `pip install -r tools/fixture_builder/requirements.txt` (see its
README). CI runs the same checks.

## Before you contribute

1. Read [`README.md`](README.md) and [`docs/VISION.md`](docs/VISION.md).
2. Read [`docs/PRIVACY.md`](docs/PRIVACY.md) and [`docs/TESTING.md`](docs/TESTING.md).
3. Read [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).

## Golden rules

- **Never submit real financial data.** No real statements, names, account/card numbers,
  passwords, emails, or addresses. Use synthetic or fully anonymized samples only. Review every
  PDF before `git add` — the fixture `.gitignore` exception is not a privacy guarantee.
- **Never add telemetry, analytics, or network calls** to the default path.
- **Never request credentials, OTPs, or PINs.**
- **No silent drops.** Ambiguity must surface as a warning or unmatched row.
- **Explain matches.** Reconciliation decisions must carry evidence.

## What we need most

- **Synthetic fixtures** for banks/cards/wallets (safe, anonymized samples).
- **Parser adapters** behind the contract in [`docs/PARSERS.md`](docs/PARSERS.md).
- **Test cases** for reconciliation edge cases in [`docs/RECONCILIATION.md`](docs/RECONCILIATION.md).
- **Docs** clarity, worked examples, translations.

## How to add a bank/format

1. Create a synthetic or fully anonymized sample.
2. Implement an adapter per `docs/PARSERS.md` (once the adapter trait lands).
3. Add fixtures + golden output + tests.
4. Run the full suite; add a case for the bug/feature you fixed.
5. Open a PR stating the bank, format, and statement type.

## Pull requests

- Keep changes focused; one concern per PR.
- Include tests and fixture updates with parser changes.
- Update docs and `CHANGELOG.md` where relevant.
- Golden-file changes require explicit review.
- Ensure the secret scan and network guard pass.

## Licensing of contributions

- Contributions are under **AGPL-3.0-only** (see [`LICENSE`](LICENSE)).
- Sign-off / CLA policy is **open** (see [`docs/DECISIONS.md`](docs/DECISIONS.md) D-008).
  Until resolved, be aware contributions may need a sign-off.

## Commit style

- Concise, imperative subject; explain the *why* in the body.
- Reference issues/decisions where useful.

## Reporting problems

- Bugs: include the bank/format and a **synthetic** reproduction.
- Security: see [`SECURITY.md`](SECURITY.md) — do not open a public issue for vulnerabilities.

## Questions

Open a discussion/issue. Be kind; see the Code of Conduct.
