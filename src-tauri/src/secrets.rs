use std::collections::HashMap;
use std::sync::Mutex;

use keyring::{Entry, Error as KeyringError};
use soapi_core::{Error, Result, SecretStore};

const SERVICE: &str = "soapi";

/// Each keychain read can make macOS ask for the login password, so an
/// environment's secrets are read at most once per app run and kept here.
#[derive(Default)]
pub struct Keychain {
    cache: Mutex<HashMap<String, HashMap<String, String>>>,
}

/// Keyed by collection id (from `soapi.toml`, so it survives moving or cloning
/// the folder) and environment. The value is that environment's secrets as JSON.
fn account(collection: &str, env: &str) -> String {
    format!("{collection}#{env}")
}

fn entry(account: &str) -> Result<Entry> {
    Entry::new(SERVICE, account).map_err(fail)
}

fn fail(e: KeyringError) -> Error {
    Error::Secret(e.to_string())
}

impl SecretStore for Keychain {
    fn load(&self, collection: &str, env: &str) -> Result<HashMap<String, String>> {
        let account = account(collection, env);
        // Held across the read so two callers can't both trigger a prompt.
        let mut cache = self.cache.lock().unwrap();
        if let Some(secrets) = cache.get(&account) {
            return Ok(secrets.clone());
        }
        let secrets: HashMap<String, String> = match entry(&account)?.get_password() {
            Ok(json) => serde_json::from_str(&json).map_err(|e| Error::Secret(e.to_string()))?,
            Err(KeyringError::NoEntry) => HashMap::new(),
            Err(e) => return Err(fail(e)),
        };
        cache.insert(account, secrets.clone());
        Ok(secrets)
    }

    fn save(&self, collection: &str, env: &str, secrets: &HashMap<String, String>) -> Result<()> {
        let account = account(collection, env);
        let mut cache = self.cache.lock().unwrap();
        if cache.get(&account) == Some(secrets) {
            return Ok(());
        }
        let entry = entry(&account)?;
        if secrets.is_empty() {
            match entry.delete_credential() {
                Ok(()) | Err(KeyringError::NoEntry) => {}
                Err(e) => return Err(fail(e)),
            }
        } else {
            let json = serde_json::to_string(secrets).map_err(|e| Error::Secret(e.to_string()))?;
            entry.set_password(&json).map_err(fail)?;
        }
        cache.insert(account, secrets.clone());
        Ok(())
    }
}
