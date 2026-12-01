//! Where Chummy's secrets are kept, and moving them from one place to
//! another (Security and Privacy → Secrets).
//!
//! [`Secrets`] is the [`SecretStore`] the app uses. It keeps them in one
//! of three ways ([`Access`]):
//!
//! - **All keys in keychain**: each secret is its own item in the OS
//!   keychain, as Chummy always did;
//! - **Master key in keychain** (the default for a new Chummy folder): one
//!   encrypted file in the Chummy folder, opened with one master key in the
//!   keychain (see [`crate::vault`]);
//! - **None (Password)**: the same file, opened with a password. Chummy
//!   starts locked and nothing can read a secret until it's unlocked.
//!
//! The vault's own header says how it's locked, and wins over what the
//! settings say: editing the settings can't make Chummy skip the password.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::secrets::{SecretError, SecretStore};
use crate::vault::{self, KdfParams, Mode, Unlock, Vault, VaultError};

/// How secrets are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Each secret is its own keychain item.
    AllKeys,
    /// An encrypted file, with its master key in the keychain.
    #[default]
    MasterKey,
    /// An encrypted file, locked with a password.
    Password,
}

impl Access {
    fn of(mode: Mode) -> Self {
        match mode {
            Mode::MasterKey => Access::MasterKey,
            Mode::Password => Access::Password,
        }
    }
}

/// What the Secrets section shows.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub access: Access,
    /// Waiting for the password.
    pub locked: bool,
    /// Why the secrets can't be used, if they can't.
    pub problem: Option<String>,
    /// The vault was damaged or replaced and its backup was used.
    pub recovered: bool,
    /// How many secrets there are, when that's known (not for All keys in
    /// keychain, which has no list).
    pub count: Option<usize>,
}

enum Backend {
    Keychain,
    Vault(Box<Vault>),
    Locked,
    Broken(Access, String),
}

pub struct Secrets {
    keychain: Arc<dyn SecretStore>,
    path: PathBuf,
    kdf: KdfParams,
    backend: Mutex<Backend>,
    /// With All keys in keychain: which secrets are there, as last read or
    /// written by Chummy, so asking whether one is set (every settings view
    /// does, for each model connection) doesn't go to the keychain each
    /// time. Chummy is the only one that writes these items.
    present: Mutex<HashMap<String, bool>>,
}

fn locked_error() -> SecretError {
    SecretError::Locked
}

fn vault_error(e: VaultError) -> SecretError {
    match e {
        VaultError::Keychain(e) => e,
        e => SecretError::Other(e.to_string()),
    }
}

impl Secrets {
    /// Opens the secrets kept in the Chummy folder at `root` (the vault, if
    /// there is one) or in `keychain`. `wanted` is what the settings say,
    /// used only when there's no vault. A new folder gets an empty vault.
    pub fn open(keychain: Arc<dyn SecretStore>, root: &Path, wanted: Access) -> Self {
        Self::open_with(keychain, root, wanted, KdfParams::DEFAULT)
    }

    /// [`Secrets::open`] with other Argon2id settings for new password
    /// vaults (tests use cheap ones).
    pub fn open_with(
        keychain: Arc<dyn SecretStore>,
        root: &Path,
        wanted: Access,
        kdf: KdfParams,
    ) -> Self {
        let path = root.join(vault::FILE_NAME);
        let backend = match vault::peek(&path).map(|h| h.mode) {
            Some(Mode::Password) => Backend::Locked,
            Some(Mode::MasterKey) => match Vault::open(&path, &Unlock::Keychain(keychain.clone())) {
                Ok(v) => Backend::Vault(Box::new(v)),
                Err(e) => Backend::Broken(Access::MasterKey, e.to_string()),
            },
            None => match wanted {
                Access::AllKeys => Backend::Keychain,
                Access::MasterKey => {
                    match Vault::create(&path, &Unlock::Keychain(keychain.clone()), BTreeMap::new()) {
                        Ok(v) => Backend::Vault(Box::new(v)),
                        Err(e) => Backend::Broken(Access::MasterKey, e.to_string()),
                    }
                }
                Access::Password => Backend::Broken(
                    Access::Password,
                    "Your secrets file is missing, so your API keys and tokens are gone. Choose how to keep them and save to start again.".into(),
                ),
            },
        };
        Self {
            keychain,
            path,
            kdf,
            backend: Mutex::new(backend),
            present: Mutex::new(HashMap::new()),
        }
    }

    fn present(&self) -> std::sync::MutexGuard<'_, HashMap<String, bool>> {
        self.present.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `key` is set. With All keys in keychain, the keychain is asked
    /// only the first time (see `present`); a secret that can't be read
    /// counts as not set.
    pub fn has(&self, key: &str) -> bool {
        match &*self.lock() {
            Backend::Keychain => {
                if let Some(&known) = self.present().get(key) {
                    return known;
                }
                match self.keychain.get(key) {
                    Ok(v) => {
                        self.present().insert(key.to_string(), v.is_some());
                        v.is_some()
                    }
                    Err(_) => false,
                }
            }
            Backend::Vault(v) => v.get(key).is_some(),
            Backend::Locked | Backend::Broken(..) => false,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Backend> {
        self.backend.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Status {
        match &*self.lock() {
            Backend::Keychain => Status {
                access: Access::AllKeys,
                locked: false,
                problem: None,
                recovered: false,
                count: None,
            },
            Backend::Vault(v) => Status {
                access: Access::of(v.mode()),
                locked: false,
                problem: None,
                recovered: v.recovered,
                count: Some(v.len()),
            },
            Backend::Locked => Status {
                access: Access::Password,
                locked: true,
                problem: None,
                recovered: false,
                count: None,
            },
            Backend::Broken(a, why) => Status {
                access: *a,
                locked: false,
                problem: Some(why.clone()),
                recovered: false,
                count: None,
            },
        }
    }

    pub fn access(&self) -> Access {
        self.status().access
    }

    /// Waiting for the password.
    pub fn locked(&self) -> bool {
        matches!(*self.lock(), Backend::Locked)
    }

    /// Opens a password vault. Slow on purpose (Argon2id): call it off the
    /// main thread.
    pub fn unlock(&self, password: &str) -> Result<(), String> {
        if !self.locked() {
            return Ok(());
        }
        let unlock = Unlock::Password(Zeroizing::new(password.to_string()), self.kdf);
        let v = Vault::open(&self.path, &unlock).map_err(|e| e.to_string())?;
        let mut b = self.lock();
        if matches!(*b, Backend::Locked) {
            *b = Backend::Vault(Box::new(v));
        }
        Ok(())
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        match &*self.lock() {
            Backend::Keychain => {
                let v = self.keychain.get(key)?;
                self.present().insert(key.to_string(), v.is_some());
                Ok(v)
            }
            Backend::Vault(v) => Ok(v.get(key)),
            Backend::Locked => Err(locked_error()),
            Backend::Broken(_, why) => Err(SecretError::Unavailable(why.clone())),
        }
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        match &mut *self.lock() {
            Backend::Keychain => {
                // Unknown until the keychain says, if writing fails.
                self.present().remove(key);
                self.keychain.set(key, value)?;
                self.present().insert(key.to_string(), true);
                Ok(())
            }
            Backend::Vault(v) => v.set(key, value).map_err(vault_error),
            Backend::Locked => Err(locked_error()),
            Backend::Broken(_, why) => Err(SecretError::Unavailable(why.clone())),
        }
    }

    pub fn delete(&self, key: &str) -> Result<(), SecretError> {
        match &mut *self.lock() {
            Backend::Keychain => {
                self.present().remove(key);
                self.keychain.delete(key)?;
                self.present().insert(key.to_string(), false);
                Ok(())
            }
            Backend::Vault(v) => v.delete(key).map_err(vault_error),
            Backend::Locked => Err(locked_error()),
            Backend::Broken(_, why) => Err(SecretError::Unavailable(why.clone())),
        }
    }

    /// Moves every secret to `to` (with `password` for password mode; a new
    /// password in password mode changes it), then removes them from where
    /// they were. `names` are the secrets Chummy knows of, which is how the
    /// ones in the keychain are found (the keychain can't list them).
    ///
    /// In order: the new store is written and read back, then used, and
    /// only then is the old one emptied. If anything before that fails,
    /// nothing has changed. Returns how many secrets were moved.
    pub fn switch(
        &self,
        to: Access,
        password: Option<&str>,
        names: &[String],
    ) -> Result<usize, String> {
        let mut b = self.lock();
        let from = match &*b {
            Backend::Keychain => Access::AllKeys,
            Backend::Vault(v) => Access::of(v.mode()),
            Backend::Locked => return Err("Unlock Chummy first.".into()),
            Backend::Broken(a, _) => *a,
        };
        if from == to && to != Access::Password && !matches!(*b, Backend::Broken(..)) {
            return Ok(0);
        }
        if to == Access::Password && password.is_none_or(str::is_empty) {
            return Err("Enter a password.".into());
        }

        // What there is to move.
        let values: BTreeMap<String, Zeroizing<String>> = match &*b {
            Backend::Keychain => {
                let mut m = BTreeMap::new();
                for n in names {
                    match self.keychain.get(n) {
                        Ok(Some(v)) => {
                            m.insert(n.clone(), Zeroizing::new(v));
                        }
                        Ok(None) => {}
                        Err(e) => return Err(format!("Your keychain couldn't be read: {e}")),
                    }
                }
                m
            }
            Backend::Vault(v) => v.all(),
            // Nothing can be read; start afresh, keeping what's there aside.
            Backend::Broken(..) => BTreeMap::new(),
            Backend::Locked => unreachable!(),
        };
        let count = values.len();

        // Write the new store and check it.
        let next = match to {
            Access::AllKeys => {
                for (k, v) in &values {
                    if let Err(e) = self.keychain.set(k, v) {
                        for k in values.keys() {
                            let _ = self.keychain.delete(k);
                        }
                        return Err(format!("Your keychain couldn't be written: {e}"));
                    }
                }
                let readback = values
                    .iter()
                    .all(|(k, v)| matches!(self.keychain.get(k), Ok(Some(r)) if r == v.as_str()));
                if !readback {
                    for k in values.keys() {
                        let _ = self.keychain.delete(k);
                    }
                    return Err("Your keychain didn't keep what was saved in it.".into());
                }
                Backend::Keychain
            }
            Access::MasterKey | Access::Password => {
                let unlock = match to {
                    Access::MasterKey => Unlock::Keychain(self.keychain.clone()),
                    _ => Unlock::Password(
                        Zeroizing::new(password.unwrap_or_default().to_string()),
                        self.kdf,
                    ),
                };
                let new_path = self.path.with_extension("vault.new");
                let mut v = Vault::create(&new_path, &unlock, values.clone())
                    .map_err(|e| format!("Your secrets couldn't be saved: {e}"))?;
                if let Err(e) = v.verify() {
                    v.remove();
                    return Err(format!("Your secrets couldn't be saved: {e}"));
                }
                if matches!(*b, Backend::Broken(..)) {
                    // Keep the unreadable vault, in case it can be rescued.
                    let _ = std::fs::rename(&self.path, self.path.with_extension("vault.old"));
                    let bak = vault::backup_path(&self.path);
                    let _ = std::fs::rename(&bak, self.path.with_extension("vault.bak.old"));
                }
                // The vault and its backup are replaced in one go.
                if let Err(e) = v.move_to(&self.path) {
                    v.remove();
                    return Err(format!("Your secrets couldn't be saved: {e}"));
                }
                Backend::Vault(Box::new(v))
            }
        };

        // Use the new store, then empty the old one.
        self.present().clear();
        let old = std::mem::replace(&mut *b, next);
        match old {
            Backend::Keychain => {
                for k in values.keys() {
                    let _ = self.keychain.delete(k);
                }
            }
            Backend::Vault(v) => {
                if to == Access::AllKeys {
                    v.remove();
                } else {
                    // The file was replaced; only its master key is left.
                    v.forget_key();
                }
            }
            Backend::Broken(..) | Backend::Locked => {}
        }
        Ok(count)
    }
}

impl SecretStore for Secrets {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        Secrets::get(self, key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        Secrets::set(self, key, value)
    }
    fn delete(&self, key: &str) -> Result<(), SecretError> {
        Secrets::delete(self, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;

    struct Setup {
        dir: tempfile::TempDir,
        keychain: Arc<MemorySecrets>,
    }

    fn setup() -> Setup {
        Setup {
            dir: tempfile::tempdir().unwrap(),
            keychain: Arc::new(MemorySecrets::default()),
        }
    }

    impl Setup {
        fn open(&self, wanted: Access) -> Secrets {
            Secrets::open_with(
                self.keychain.clone(),
                self.dir.path(),
                wanted,
                KdfParams::FOR_TESTS,
            )
        }
        fn vault(&self) -> PathBuf {
            self.dir.path().join(vault::FILE_NAME)
        }
    }

    fn names() -> Vec<String> {
        ["provider:a", "log-key", "paused-run:x:y", "huggingface"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn a_new_folder_gets_a_vault_and_the_keychain_only_its_master_key() {
        let s = setup();
        let secrets = s.open(Access::MasterKey);
        secrets.set("provider:a", "sk-1").unwrap();
        secrets.set("log-key", "lk").unwrap();
        assert!(s.vault().exists());
        assert_eq!(s.keychain.get("provider:a").unwrap(), None);
        // Opened again, from the file.
        let again = s.open(Access::AllKeys);
        assert_eq!(again.access(), Access::MasterKey, "the vault's header wins");
        assert_eq!(again.get("provider:a").unwrap().as_deref(), Some("sk-1"));
    }

    #[test]
    fn all_keys_moves_to_a_vault_and_back_without_losing_any() {
        let s = setup();
        let secrets = s.open(Access::AllKeys);
        secrets.set("provider:a", "sk-1").unwrap();
        secrets.set("paused-run:x:y", "pk").unwrap();
        assert!(!s.vault().exists());

        assert_eq!(
            secrets.switch(Access::MasterKey, None, &names()).unwrap(),
            2
        );
        assert_eq!(secrets.access(), Access::MasterKey);
        assert_eq!(
            s.keychain.get("provider:a").unwrap(),
            None,
            "removed from the keychain"
        );
        assert_eq!(
            secrets.get("paused-run:x:y").unwrap().as_deref(),
            Some("pk")
        );

        assert_eq!(secrets.switch(Access::AllKeys, None, &[]).unwrap(), 2);
        assert!(!s.vault().exists() && !vault::backup_path(&s.vault()).exists());
        assert_eq!(
            s.keychain.get("provider:a").unwrap().as_deref(),
            Some("sk-1")
        );
        // Only the two secrets are left in the keychain: no master key.
        assert_eq!(
            s.keychain.get("paused-run:x:y").unwrap().as_deref(),
            Some("pk")
        );
        let reopened = s.open(Access::AllKeys);
        assert_eq!(reopened.get("provider:a").unwrap().as_deref(), Some("sk-1"));
    }

    #[test]
    fn a_password_vault_starts_locked_and_nothing_reads_until_unlocked() {
        let s = setup();
        let secrets = s.open(Access::MasterKey);
        secrets.set("provider:a", "sk-1").unwrap();
        secrets
            .switch(Access::Password, Some("a long enough password"), &[])
            .unwrap();
        assert_eq!(secrets.get("provider:a").unwrap().as_deref(), Some("sk-1"));

        let later = s.open(Access::MasterKey);
        assert!(later.locked());
        assert!(matches!(later.get("provider:a"), Err(SecretError::Locked)));
        assert!(later.unlock("not the password").is_err());
        assert!(later.locked());
        later.unlock("a long enough password").unwrap();
        assert_eq!(later.get("provider:a").unwrap().as_deref(), Some("sk-1"));
    }

    #[test]
    fn changing_the_password_leaves_nothing_the_old_one_opens() {
        let s = setup();
        let secrets = s.open(Access::MasterKey);
        secrets.set("a", "1").unwrap();
        secrets
            .switch(Access::Password, Some("first password ok"), &[])
            .unwrap();
        secrets.set("b", "2").unwrap();
        secrets
            .switch(Access::Password, Some("second password ok"), &[])
            .unwrap();
        assert!(!vault::backup_path(&s.vault()).exists());
        let later = s.open(Access::Password);
        assert!(later.unlock("first password ok").is_err());
        later.unlock("second password ok").unwrap();
        assert_eq!(later.get("b").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn leaving_master_key_mode_removes_the_master_key() {
        let s = setup();
        let secrets = s.open(Access::MasterKey);
        secrets.set("a", "1").unwrap();
        secrets
            .switch(Access::Password, Some("some password here"), &[])
            .unwrap();
        // The keychain is empty: no master key, no secrets.
        assert!(s.keychain.is_empty());
    }

    #[test]
    fn a_failed_move_changes_nothing() {
        struct Failing;
        impl SecretStore for Failing {
            fn get(&self, _: &str) -> Result<Option<String>, SecretError> {
                Ok(None)
            }
            fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
                Err(SecretError::Unavailable("no keychain here".into()))
            }
            fn delete(&self, _: &str) -> Result<(), SecretError> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        // A password vault, with a keychain that can't be written.
        let s = Secrets::open_with(
            Arc::new(Failing),
            dir.path(),
            Access::AllKeys,
            KdfParams::FOR_TESTS,
        );
        assert!(matches!(s.set("a", "1"), Err(SecretError::Unavailable(_))));
        let dir2 = tempfile::tempdir().unwrap();
        let p = Secrets::open_with(
            Arc::new(Failing),
            dir2.path(),
            Access::MasterKey,
            KdfParams::FOR_TESTS,
        );
        assert!(
            p.status().problem.is_some(),
            "no keychain, so no master key"
        );
        // Starting again with a password works without the keychain.
        p.switch(Access::Password, Some("password for this"), &[])
            .unwrap();
        p.set("a", "1").unwrap();
        // And moving to the keychain fails without losing anything.
        assert!(p.switch(Access::AllKeys, None, &[]).is_err());
        assert_eq!(p.access(), Access::Password);
        assert_eq!(p.get("a").unwrap().as_deref(), Some("1"));
        assert!(dir2.path().join(vault::FILE_NAME).exists());
    }

    #[test]
    fn whether_a_key_is_set_asks_the_keychain_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        #[derive(Default)]
        struct Counting(MemorySecrets, AtomicUsize);
        impl SecretStore for Counting {
            fn get(&self, k: &str) -> Result<Option<String>, SecretError> {
                self.1.fetch_add(1, Ordering::SeqCst);
                self.0.get(k)
            }
            fn set(&self, k: &str, v: &str) -> Result<(), SecretError> {
                self.0.set(k, v)
            }
            fn delete(&self, k: &str) -> Result<(), SecretError> {
                self.0.delete(k)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let keychain = Arc::new(Counting::default());
        keychain.0.set("old", "1").unwrap();
        let s = Secrets::open_with(
            keychain.clone(),
            dir.path(),
            Access::AllKeys,
            KdfParams::FOR_TESTS,
        );
        let reads = || keychain.1.load(Ordering::SeqCst);
        assert!(s.has("old") && s.has("old"));
        assert!(!s.has("none") && !s.has("none"));
        assert_eq!(reads(), 2, "once per key");
        s.set("new", "2").unwrap();
        s.delete("old").unwrap();
        assert!(s.has("new") && !s.has("old"));
        assert_eq!(reads(), 2, "what Chummy wrote is known");
        // After a move, the new store answers.
        s.switch(Access::MasterKey, None, &["new".into()]).unwrap();
        assert!(s.has("new") && !s.has("old"));
    }
}
