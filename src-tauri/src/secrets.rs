//! macOS Keychain, Windows Credential Manager, or Secret Service on Linux.

use std::collections::HashMap;

use keyring::{Entry, Error as KeyringError};
use soapi_core::{Error, Result, SecretStore};

const SERVICE: &str = "soapi";

pub struct Keychain;

/// Keyed by collection id (from `soapi.toml`, so it survives moving or cloning
/// the folder) and environment. The value is that environment's secrets as JSON.
fn entry(collection: &str, env: &str) -> Result<Entry> {
    Entry::new(SERVICE, &format!("{collection}#{env}")).map_err(fail)
}

fn fail(e: KeyringError) -> Error {
    Error::Secret(e.to_string())
}

impl SecretStore for Keychain {
    fn load(&self, collection: &str, env: &str) -> Result<HashMap<String, String>> {
        match entry(collection, env)?.get_password() {
            Ok(json) => serde_json::from_str(&json).map_err(|e| Error::Secret(e.to_string())),
            Err(KeyringError::NoEntry) => Ok(HashMap::new()),
            Err(e) => Err(fail(e)),
        }
    }

    fn save(&self, collection: &str, env: &str, secrets: &HashMap<String, String>) -> Result<()> {
        let entry = entry(collection, env)?;
        if secrets.is_empty() {
            return match entry.delete_credential() {
                Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
                Err(e) => Err(fail(e)),
            };
        }
        let json = serde_json::to_string(secrets).map_err(|e| Error::Secret(e.to_string()))?;
        entry.set_password(&json).map_err(fail)
    }
}
