# Security Policy

## Reporting a vulnerability

Please **do not** open a public issue for security problems.

Report privately to the maintainers (contact to be added before public launch). Include:

- a description of the issue and its impact,
- steps to reproduce, ideally with a **synthetic** sample,
- affected version/commit,
- any suggested fix.

We will acknowledge receipt, investigate, and coordinate disclosure.

## Scope

In scope:

- Data leakage (statements, identifiers, logs).
- Unintended network egress in the default path.
- Credential/secret handling (we should never ask for or store them).
- Parser input handling that could become a code-execution or denial-of-service vector.
- Community-catalogue payloads that could leak personal data (Phase 4).
- Supply-chain issues in dependencies.

Out of scope:

- Bugs in third-party bank statement formats (report to the bank).
- Social engineering.
- Issues requiring the user to have already lost control of their device.

## Security principles (enforced by design)

- **No credentials, ever** (net-banking passwords, OTPs, PINs). See `docs/DECISIONS.md` D-007.
- **Local-first, no telemetry.** No outbound network by default.
- **Transient PDF passwords** used only in memory, never persisted.
- **No statement contents in logs.**
- **Fixtures are synthetic/anonymized only.**

## Supported versions

Pre-alpha: no supported versions yet. This section will list supported releases once they exist.

## Dependency hygiene

- Minimize dependencies; prefer well-maintained ones.
- Review new dependencies for native code and network behavior.
- Run secret and dependency scans in CI (planned).

## Related docs

- [`docs/PRIVACY.md`](docs/PRIVACY.md)
- [`docs/DECISIONS.md`](docs/DECISIONS.md)
- [`docs/TESTING.md`](docs/TESTING.md) §8
