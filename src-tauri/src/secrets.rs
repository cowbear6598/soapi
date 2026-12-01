//! Secrets live in one encrypted file in the app data folder. Only its 32-byte
//! key goes in the OS credential store (macOS Keychain, Windows Credential
//! Manager, Linux Secret Service), so no entry ever nears Windows' 2560-byte
//! limit however many secrets an environment holds, and macOS asks for the
//! login password at most once per run. On Linux without a Secret Service (no
//! desktop session, WSL, bare window managers) the key goes in a file only the
//! user can read instead.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use keyring::{Entry, Error as KeyringError};
use soapi_core::{Error, Result, SecretStore};

const SERVICE: &str = "soapi";
const KEY_ACCOUNT: &str = "secrets-key";
const VAULT_FILE: &str = "secrets.enc";
const KEY_FILE: &str = "secrets.key";
const VERSION: u8 = 1;
const HEADER_LEN: usize = 2;
const NONCE_LEN: usize = 24;

/// Where the vault's key is kept. Written into the vault header so a later run
/// never guesses: a wrong guess would mint a new key and lock the old secrets away.
#[derive(Clone, Copy, PartialEq, Debug)]
enum KeySource {
    Os,
    File,
}

impl KeySource {
    fn tag(self) -> u8 {
        match self {
            Self::Os => b'K',
            Self::File => b'F',
        }
    }

    fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            b'K' => Some(Self::Os),
            b'F' => Some(Self::File),
            _ => None,
        }
    }
}

/// Account (`{collection}#{env}`) to that environment's secrets.
type Secrets = HashMap<String, HashMap<String, String>>;

struct Unlocked {
    key: Key,
    source: KeySource,
    all: Secrets,
    /// Accounts already checked this run for an entry left by soapi 1.0.3 or
    /// earlier, which kept each environment's secrets in the credential store.
    legacy_checked: HashSet<String>,
}

pub struct Vault {
    dir: PathBuf,
    /// Off only in tests, which must not touch the real credential store.
    use_os: bool,
    /// Unlocked on first use, so launching the app never triggers a prompt.
    state: Mutex<Option<Unlocked>>,
}

/// Keyed by collection id (from `soapi.toml`, so it survives moving or cloning
/// the folder) and environment.
fn account(collection: &str, env: &str) -> String {
    format!("{collection}#{env}")
}

fn fail(e: impl ToString) -> Error {
    Error::Secret(e.to_string())
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

/// Only these mean "there is no credential store here", and only on Linux and
/// the BSDs. A locked keyring or a dismissed prompt is the user's call, not a
/// reason to quietly keep the key somewhere weaker.
fn os_store_missing(e: &KeyringError) -> bool {
    cfg!(all(unix, not(target_os = "macos")))
        && matches!(e, KeyringError::NoDefaultStore | KeyringError::PlatformFailure(_))
}

fn os_key() -> std::result::Result<Option<Key>, KeyringError> {
    match Entry::new(SERVICE, KEY_ACCOUNT)?.get_secret() {
        Ok(bytes) => Key::try_from(bytes.as_slice())
            .map(Some)
            .map_err(|_| KeyringError::Invalid("secrets key".into(), "not 32 bytes".into())),
        Err(KeyringError::NoEntry) => Ok(None),
        Err(e) => Err(e),
    }
}

fn seal(key: &Key, source: KeySource, all: &Secrets) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(all).map_err(fail)?;
    let header = [VERSION, source.tag()];
    let nonce = XNonce::generate();
    let sealed = XChaCha20Poly1305::new(key)
        .encrypt(&nonce, Payload { msg: &json, aad: &header })
        .map_err(|_| fail("could not encrypt secrets"))?;
    Ok([&header[..], &nonce[..], &sealed].concat())
}

/// `None` for a file this version cannot read at all.
fn source_of(bytes: &[u8]) -> Option<KeySource> {
    match bytes {
        [VERSION, tag, ..] if bytes.len() > HEADER_LEN + NONCE_LEN => KeySource::from_tag(*tag),
        _ => None,
    }
}

/// `None` when the key is wrong or the file was altered.
fn open(key: &Key, bytes: &[u8]) -> Option<Secrets> {
    let (header, rest) = bytes.split_at(HEADER_LEN);
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    let nonce = XNonce::try_from(nonce).ok()?;
    let json = XChaCha20Poly1305::new(key).decrypt(&nonce, Payload { msg: sealed, aad: header }).ok()?;
    serde_json::from_slice(&json).ok()
}

/// Replaces `path` in one step, so a crash leaves the old file or the new one,
/// never half of one. Only the user can read it on unix.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    // The mode below only applies to a new file.
    let _ = fs::remove_file(&tmp);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp).map_err(|e| io(&tmp, e))?;
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|e| io(&tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| io(path, e))
}

/// 1.0.3 and earlier stored each environment's secrets as one credential.
fn legacy_read(account: &str) -> Result<Option<HashMap<String, String>>> {
    match Entry::new(SERVICE, account).and_then(|e| e.get_password()) {
        Ok(json) => serde_json::from_str(&json).map(Some).map_err(fail),
        Err(KeyringError::NoEntry) => Ok(None),
        Err(e) => Err(fail(e)),
    }
}

/// Best effort: a leftover entry is never read again once the vault has the account.
fn legacy_delete(account: &str) {
    if let Ok(entry) = Entry::new(SERVICE, account) {
        let _ = entry.delete_credential();
    }
}

impl Vault {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, use_os: true, state: Mutex::new(None) }
    }

    fn vault_path(&self) -> PathBuf {
        self.dir.join(VAULT_FILE)
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join(KEY_FILE)
    }

    fn unlocked<'a>(&self, slot: &'a mut Option<Unlocked>) -> Result<&'a mut Unlocked> {
        if slot.is_none() {
            *slot = Some(self.unlock()?);
        }
        Ok(slot.as_mut().unwrap())
    }

    fn unlock(&self) -> Result<Unlocked> {
        let path = self.vault_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return self.fresh(),
            Err(e) => return Err(io(&path, e)),
        };
        if let Some(source) = source_of(&bytes) {
            // An error here (locked keyring, dismissed prompt) is passed on, not
            // treated as a lost key, so the next try can still open the vault.
            if let Some(key) = self.existing_key(source)?
                && let Some(all) = open(&key, &bytes)
            {
                return Ok(Unlocked { key, source, all, legacy_checked: HashSet::new() });
            }
        }
        // Damaged, or its key is gone: nothing can read it again. Set it aside
        // rather than leave every environment failing until someone deletes it.
        let aside = path.with_extension("enc.unreadable");
        fs::rename(&path, &aside).map_err(|e| io(&aside, e))?;
        self.fresh()
    }

    fn existing_key(&self, source: KeySource) -> Result<Option<Key>> {
        match source {
            KeySource::Os => os_key().map_err(fail),
            KeySource::File => self.file_key(),
        }
    }

    /// No vault yet: reuse or create a key, in the credential store when there is one.
    fn fresh(&self) -> Result<Unlocked> {
        let (key, source) = match self.os_key_or_create() {
            Ok(key) => (key, KeySource::Os),
            Err(e) if !self.use_os || os_store_missing(&e) => (self.file_key_or_create()?, KeySource::File),
            Err(e) => return Err(fail(e)),
        };
        Ok(Unlocked { key, source, all: Secrets::new(), legacy_checked: HashSet::new() })
    }

    fn os_key_or_create(&self) -> std::result::Result<Key, KeyringError> {
        if !self.use_os {
            return Err(KeyringError::NoDefaultStore);
        }
        if let Some(key) = os_key()? {
            return Ok(key);
        }
        let key = Key::generate();
        Entry::new(SERVICE, KEY_ACCOUNT)?.set_secret(&key)?;
        Ok(key)
    }

    fn file_key(&self) -> Result<Option<Key>> {
        let path = self.key_path();
        match fs::read(&path) {
            Ok(bytes) => Ok(Key::try_from(bytes.as_slice()).ok()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(&path, e)),
        }
    }

    fn file_key_or_create(&self) -> Result<Key> {
        if let Some(key) = self.file_key()? {
            return Ok(key);
        }
        fs::create_dir_all(&self.dir).map_err(|e| io(&self.dir, e))?;
        let key = Key::generate();
        write_private(&self.key_path(), &key)?;
        Ok(key)
    }

    /// Memory only changes once the file has, so a failed write loses nothing.
    fn store(&self, u: &mut Unlocked, all: Secrets) -> Result<()> {
        fs::create_dir_all(&self.dir).map_err(|e| io(&self.dir, e))?;
        write_private(&self.vault_path(), &seal(&u.key, u.source, &all)?)?;
        u.all = all;
        Ok(())
    }
}

impl SecretStore for Vault {
    fn load(&self, collection: &str, env: &str) -> Result<HashMap<String, String>> {
        let account = account(collection, env);
        // Held across the unlock so two callers can't both trigger a prompt.
        let mut slot = self.state.lock().unwrap();
        let u = self.unlocked(&mut slot)?;
        if self.use_os && !u.all.contains_key(&account) && !u.legacy_checked.contains(&account) {
            if let Some(old) = legacy_read(&account)? {
                let mut all = u.all.clone();
                all.insert(account.clone(), old);
                self.store(u, all)?;
                legacy_delete(&account);
            }
            u.legacy_checked.insert(account.clone());
        }
        Ok(u.all.get(&account).cloned().unwrap_or_default())
    }

    fn save(&self, collection: &str, env: &str, secrets: &HashMap<String, String>) -> Result<()> {
        let account = account(collection, env);
        let mut slot = self.state.lock().unwrap();
        let u = self.unlocked(&mut slot)?;
        // Otherwise a deleted environment's old entry would be migrated back in
        // when an environment of the same name is created later.
        if self.use_os && u.legacy_checked.insert(account.clone()) {
            legacy_delete(&account);
        }
        let mut all = u.all.clone();
        let changed = if secrets.is_empty() {
            all.remove(&account).is_some()
        } else {
            all.insert(account, secrets.clone()).as_ref() != Some(secrets)
        };
        if changed { self.store(u, all) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(dir: &Path) -> Vault {
        Vault { dir: dir.to_path_buf(), use_os: false, state: Mutex::new(None) }
    }

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn round_trips_across_runs() {
        let dir = tempfile::tempdir().unwrap();
        let token = "x".repeat(10_000);
        vault(dir.path()).save("c", "dev", &map(&[("token", &token)])).unwrap();
        assert_eq!(vault(dir.path()).load("c", "dev").unwrap(), map(&[("token", &token)]));
        assert!(vault(dir.path()).load("c", "prod").unwrap().is_empty());
    }

    #[test]
    fn saving_empty_removes_the_account() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault(dir.path());
        v.save("c", "dev", &map(&[("a", "1")])).unwrap();
        v.save("c", "dev", &HashMap::new()).unwrap();
        assert!(vault(dir.path()).load("c", "dev").unwrap().is_empty());
    }

    #[test]
    fn file_holds_no_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        vault(dir.path()).save("c", "dev", &map(&[("token", "hunter2")])).unwrap();
        let bytes = fs::read(dir.path().join(VAULT_FILE)).unwrap();
        assert!(!bytes.windows(7).any(|w| w == b"hunter2"));
        assert_eq!(source_of(&bytes), Some(KeySource::File));
    }

    #[test]
    fn tampered_header_is_rejected() {
        let key = Key::generate();
        let mut bytes = seal(&key, KeySource::Os, &Secrets::new()).unwrap();
        assert!(open(&key, &bytes).is_some());
        bytes[1] = KeySource::File.tag();
        assert!(open(&key, &bytes).is_none());
    }

    #[test]
    fn unreadable_vault_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        vault(dir.path()).save("c", "dev", &map(&[("a", "1")])).unwrap();
        fs::write(dir.path().join(KEY_FILE), [0u8; 32]).unwrap();
        let v = vault(dir.path());
        assert!(v.load("c", "dev").unwrap().is_empty());
        assert!(dir.path().join("secrets.enc.unreadable").exists());
        v.save("c", "dev", &map(&[("b", "2")])).unwrap();
        assert_eq!(vault(dir.path()).load("c", "dev").unwrap(), map(&[("b", "2")]));
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        vault(dir.path()).save("c", "dev", &map(&[("a", "1")])).unwrap();
        for name in [VAULT_FILE, KEY_FILE] {
            let mode = fs::metadata(dir.path().join(name)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{name}");
        }
    }
}
