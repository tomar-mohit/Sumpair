//! Local salted account identity (`DATA_MODEL.md` §1, D-017).
//!
//! `account_key` is a fixed-length, non-reversible hash of a per-install salt plus the
//! normalized institution and digits-only account/card identifier. It is internal metadata:
//! never exported, logged, or placed in evidence detail.

use sha2::{Digest, Sha256};

/// Length in hex characters of a derived account key.
pub const ACCOUNT_KEY_HEX_LEN: usize = 64;

/// Warning recorded when a source gives no account/card identifier: pairing is disabled and
/// the rows fall back to `account_label` (D-017).
pub const WARNING_PAIRING_DISABLED: &str =
    "pairing_disabled: no account identifier; account_key is null";

const DOMAIN: &[u8] = b"sumpair.account_key.v1\0";

/// Opaque account identity. Never export or log; `Debug` is redacted.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct AccountKey(String);

impl AccountKey {
    /// The hex-encoded opaque key, for storing in [`crate::model::Row::account_key`].
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for AccountKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccountKey(<redacted>)")
    }
}

/// Derives [`AccountKey`] values under one per-install salt.
#[derive(Clone)]
pub struct AccountKeyDeriver {
    salt: [u8; 32],
}

impl std::fmt::Debug for AccountKeyDeriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccountKeyDeriver(<redacted>)")
    }
}

impl AccountKeyDeriver {
    /// Create a deriver from a per-install salt.
    pub fn new(salt: [u8; 32]) -> Self {
        Self { salt }
    }

    /// Generate a fresh random salt from the operating system CSPRNG.
    pub fn generate_salt() -> Result<[u8; 32], getrandom::Error> {
        let mut salt = [0u8; 32];
        getrandom::getrandom(&mut salt)?;
        Ok(salt)
    }

    /// Derive an account key from an institution name and an account/card identifier.
    ///
    /// Returns `None` when either side normalizes to nothing (no usable identifier). Callers
    /// must then fall back to `account_label`, disable pairing, and attach
    /// [`WARNING_PAIRING_DISABLED`] (D-017).
    pub fn derive(&self, institution: &str, identifier: &str) -> Option<AccountKey> {
        let institution = normalize_institution(institution);
        let identifier = normalize_account_identifier(identifier);
        if institution.is_empty() || identifier.is_empty() {
            return None;
        }
        let mut hasher = Sha256::new();
        hasher.update(DOMAIN);
        hasher.update(self.salt);
        hasher.update((institution.len() as u32).to_le_bytes());
        hasher.update(institution.as_bytes());
        hasher.update((identifier.len() as u32).to_le_bytes());
        hasher.update(identifier.as_bytes());
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(ACCOUNT_KEY_HEX_LEN);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{byte:02x}");
        }
        Some(AccountKey(hex))
    }
}

/// Case-fold and collapse whitespace so "HDFC  Bank" and "hdfc bank" derive the same key.
pub fn normalize_institution(institution: &str) -> String {
    institution
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

/// Strip every non-digit separator (`XXXX1234`, `1234-5678`, `1234 5678` -> digits).
pub fn normalize_account_identifier(identifier: &str) -> String {
    identifier.chars().filter(|c| c.is_ascii_digit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SALT_A: [u8; 32] = [7u8; 32];
    const SALT_B: [u8; 32] = [8u8; 32];

    #[test]
    fn same_normalized_inputs_derive_same_key() {
        let deriver = AccountKeyDeriver::new(SALT_A);
        let a = deriver.derive("HDFC", "50100-0000-0000").unwrap();
        let b = deriver.derive(" hdfc ", "50100 0000 0000").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.as_str().len(), ACCOUNT_KEY_HEX_LEN);
    }

    #[test]
    fn different_institution_identifier_or_salt_differs() {
        let deriver = AccountKeyDeriver::new(SALT_A);
        let base = deriver.derive("HDFC", "50100").unwrap();
        assert_ne!(base, deriver.derive("ICICI", "50100").unwrap());
        assert_ne!(base, deriver.derive("HDFC", "50101").unwrap());
        assert_ne!(
            base,
            AccountKeyDeriver::new(SALT_B)
                .derive("HDFC", "50100")
                .unwrap()
        );
    }

    #[test]
    fn masked_identifier_uses_only_visible_digits() {
        let deriver = AccountKeyDeriver::new(SALT_A);
        let masked = deriver.derive("HDFC", "XXXXXXXXXX0000").unwrap();
        let plain = deriver.derive("HDFC", "0000").unwrap();
        assert_eq!(masked, plain);
    }

    #[test]
    fn missing_identifier_or_institution_yields_none() {
        let deriver = AccountKeyDeriver::new(SALT_A);
        assert!(deriver.derive("HDFC", "").is_none());
        assert!(deriver.derive("HDFC", "XXXX-****").is_none());
        assert!(deriver.derive("  ", "0000").is_none());
    }

    #[test]
    fn key_does_not_reveal_inputs_in_debug_or_text() {
        let deriver = AccountKeyDeriver::new(SALT_A);
        let key = deriver.derive("HDFC", "5010099988887777").unwrap();
        assert!(!key.as_str().contains("5010099988887777"));
        assert!(!key.as_str().contains("HDFC"));
        assert_eq!(format!("{key:?}"), "AccountKey(<redacted>)");
        assert_eq!(format!("{deriver:?}"), "AccountKeyDeriver(<redacted>)");
    }

    #[test]
    fn derivation_is_pinned_for_stability() {
        let deriver = AccountKeyDeriver::new([0u8; 32]);
        let key = deriver.derive("HDFC", "0000").unwrap();
        assert_eq!(
            key.as_str(),
            "72e96532a358593e8eb618812dc82c464525378a4422464d10cf34ba9ddba820"
        );
    }

    #[test]
    fn generated_salts_are_random() {
        let a = AccountKeyDeriver::generate_salt().unwrap();
        let b = AccountKeyDeriver::generate_salt().unwrap();
        assert_ne!(a, b);
    }
}
