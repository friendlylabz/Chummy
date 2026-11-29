//! The secrets vault: every secret Chummy keeps (API keys, channel tokens,
//! the log key, the keys of paused runs and of the trusted-loops list) in
//! one encrypted file in the Chummy folder, `secrets.vault`.
//!
//! The file is JSON:
//!
//! ```text
//! { "header": { format, version, id, mode, counter, kdf, wrap_nonce, wrapped_key },
//!   "nonce": …, "data": … }
//! ```
//!
//! - `data` is XChaCha20-Poly1305 of the secrets' JSON under a random
//!   256-bit data key, with the whole header as associated data: changing
//!   anything in the header (the mode, the counter) breaks the file.
//! - `wrapped_key` is the data key, encrypted (XChaCha20-Poly1305 again)
//!   with a key-encryption key bound to the vault's id and mode:
//!   - **master key** mode: 32 random bytes kept in the OS keychain, in one
//!     item named `vault:<id>`;
//!   - **password** mode: Argon2id of the password (256 MiB, 3 passes by
//!     default), salted with `kdf.salt`. Nothing is in the keychain.
//!
//! Every save writes the previous file to `secrets.vault.bak` first, so a
//! damaged vault can be recovered. In master key mode the keychain item
//! also holds the save counter and the SHA-256 of the backup: a vault older
//! than the counter is refused (someone put an old copy back, which could
//! bring back the key of a paused run that has already resumed), and only
//! the exact backup the keychain names is accepted in its place. In
//! password mode there's nowhere outside the folder to keep a counter, so
//! an old copy can't be told from the current one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::secrets::{SecretError, SecretStore};
use crate::write_atomic;

const FORMAT: &str = "chummy.secrets";
const VERSION: u32 = 1;

/// The vault's file name in the Chummy folder.
pub const FILE_NAME: &str = "secrets.vault";

/// How a vault's data key is locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// With a master key in the OS keychain.
    MasterKey,
    /// With a key made from a password.
    Password,
}

/// Argon2id settings for password mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Memory, in KiB.
    pub m_kib: u32,
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

impl KdfParams {
    /// 256 MiB and 3 passes.
    pub const DEFAULT: Self = Self {
        m_kib: 256 * 1024,
        t: 3,
        p: 1,
    };

    /// Cheap settings, for tests only.
    #[doc(hidden)]
    pub const FOR_TESTS: Self = Self {
        m_kib: 64,
        t: 1,
        p: 1,
    };

    /// The least a vault may ask for. A vault's settings are in its header,
    /// so this stops a tampered header from making the password cheap to
    /// guess against a later copy.
    fn acceptable(&self) -> bool {
        let floor = if cfg!(test) || cfg!(debug_assertions) {
            Self::FOR_TESTS
        } else {
            Self::DEFAULT
        };
        self.m_kib >= floor.m_kib
            && self.t >= floor.t
            && self.p >= 1
            && self.m_kib <= 4 * 1024 * 1024
            && self.t <= 64
            && self.p <= 16
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kdf {
    name: String,
    #[serde(flatten)]
    params: KdfParams,
    salt: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    format: String,
    version: u32,
    /// Random, so each vault has its own keychain item.
    pub id: String,
    pub mode: Mode,
    /// Goes up by one at every save.
    pub counter: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kdf: Option<Kdf>,
    wrap_nonce: String,
    wrapped_key: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultFile {
    header: Header,
    nonce: String,
    data: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Body {
    secrets: BTreeMap<String, String>,
}

/// What the keychain keeps for a vault in master key mode.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeychainItem {
    key: String,
    counter: u64,
    /// SHA-256 (hex) of the one backup file that may be used.
    #[serde(default)]
    backup: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("There's no secrets file.")]
    Missing,
    #[error("That password doesn't open your secrets.")]
    WrongPassword,
    #[error(
        "The key that opens your secrets isn't in the keychain any more, so they can't be read."
    )]
    NoKey,
    #[error(
        "Your secrets file is older than the last one Chummy saved (an old copy was put back), so Chummy won't use it."
    )]
    RolledBack,
    #[error("Your secrets file is damaged: {0}")]
    Damaged(String),
    #[error("The keychain couldn't be used: {0}")]
    Keychain(#[from] SecretError),
    #[error("{0}")]
    Io(String),
}

/// How to open (or lock) a vault.
#[derive(Clone)]
pub enum Unlock {
    /// With its master key in this keychain.
    Keychain(Arc<dyn SecretStore>),
    /// With this password (and, for a new vault, these Argon2id settings).
    Password(Zeroizing<String>, KdfParams),
}

impl Unlock {
    pub fn mode(&self) -> Mode {
        match self {
            Unlock::Keychain(_) => Mode::MasterKey,
            Unlock::Password(..) => Mode::Password,
        }
    }
}

type Key = Zeroizing<[u8; 32]>;

fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>, VaultError> {
    let mut b = Zeroizing::new([0u8; N]);
    getrandom::fill(b.as_mut()).map_err(|e| VaultError::Io(format!("no randomness: {e}")))?;
    Ok(b)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn b64(s: &str, what: &str) -> Result<Vec<u8>, VaultError> {
    B64.decode(s.as_bytes())
        .map_err(|_| VaultError::Damaged(format!("its {what} isn't valid")))
}

fn key_from(bytes: &[u8], what: &str) -> Result<Key, VaultError> {
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| VaultError::Damaged(format!("its {what} isn't 32 bytes")))?;
    Ok(Zeroizing::new(arr))
}

fn nonce_of<'a>(bytes: &'a [u8], what: &str) -> Result<&'a XNonce, VaultError> {
    <&XNonce>::try_from(bytes).map_err(|_| VaultError::Damaged(format!("its {what} isn't valid")))
}

fn encrypt(
    key: &[u8; 32],
    nonce: &[u8; 24],
    msg: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, VaultError> {
    XChaCha20Poly1305::new_from_slice(key)
        .expect("a 32-byte key")
        .encrypt(
            <&XNonce>::try_from(&nonce[..]).expect("a 24-byte nonce"),
            Payload { msg, aad },
        )
        .map_err(|_| VaultError::Io("couldn't encrypt".into()))
}

fn decrypt(key: &[u8; 32], nonce: &XNonce, msg: &[u8], aad: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    XChaCha20Poly1305::new_from_slice(key)
        .expect("a 32-byte key")
        .decrypt(nonce, Payload { msg, aad })
        .ok()
        .map(Zeroizing::new)
}

/// What the wrapped key is bound to: this vault, in this mode.
fn wrap_aad(id: &str, mode: Mode) -> Vec<u8> {
    format!("{FORMAT}/{VERSION}/key\n{id}\n{mode:?}").into_bytes()
}

fn header_aad(h: &Header) -> Vec<u8> {
    serde_json::to_vec(h).expect("a header serializes")
}

fn item_name(id: &str) -> String {
    format!("vault:{id}")
}

fn password_key(password: &str, params: KdfParams, salt: &[u8]) -> Result<Key, VaultError> {
    let p = Params::new(params.m_kib, params.t, params.p, Some(32))
        .map_err(|e| VaultError::Damaged(format!("its password settings aren't valid ({e})")))?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, p)
        .hash_password_into(password.as_bytes(), salt, out.as_mut())
        .map_err(|e| VaultError::Io(format!("couldn't make a key from the password: {e}")))?;
    Ok(out)
}

fn read_item(keychain: &dyn SecretStore, id: &str) -> Result<KeychainItem, VaultError> {
    let text = keychain.get(&item_name(id))?.ok_or(VaultError::NoKey)?;
    let text = Zeroizing::new(text);
    serde_json::from_str(&text).map_err(|_| VaultError::NoKey)
}

fn write_item(
    keychain: &dyn SecretStore,
    id: &str,
    kek: &[u8; 32],
    counter: u64,
    backup: Option<String>,
) -> Result<(), VaultError> {
    let item = KeychainItem {
        key: B64.encode(kek),
        counter,
        backup,
    };
    let text = Zeroizing::new(serde_json::to_string(&item).expect("an item serializes"));
    keychain.set(&item_name(id), &text)?;
    Ok(())
}

/// The backup next to `path`.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

fn parse(bytes: &[u8]) -> Result<VaultFile, VaultError> {
    let f: VaultFile = serde_json::from_slice(bytes)
        .map_err(|_| VaultError::Damaged("it isn't a secrets file".into()))?;
    if f.header.format != FORMAT {
        return Err(VaultError::Damaged("it isn't a secrets file".into()));
    }
    if f.header.version != VERSION {
        return Err(VaultError::Damaged(format!(
            "it's version {}, which this version of Chummy can't read",
            f.header.version
        )));
    }
    if (f.header.mode == Mode::Password) != f.header.kdf.is_some() {
        return Err(VaultError::Damaged("its header doesn't add up".into()));
    }
    Ok(f)
}

/// The header of the vault at `path` (or of its backup, if the vault
/// itself doesn't read), without opening it: what Chummy needs to know at
/// startup to tell how it's locked.
pub fn peek(path: &Path) -> Option<Header> {
    [path.to_path_buf(), backup_path(path)]
        .iter()
        .find_map(|p| std::fs::read(p).ok().and_then(|b| parse(&b).ok()))
        .map(|f| f.header)
}

/// An open vault: its secrets, in memory, and how to save them.
pub struct Vault {
    path: PathBuf,
    header: Header,
    data_key: Key,
    /// The master key, in master key mode (to update the keychain item).
    kek: Option<Key>,
    keychain: Option<Arc<dyn SecretStore>>,
    /// The highest counter seen: the next save goes above it.
    floor: u64,
    secrets: BTreeMap<String, Zeroizing<String>>,
    /// Set when the vault had to be opened from its backup.
    pub recovered: bool,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault")
            .field("path", &self.path)
            .field("mode", &self.header.mode)
            .field("secrets", &self.secrets.len())
            .finish()
    }
}

impl Vault {
    /// Makes a new vault at `path` holding `secrets`, replacing any file
    /// there (and removing its backup, which belongs to the old vault).
    /// In master key mode a new master key is saved in the keychain.
    pub fn create(
        path: &Path,
        unlock: &Unlock,
        secrets: BTreeMap<String, Zeroizing<String>>,
    ) -> Result<Self, VaultError> {
        let id = hex(random::<16>()?.as_ref());
        let mode = unlock.mode();
        let data_key: Key = random::<32>()?;
        let (kek, kdf): (Key, Option<Kdf>) = match unlock {
            Unlock::Keychain(_) => (random::<32>()?, None),
            Unlock::Password(pw, params) => {
                let salt = random::<16>()?;
                (
                    password_key(pw, *params, salt.as_ref())?,
                    Some(Kdf {
                        name: "argon2id".into(),
                        params: *params,
                        salt: B64.encode(salt.as_ref()),
                    }),
                )
            }
        };
        let wrap_nonce = random::<24>()?;
        let wrapped = encrypt(&kek, &wrap_nonce, data_key.as_ref(), &wrap_aad(&id, mode))?;
        let header = Header {
            format: FORMAT.into(),
            version: VERSION,
            id: id.clone(),
            mode,
            counter: 0,
            kdf,
            wrap_nonce: B64.encode(wrap_nonce.as_ref()),
            wrapped_key: B64.encode(&wrapped),
        };
        let keychain = match unlock {
            Unlock::Keychain(k) => {
                write_item(k.as_ref(), &id, &kek, 0, None)?;
                Some(k.clone())
            }
            Unlock::Password(..) => None,
        };
        let vault = Vault {
            path: path.to_path_buf(),
            header,
            data_key,
            kek: keychain.is_some().then_some(kek),
            keychain,
            floor: 0,
            secrets,
            recovered: false,
        };
        let written = vault.encode().and_then(|bytes| {
            write_atomic(path, &bytes, false).map_err(|e| VaultError::Io(e.to_string()))
        });
        if let Err(e) = written {
            vault.forget_key();
            return Err(e);
        }
        let _ = std::fs::remove_file(backup_path(path));
        Ok(vault)
    }

    /// Opens the vault at `path`, or its backup if the vault itself can't
    /// be used (see the module's notes on which backups are accepted).
    pub fn open(path: &Path, unlock: &Unlock) -> Result<Self, VaultError> {
        let main = std::fs::read(path);
        let bak_path = backup_path(path);
        let bak = std::fs::read(&bak_path).ok();
        if main.is_err() && bak.is_none() {
            return Err(VaultError::Missing);
        }
        let main_err = match main.as_deref().map_err(|e| e.kind()) {
            Ok(bytes) => match Self::open_bytes(path, bytes, unlock, None) {
                Ok(v) => return Ok(v),
                // The backup is no use with the wrong password, and nothing
                // is wrong with the file.
                Err(VaultError::WrongPassword) => return Err(VaultError::WrongPassword),
                Err(e) => e,
            },
            Err(std::io::ErrorKind::NotFound) => VaultError::Missing,
            Err(_) => VaultError::Io("the secrets file couldn't be read".into()),
        };
        let Some(bak) = bak else { return Err(main_err) };
        match Self::open_bytes(path, &bak, unlock, Some(&bak)) {
            Ok(mut v) => {
                v.recovered = true;
                // Put a good vault back in place, leaving the backup as it is.
                v.write(false)?;
                Ok(v)
            }
            // Report what was wrong with the vault itself.
            Err(_) => Err(main_err),
        }
    }

    /// Opens a vault from `bytes`. `backup` is set when these are the
    /// backup's bytes (checked against the keychain in master key mode).
    fn open_bytes(
        path: &Path,
        bytes: &[u8],
        unlock: &Unlock,
        backup: Option<&[u8]>,
    ) -> Result<Self, VaultError> {
        let f = parse(bytes)?;
        let h = f.header;
        if h.mode != unlock.mode() {
            return Err(VaultError::Damaged("it's locked another way".into()));
        }
        let (kek, floor, keychain) = match unlock {
            Unlock::Keychain(k) => {
                let item = read_item(k.as_ref(), &h.id)?;
                let kek = key_from(&b64(&item.key, "key")?, "key")?;
                match backup {
                    None if h.counter < item.counter => return Err(VaultError::RolledBack),
                    Some(b) if item.backup.as_deref() != Some(sha256(b).as_str()) => {
                        return Err(VaultError::Damaged(
                            "its backup isn't the one Chummy made".into(),
                        ));
                    }
                    _ => {}
                }
                (kek, item.counter, Some(k.clone()))
            }
            Unlock::Password(pw, _) => {
                let kdf = h.kdf.as_ref().expect("checked in parse");
                if kdf.name != "argon2id" || !kdf.params.acceptable() {
                    return Err(VaultError::Damaged(
                        "its password settings aren't valid".into(),
                    ));
                }
                let salt = b64(&kdf.salt, "salt")?;
                (password_key(pw, kdf.params, &salt)?, 0, None)
            }
        };
        let wrapped = b64(&h.wrapped_key, "key")?;
        let wrap_nonce = b64(&h.wrap_nonce, "key")?;
        let Some(data_key) = decrypt(
            &kek,
            nonce_of(&wrap_nonce, "key")?,
            &wrapped,
            &wrap_aad(&h.id, h.mode),
        ) else {
            return Err(match h.mode {
                Mode::Password => VaultError::WrongPassword,
                Mode::MasterKey => VaultError::NoKey,
            });
        };
        let data_key = key_from(&data_key, "key")?;
        let nonce = b64(&f.nonce, "nonce")?;
        let data = b64(&f.data, "contents")?;
        let plain = decrypt(
            &data_key,
            nonce_of(&nonce, "nonce")?,
            &data,
            &header_aad(&h),
        )
        .ok_or_else(|| VaultError::Damaged("it doesn't match its check".into()))?;
        let body: Body = serde_json::from_slice(&plain)
            .map_err(|_| VaultError::Damaged("its contents aren't valid".into()))?;
        let secrets = body
            .secrets
            .into_iter()
            .map(|(k, v)| (k, Zeroizing::new(v)))
            .collect();
        let vault = Vault {
            path: path.to_path_buf(),
            floor: floor.max(h.counter),
            header: h,
            data_key,
            kek: keychain.is_some().then_some(kek),
            keychain,
            secrets,
            recovered: false,
        };
        // Saved, but the keychain wasn't updated (Chummy stopped between
        // the two): catch the keychain up. The backup isn't vouched for.
        if backup.is_none() && vault.header.counter > floor {
            vault.update_item(None)?;
        }
        Ok(vault)
    }

    fn encode(&self) -> Result<Vec<u8>, VaultError> {
        let body = Body {
            secrets: self
                .secrets
                .iter()
                .map(|(k, v)| (k.clone(), v.to_string()))
                .collect(),
        };
        let plain = Zeroizing::new(serde_json::to_vec(&body).expect("a body serializes"));
        let nonce = random::<24>()?;
        let data = encrypt(&self.data_key, &nonce, &plain, &header_aad(&self.header))?;
        let file = VaultFile {
            header: self.header.clone(),
            nonce: B64.encode(nonce.as_ref()),
            data: B64.encode(&data),
        };
        Ok((serde_json::to_string_pretty(&file).expect("a vault serializes") + "\n").into_bytes())
    }

    fn update_item(&self, backup: Option<String>) -> Result<(), VaultError> {
        if let (Some(k), Some(kek)) = (&self.keychain, &self.kek) {
            write_item(
                k.as_ref(),
                &self.header.id,
                kek,
                self.header.counter,
                backup,
            )?;
        }
        Ok(())
    }

    /// Saves the vault with the next counter. With `backup`, the file there
    /// now becomes the backup first.
    fn write(&mut self, backup: bool) -> Result<(), VaultError> {
        let io = |e: crate::StoreError| VaultError::Io(e.to_string());
        let mut header = self.header.clone();
        header.counter = self.floor + 1;
        let old = std::mem::replace(&mut self.header, header);
        let result = (|| {
            let bytes = self.encode()?;
            let bak_path = backup_path(&self.path);
            let digest = if backup {
                match std::fs::read(&self.path) {
                    Ok(current) => {
                        write_atomic(&bak_path, &current, false).map_err(io)?;
                        Some(sha256(&current))
                    }
                    Err(_) => None,
                }
            } else {
                // The backup stays; it's still the one the keychain names.
                self.keychain
                    .as_ref()
                    .and_then(|k| read_item(k.as_ref(), &self.header.id).ok())
                    .and_then(|i| i.backup)
            };
            write_atomic(&self.path, &bytes, false).map_err(io)?;
            self.update_item(digest)
        })();
        match result {
            Ok(()) => {
                self.floor = self.header.counter;
                Ok(())
            }
            Err(e) => {
                self.header = old;
                Err(e)
            }
        }
    }

    pub fn mode(&self) -> Mode {
        self.header.mode
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.secrets.get(name).map(|v| v.to_string())
    }

    /// Every secret, by name.
    pub fn all(&self) -> BTreeMap<String, Zeroizing<String>> {
        self.secrets.clone()
    }

    pub fn len(&self) -> usize {
        self.secrets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    /// Sets a secret and saves the vault. Nothing changes if saving fails.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), VaultError> {
        if self.secrets.get(name).is_some_and(|v| v.as_str() == value) {
            return Ok(());
        }
        let old = self
            .secrets
            .insert(name.to_string(), Zeroizing::new(value.to_string()));
        self.write(true).inspect_err(|_| {
            match old {
                Some(v) => self.secrets.insert(name.to_string(), v),
                None => self.secrets.remove(name),
            };
        })
    }

    /// Deletes a secret and saves the vault.
    pub fn delete(&mut self, name: &str) -> Result<(), VaultError> {
        let Some(old) = self.secrets.remove(name) else {
            return Ok(());
        };
        self.write(true).inspect_err(|_| {
            self.secrets.insert(name.to_string(), old);
        })
    }

    /// Moves a vault that was made somewhere else into `path` (after it was
    /// checked there): the file is renamed and its backup goes.
    pub fn move_to(&mut self, path: &Path) -> Result<(), VaultError> {
        std::fs::rename(&self.path, path).map_err(|e| VaultError::Io(e.to_string()))?;
        let _ = std::fs::remove_file(backup_path(path));
        self.path = path.to_path_buf();
        Ok(())
    }

    /// Checks the file on disk holds exactly what's in memory.
    pub fn verify(&self) -> Result<(), VaultError> {
        let bytes = std::fs::read(&self.path).map_err(|e| VaultError::Io(e.to_string()))?;
        let f = parse(&bytes)?;
        if f.header != self.header {
            return Err(VaultError::Damaged("it didn't save as written".into()));
        }
        let plain = decrypt(
            &self.data_key,
            nonce_of(&b64(&f.nonce, "nonce")?, "nonce")?,
            &b64(&f.data, "contents")?,
            &header_aad(&f.header),
        )
        .ok_or_else(|| VaultError::Damaged("it didn't save as written".into()))?;
        let body: Body = serde_json::from_slice(&plain)
            .map_err(|_| VaultError::Damaged("it didn't save as written".into()))?;
        let same = body.secrets.len() == self.secrets.len()
            && body
                .secrets
                .iter()
                .all(|(k, v)| self.secrets.get(k).is_some_and(|m| m.as_str() == v));
        if same {
            Ok(())
        } else {
            Err(VaultError::Damaged("it didn't save as written".into()))
        }
    }

    /// Removes this vault's master key from the keychain (when the vault is
    /// replaced). Without it the vault and its backup can't be opened.
    pub fn forget_key(&self) {
        if let Some(k) = &self.keychain {
            let _ = k.delete(&item_name(&self.header.id));
        }
    }

    /// Removes the vault: its file, its backup and its master key.
    pub fn remove(self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(backup_path(&self.path));
        self.forget_key();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;

    fn kc() -> Arc<dyn SecretStore> {
        Arc::new(MemorySecrets::default())
    }

    fn pw(p: &str) -> Unlock {
        Unlock::Password(Zeroizing::new(p.into()), KdfParams::FOR_TESTS)
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, Zeroizing<String>> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), Zeroizing::new(v.to_string())))
            .collect()
    }

    #[test]
    fn a_master_key_vault_opens_with_its_keychain_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let keychain = kc();
        let unlock = Unlock::Keychain(keychain.clone());
        let mut v = Vault::create(&path, &unlock, map(&[("a", "one")])).unwrap();
        v.set("b", "two").unwrap();
        v.delete("a").unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("two"),
            "the file holds no secret in the clear"
        );
        let v = Vault::open(&path, &unlock).unwrap();
        assert_eq!(v.get("b").as_deref(), Some("two"));
        assert_eq!(v.get("a"), None);
        assert!(!v.recovered);

        // One keychain item, and another keychain can't open it.
        assert!(matches!(
            Vault::open(&path, &Unlock::Keychain(kc())),
            Err(VaultError::NoKey)
        ));
    }

    #[test]
    fn an_old_copy_put_back_is_refused_but_the_signed_backup_is_used() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let unlock = Unlock::Keychain(kc());
        let mut v = Vault::create(&path, &unlock, BTreeMap::new()).unwrap();
        v.set("paused-run:a:c", "k1").unwrap();
        let older = std::fs::read(&path).unwrap();
        v.set("x", "1").unwrap();
        v.delete("paused-run:a:c").unwrap();

        // Someone puts the copy from two saves ago back. It's refused; the
        // backup the keychain vouches for (one save behind) is used instead.
        std::fs::write(&path, &older).unwrap();
        let v = Vault::open(&path, &unlock).unwrap();
        assert!(v.recovered);
        assert_eq!(v.get("x").as_deref(), Some("1"));

        // With the old copy as the backup too, there's nothing to use.
        std::fs::write(&path, &older).unwrap();
        std::fs::write(backup_path(&path), &older).unwrap();
        assert!(matches!(
            Vault::open(&path, &unlock),
            Err(VaultError::RolledBack)
        ));
    }

    #[test]
    fn a_damaged_vault_is_recovered_from_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let unlock = Unlock::Keychain(kc());
        let mut v = Vault::create(&path, &unlock, BTreeMap::new()).unwrap();
        v.set("a", "1").unwrap();
        v.set("b", "2").unwrap();
        std::fs::write(&path, b"{ not a vault").unwrap();

        let mut v = Vault::open(&path, &unlock).unwrap();
        assert!(v.recovered);
        // One save behind: what was there before the last save.
        assert_eq!(v.get("a").as_deref(), Some("1"));
        assert_eq!(v.get("b"), None);
        // The vault is good again, and later saves carry on.
        v.set("c", "3").unwrap();
        let v = Vault::open(&path, &unlock).unwrap();
        assert!(!v.recovered);
        assert_eq!(v.get("c").as_deref(), Some("3"));
    }

    #[test]
    fn a_save_cut_short_before_the_keychain_caught_up_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let keychain = kc();
        let unlock = Unlock::Keychain(keychain.clone());
        let mut v = Vault::create(&path, &unlock, BTreeMap::new()).unwrap();
        v.set("a", "1").unwrap();
        let id = v.header.id.clone();
        let item = keychain.get(&item_name(&id)).unwrap().unwrap();
        v.set("b", "2").unwrap();
        // As if Chummy stopped between writing the file and the keychain.
        keychain.set(&item_name(&id), &item).unwrap();
        let mut v = Vault::open(&path, &unlock).unwrap();
        assert_eq!(v.get("b").as_deref(), Some("2"));
        v.set("c", "3").unwrap();
        assert!(Vault::open(&path, &unlock).is_ok());
    }

    #[test]
    fn a_password_vault_needs_its_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut v = Vault::create(&path, &pw("correct horse battery"), BTreeMap::new()).unwrap();
        v.set("provider:x", "sk").unwrap();
        assert!(matches!(
            Vault::open(&path, &pw("wrong horse battery")),
            Err(VaultError::WrongPassword)
        ));
        let v = Vault::open(&path, &pw("correct horse battery")).unwrap();
        assert_eq!(v.get("provider:x").as_deref(), Some("sk"));
        assert_eq!(peek(&path).unwrap().mode, Mode::Password);
        // Not openable as a master key vault either.
        assert!(Vault::open(&path, &Unlock::Keychain(kc())).is_err());
    }

    #[test]
    fn a_changed_header_breaks_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let unlock = Unlock::Keychain(kc());
        let mut v = Vault::create(&path, &unlock, BTreeMap::new()).unwrap();
        v.set("a", "1").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Claim a later save, to get past the counter.
        let bumped = text.replace("\"counter\": 1", "\"counter\": 9");
        assert_ne!(bumped, text);
        std::fs::write(&path, bumped).unwrap();
        let _ = std::fs::remove_file(backup_path(&path));
        assert!(matches!(
            Vault::open(&path, &unlock),
            Err(VaultError::Damaged(_))
        ));
    }

    #[test]
    fn replacing_a_vault_drops_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut v = Vault::create(&path, &pw("first password here"), BTreeMap::new()).unwrap();
        v.set("a", "1").unwrap();
        assert!(backup_path(&path).exists());
        let _ = Vault::create(&path, &pw("second password here"), v.all()).unwrap();
        assert!(
            !backup_path(&path).exists(),
            "the old password must open nothing"
        );
        assert!(Vault::open(&path, &pw("first password here")).is_err());
    }
}
