//! Where the notes live on disk and how they are unlocked.
//!
//! A vault is a folder with two files:
//! - `burreau.db`: the SQLCipher database, encrypted with a random 256-bit key;
//! - `burreau.key`: a small JSON file saying how that key is kept. In keychain mode (the default)
//!   the key is in the OS keychain and the file holds no secret. In passphrase mode the file holds
//!   the key encrypted (XChaCha20-Poly1305) with a key derived from the passphrase (Argon2id).
//!
//! The recovery key is the database key itself, written for humans
//! ([`DbKey::to_recovery_string`]). With it the notes can always be opened.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::Error;
use crate::keys::{DbKey, SecretStore};
use crate::notes::Store;

pub const DB_FILE: &str = "burreau.db";
pub const KEY_FILE: &str = "burreau.key";

/// How the database key is protected.
pub enum Protection {
    /// In the OS keychain: the app opens without a prompt.
    Keychain,
    /// Wrapped with a passphrase typed at launch.
    Passphrase(Zeroizing<String>),
}

impl Protection {
    pub fn passphrase(p: &str) -> Self {
        Self::Passphrase(Zeroizing::new(p.to_owned()))
    }
}

/// How to unlock.
pub enum Unlock<'a> {
    Keychain,
    Passphrase(&'a str),
    RecoveryKey(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Keychain,
    Passphrase,
}

#[derive(Serialize, Deserialize)]
struct KeyFile {
    format: u32,
    /// Identifies this vault; also the keychain account name.
    db_id: String,
    mode: Mode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wrapped: Option<Wrapped>,
}

#[derive(Serialize, Deserialize)]
struct Wrapped {
    kdf: String,
    m_kib: u32,
    t: u32,
    p: u32,
    salt: String,
    nonce: String,
    ciphertext: String,
}

/// Argon2id cost for new passphrases: 64 MiB, 3 passes (about half a second).
#[cfg(not(test))]
const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
#[cfg(test)]
const KDF: (u32, u32, u32) = (1024, 1, 1);

/// A notes folder.
pub struct Vault {
    dir: PathBuf,
    secrets: Box<dyn SecretStore>,
}

impl Vault {
    pub fn new(dir: impl Into<PathBuf>, secrets: impl SecretStore + 'static) -> Self {
        Self {
            dir: dir.into(),
            secrets: Box::new(secrets),
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.dir.join(DB_FILE)
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join(KEY_FILE)
    }

    /// Whether this folder already holds notes (first run is when it doesn't).
    pub fn exists(&self) -> bool {
        self.key_path().exists() || self.db_path().exists()
    }

    pub fn mode(&self) -> Result<Mode> {
        Ok(self.read_key_file()?.mode)
    }

    /// Creates a new, empty vault. Returns the open store and the key, whose recovery form must
    /// be shown to the user once.
    pub fn create(&self, protection: Protection) -> Result<(Store, DbKey)> {
        if self.exists() {
            bail!("there are already notes in {}", self.dir.display());
        }
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let key = DbKey::generate();
        let db_id = uuid::Uuid::now_v7().to_string();
        self.write_protection(&db_id, &key, protection)?;
        let store = Store::open(&self.db_path(), &key)?;
        Ok((store, key))
    }

    /// Gets the database key.
    pub fn key(&self, how: Unlock) -> Result<DbKey> {
        let file = self.read_key_file()?;
        match how {
            Unlock::Keychain => {
                if file.mode != Mode::Keychain {
                    bail!("these notes are protected by a passphrase");
                }
                self.secrets
                    .load(&file.db_id)?
                    .ok_or_else(|| Error::KeyMissing.into())
            }
            Unlock::Passphrase(p) => {
                let w = file
                    .wrapped
                    .as_ref()
                    .filter(|_| file.mode == Mode::Passphrase)
                    .ok_or_else(|| anyhow!("these notes are not protected by a passphrase"))?;
                unwrap_key(w, p, &file.db_id)
            }
            Unlock::RecoveryKey(r) => {
                let key = DbKey::from_recovery_string(r).map_err(|_| Error::WrongRecoveryKey)?;
                // Only opening the database can tell whether it is the right one.
                match crate::db::open_raw(&self.db_path(), &key) {
                    Ok(_) => Ok(key),
                    Err(e) if matches!(e.downcast_ref::<Error>(), Some(Error::WrongKey)) => {
                        Err(Error::WrongRecoveryKey.into())
                    }
                    Err(e) => Err(e),
                }
            }
        }
    }

    /// Unlocks and opens the notes.
    pub fn open(&self, how: Unlock) -> Result<Store> {
        let key = self.key(how)?;
        Store::open(&self.db_path(), &key)
    }

    /// Switches between keychain and passphrase, or changes the passphrase. `key` comes from an
    /// unlocked session (or the recovery key, after losing the passphrase or the keychain entry).
    pub fn set_protection(&self, key: &DbKey, protection: Protection) -> Result<()> {
        // Refuse a key that doesn't open these notes: it would lock them out for good.
        crate::db::open_raw(&self.db_path(), key)?;
        let db_id = self.read_key_file()?.db_id;
        self.write_protection(&db_id, key, protection)
    }

    fn write_protection(&self, db_id: &str, key: &DbKey, protection: Protection) -> Result<()> {
        match protection {
            Protection::Keychain => {
                // Keychain first: if that fails, the old protection still works.
                self.secrets.store(db_id, key)?;
                self.write_key_file(&KeyFile {
                    format: 1,
                    db_id: db_id.into(),
                    mode: Mode::Keychain,
                    wrapped: None,
                })
            }
            Protection::Passphrase(p) => {
                if p.trim().is_empty() {
                    bail!("the passphrase is empty");
                }
                let wrapped = wrap_key(key, &p, db_id)?;
                self.write_key_file(&KeyFile {
                    format: 1,
                    db_id: db_id.into(),
                    mode: Mode::Passphrase,
                    wrapped: Some(wrapped),
                })?;
                // The key is no longer meant to be anywhere but behind the passphrase.
                self.secrets.delete(db_id)
            }
        }
    }

    fn read_key_file(&self) -> Result<KeyFile> {
        let path = self.key_path();
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let file: KeyFile = serde_json::from_slice(&bytes)
            .with_context(|| format!("reading {}", path.display()))?;
        if file.format != 1 {
            bail!(
                "{} was written by a newer version of Burreau",
                path.display()
            );
        }
        Ok(file)
    }

    fn write_key_file(&self, file: &KeyFile) -> Result<()> {
        let path = self.key_path();
        let tmp = path.with_extension("key.tmp");
        write_synced(&tmp, &serde_json::to_vec_pretty(file)?)?;
        std::fs::rename(&tmp, &path).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut f =
        std::fs::File::create(path).with_context(|| format!("writing {}", path.display()))?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

fn derive(
    passphrase: &str,
    salt: &[u8],
    (m_kib, t, p): (u32, u32, u32),
) -> Result<Zeroizing<[u8; 32]>> {
    let params = argon2::Params::new(m_kib, t, p, Some(32))
        .map_err(|e| anyhow!("argon2 parameters: {e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(passphrase.as_bytes(), salt, out.as_mut())
        .map_err(|e| anyhow!("argon2: {e}"))?;
    Ok(out)
}

fn wrap_key(key: &DbKey, passphrase: &str, db_id: &str) -> Result<Wrapped> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    rand::rng().fill_bytes(&mut salt);
    rand::rng().fill_bytes(&mut nonce);
    let kek = derive(passphrase, &salt, KDF)?;
    let cipher = XChaCha20Poly1305::new(kek.as_ref().into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: key.as_bytes(),
                aad: db_id.as_bytes(),
            },
        )
        .map_err(|_| anyhow!("encrypting the key"))?;
    Ok(Wrapped {
        kdf: "argon2id".into(),
        m_kib: KDF.0,
        t: KDF.1,
        p: KDF.2,
        salt: hex::encode(salt),
        nonce: hex::encode(nonce),
        ciphertext: hex::encode(ciphertext),
    })
}

fn unwrap_key(w: &Wrapped, passphrase: &str, db_id: &str) -> Result<DbKey> {
    if w.kdf != "argon2id" {
        bail!("unknown key derivation {:?}", w.kdf);
    }
    let salt = hex::decode(&w.salt)?;
    let nonce = hex::decode(&w.nonce)?;
    let ciphertext = hex::decode(&w.ciphertext)?;
    if nonce.len() != 24 {
        bail!("damaged key file");
    }
    let kek = derive(passphrase, &salt, (w.m_kib, w.t, w.p))?;
    let cipher = XChaCha20Poly1305::new(kek.as_ref().into());
    let mut plain = cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: db_id.as_bytes(),
            },
        )
        .map_err(|_| Error::WrongPassphrase)?;
    let key = DbKey::from_bytes(&plain);
    plain.zeroize();
    key
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::keys::MemorySecrets;

    /// Shares one in-memory keychain between vault instances, like the real one.
    #[derive(Clone, Default)]
    struct Shared(Arc<MemorySecrets>);
    impl SecretStore for Shared {
        fn store(&self, a: &str, k: &DbKey) -> Result<()> {
            self.0.store(a, k)
        }
        fn load(&self, a: &str) -> Result<Option<DbKey>> {
            self.0.load(a)
        }
        fn delete(&self, a: &str) -> Result<()> {
            self.0.delete(a)
        }
    }

    fn err_kind(e: anyhow::Error) -> String {
        e.downcast_ref::<Error>()
            .map(|e| format!("{e:?}"))
            .unwrap_or_else(|| e.to_string())
    }

    #[test]
    fn keychain_mode_life_cycle() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Shared::default();
        let vault = Vault::new(dir.path().join("notes"), secrets.clone());
        assert!(!vault.exists());
        let (mut store, key) = vault.create(Protection::Keychain).unwrap();
        store.create_note("hello").unwrap();
        drop(store);
        assert!(vault.exists());
        assert_eq!(vault.mode().unwrap(), Mode::Keychain);
        assert!(
            vault.create(Protection::Keychain).is_err(),
            "never overwrite"
        );

        // The key file holds no secret in keychain mode.
        let file = std::fs::read_to_string(dir.path().join("notes").join(KEY_FILE)).unwrap();
        assert!(!file.contains(&hex::encode(key.as_bytes())));
        assert!(!file.contains("wrapped"));

        let store = vault.open(Unlock::Keychain).unwrap();
        assert_eq!(store.count().unwrap(), 1);
        drop(store);

        // Keychain entry lost: the recovery key still opens the notes.
        let db_id: String = serde_json::from_str::<serde_json::Value>(&file).unwrap()["db_id"]
            .as_str()
            .unwrap()
            .into();
        secrets.delete(&db_id).unwrap();
        assert_eq!(
            err_kind(vault.open(Unlock::Keychain).err().unwrap()),
            "KeyMissing"
        );
        let recovered = vault
            .key(Unlock::RecoveryKey(
                &key.to_recovery_string().to_lowercase(),
            ))
            .unwrap();
        vault
            .set_protection(&recovered, Protection::Keychain)
            .unwrap();
        assert_eq!(vault.open(Unlock::Keychain).unwrap().count().unwrap(), 1);

        assert_eq!(
            err_kind(
                vault
                    .key(Unlock::RecoveryKey(&DbKey::generate().to_recovery_string()))
                    .err()
                    .unwrap()
            ),
            "WrongRecoveryKey"
        );
        assert_eq!(
            err_kind(vault.key(Unlock::RecoveryKey("1234")).err().unwrap()),
            "WrongRecoveryKey"
        );
    }

    #[test]
    fn passphrase_mode_and_switching() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Shared::default();
        let vault = Vault::new(dir.path(), secrets.clone());
        let (store, key) = vault
            .create(Protection::passphrase("correct horse"))
            .unwrap();
        drop(store);
        assert_eq!(vault.mode().unwrap(), Mode::Passphrase);
        assert!(vault.open(Unlock::Keychain).is_err());
        assert_eq!(
            err_kind(vault.open(Unlock::Passphrase("wrong")).err().unwrap()),
            "WrongPassphrase"
        );
        let k = vault.key(Unlock::Passphrase("correct horse")).unwrap();
        assert_eq!(k.as_bytes(), key.as_bytes());

        // Change the passphrase.
        vault
            .set_protection(&k, Protection::passphrase("battery staple"))
            .unwrap();
        assert!(vault.key(Unlock::Passphrase("correct horse")).is_err());
        vault.open(Unlock::Passphrase("battery staple")).unwrap();

        // To keychain and back: the keychain entry goes away again.
        vault.set_protection(&k, Protection::Keychain).unwrap();
        vault.open(Unlock::Keychain).unwrap();
        vault
            .set_protection(&k, Protection::passphrase("again"))
            .unwrap();
        assert!(secrets.0.0.lock().unwrap().is_empty());

        assert!(
            vault
                .set_protection(&k, Protection::passphrase("  "))
                .is_err()
        );
        assert!(
            vault
                .set_protection(&DbKey::generate(), Protection::Keychain)
                .is_err(),
            "wrong key refused"
        );
        vault.open(Unlock::Passphrase("again")).unwrap();
    }
}
