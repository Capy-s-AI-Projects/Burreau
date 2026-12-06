//! Database keys: generation, the OS keychain, and the recovery key.

use anyhow::{Context, Result, bail};
use rand::RngCore;
use zeroize::{Zeroize, ZeroizeOnDrop};

const KEYCHAIN_SERVICE: &str = "app.burreau.notes";

/// A 256-bit database key, wiped from memory when dropped.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct DbKey([u8; 32]);

impl DbKey {
    pub fn generate() -> Self {
        let mut k = [0u8; 32];
        rand::rng().fill_bytes(&mut k);
        Self(k)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let arr: [u8; 32] = bytes.try_into().context("a database key is 32 bytes")?;
        Ok(Self(arr))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The recovery key as the user sees it: 64 hex digits in groups of 4.
    pub fn to_recovery_string(&self) -> String {
        let hex = hex::encode_upper(self.0);
        hex.as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Parses a recovery key, ignoring spaces, dashes and case.
    pub fn from_recovery_string(s: &str) -> Result<Self> {
        let clean: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if clean.len() != 64 {
            bail!("a recovery key has 64 letters and digits");
        }
        Self::from_bytes(&hex::decode(clean)?)
    }
}

impl std::fmt::Debug for DbKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DbKey(…)")
    }
}

/// The OS keychain (macOS Keychain, Windows Credential Manager, Linux Secret Service).
pub struct Keychain {
    account: String,
}

impl Keychain {
    /// `account` identifies one database (its id), so several can coexist.
    pub fn new(account: &str) -> Self {
        Self {
            account: account.to_owned(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new(KEYCHAIN_SERVICE, &self.account)
            .context("the OS keychain is not available")
    }

    pub fn store(&self, key: &DbKey) -> Result<()> {
        self.entry()?
            .set_secret(key.as_bytes())
            .context("saving the key to the OS keychain")
    }

    /// `Ok(None)` when no key is stored for this account.
    pub fn load(&self) -> Result<Option<DbKey>> {
        match self.entry()?.get_secret() {
            Ok(mut bytes) => {
                let key = DbKey::from_bytes(&bytes);
                bytes.zeroize();
                key.map(Some)
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e).context("reading the key from the OS keychain"),
        }
    }

    pub fn delete(&self) -> Result<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e).context("removing the key from the OS keychain"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_string_round_trip() {
        let k = DbKey::generate();
        let s = k.to_recovery_string();
        assert_eq!(s.len(), 64 + 15);
        let back = DbKey::from_recovery_string(&s.to_lowercase().replace('-', " ")).unwrap();
        assert_eq!(back.as_bytes(), k.as_bytes());
        assert!(DbKey::from_recovery_string("abcd").is_err());
    }

    /// Touches the real OS keychain, so it only runs when asked:
    /// `cargo test -p burreau-core -- --ignored keychain`
    #[test]
    #[ignore]
    fn keychain_round_trip() {
        let kc = Keychain::new("test-keychain-round-trip");
        kc.delete().unwrap();
        assert!(kc.load().unwrap().is_none());
        let k = DbKey::generate();
        kc.store(&k).unwrap();
        assert_eq!(kc.load().unwrap().unwrap().as_bytes(), k.as_bytes());
        kc.delete().unwrap();
        assert!(kc.load().unwrap().is_none());
    }
}
