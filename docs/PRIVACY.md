# Privacy

> Status: planning. Privacy is a core feature, not a policy afterthought.

## 1. Principles

- **Local by default.** Statements are processed on the user's device.
- **No accounts, no cloud, no telemetry.**
- **No credentials.** Never request or store net-banking passwords, OTPs, PINs, or card PINs.
- **Transient secrets.** A statement PDF password is used only in memory to open the file and is
  never written to disk or logs.
- **Data minimization.** Store only what is needed; never store full account/card numbers.
- **Provable.** The no-network promise is enforced by tests, not just words.

## 2. What we collect

By default: **nothing**. There is no server component for normal use.

Optional, only with explicit opt-in:

- **Community merchant catalogue** (Phase 4) — minimal, non-personal mappings only.
- **AI insights** (Phase 5) — on-device or bring-your-own-key; opt-in, off by default.

## 3. Local data handling

- Stored locally (e.g. SQLite) with the user's own backup responsibility.
- Logs must not contain statement contents, account numbers, names, or amounts.
- Exports contain provenance/evidence the user explicitly requested.

## 4. Community catalogue (Phase 4) design constraints

Allowed fields, per contribution:

- normalized payee / UPI handle — **merchant handles only**; personal handles are never
  contributed (hashing a personal handle is not enough — it remains identifying),
- category label,
- app/catalogue version.

Forbidden fields (never sent):

- amounts, dates, timestamps, references/UTRs,
- account/card numbers, names, emails, device IDs,
- raw narration/free text,
- session or row identifiers.

Guarantees:

- Opt-in only; local overrides always win; contribution never blocks local use.
- Client-side normalization before any send; moderation and abuse controls.
- Data reviewed before public launch; equal care for retention.

## 5. AI features (Phase 5) constraints

- Off by default; explicit opt-in per use.
- Prefer **on-device** models or **bring-your-own-key**; never a default server upload.
- Send only approved, minimized data; document exactly what leaves the device.
- Users can revoke and delete; features must degrade gracefully without AI.

## 6. Threat model (initial)

| Risk | Mitigation |
|---|---|
| Accidental upload of statements | No network by default; CI network guard |
| Credentials requested by mistake | Hard product rule: never ask (D-007) |
| Sensitive data in logs/crashes | Redaction; no statement content in logs |
| Sensitive data in filenames or internal keys | Rows keep only an input hash + optional sanitized label; `account_key` is hashed and never exported (D-017, D-023) |
| Community payload leaks personal data | Strict allow-list schema; review |
| Third-party AI leaks data | Opt-in, minimized, BYO key / on-device |
| Shared computer exposure | Recommend OS account security; no secret storage |

## 7. User responsibilities

- **Back up local data.** Cloud backup of the store is deliberately disabled
  (`ARCHITECTURE.md` §7); the intended mechanism is the planned **user-initiated, encrypted
  full-store backup export** (`DECISIONS.md` D-014, proposed) — a local file the user stores
  wherever they choose. Until that ships, users are responsible for their own backup of the
  store.
- Protect the device/OS account.
- Use only statements they are entitled to process.

## 8. Compliance notes (non-legal-advice)

- Do not upload others' statements without authorization.
- The project is not a data fiduciary/service that stores user financial data.
- Before public launch, review applicable data-protection law (e.g. DPDP Act) with counsel.
- AGPL is a separate concern from data protection; see `DECISIONS.md` D-001.

## Related docs

- [SECURITY](../SECURITY.md) · [DECISIONS](DECISIONS.md) · [TESTING](TESTING.md) §8 · [DATA_MODEL](DATA_MODEL.md) §8
