# Release

> Status: planning. No releases yet. Defines versioning, artifacts, and the release checklist.

## 1. Versioning

- **SemVer** (`MAJOR.MINOR.PATCH`).
- MAJOR: incompatible data-model/schema changes.
- MINOR: new adapters/features, backward-compatible.
- PATCH: fixes, parser corrections.
- Engines and adapters carry their own versions; stored sessions record adapter versions.

## 2. Release channels

- `alpha` — internal, schema still moving.
- `beta` — feature-complete for a milestone; schema stabilized for that minor.
- `stable` — promoted after a beta with no blocking issues.

## 3. Artifacts (target)

| Artifact | Notes |
|---|---|
| Android APK/AAB | first user-facing shell (D-006) |
| CLI / library | primary engine distribution |
| Browser bundle | static, offline-capable |
| Desktop build | per-OS, if Tauri chosen |
| Source tarball | AGPL source for every binary |

Every binary release must ship with corresponding **source** (AGPL-3.0-only obligation).

## 4. Release checklist

- [ ] `CHANGELOG.md` updated (`Unreleased` -> version).
- [ ] Version bumped consistently across packages.
- [ ] Full test suite green (unit, golden, integration, privacy/network guard).
- [ ] Fixtures contain no real data; secret scan clean.
- [ ] `extract.py` personal-data scrub complete, or the file is excluded from the published
      artifact (D-016 publication gate).
- [ ] No outbound network by default (verified).
- [ ] Docs updated (README, ROADMAP, schema/version notes).
- [ ] `LICENSE` and notices present; source available.
- [ ] Migration notes if schema changed.
- [ ] Manual QA on a real personal statement (local only, uncommitted).
- [ ] Tag signed (once signing is set up).

## 5. Changelog

- Follow **Keep a Changelog** structure (Added/Changed/Deprecated/Removed/Fixed/Security).
- Link issues/decisions where useful.
- Note adapter additions and any behavior changes in reconciliation.

## 6. Compatibility & migrations

- Announce schema changes a minor ahead where possible.
- Provide migration for stored sessions/data on MAJOR changes.
- Never silently drop user edits or evidence.

## 7. Security advisories

- Security fixes get a `SECURITY` changelog entry and, when warranted, an advisory.
- Coordinate disclosure per [`SECURITY.md`](../SECURITY.md).

## 8. Post-release

- Monitor issues for parser breakage after bank format changes.
- Keep a rollback path; releases are reproducible where practical.
- Refresh the market/demand snapshot in `VISION.md` before any public launch.

## Related docs

- [ROADMAP](ROADMAP.md) · [TESTING](TESTING.md) · [DECISIONS](DECISIONS.md) · [CHANGELOG](../CHANGELOG.md)
