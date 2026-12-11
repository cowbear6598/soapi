use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{Collection, Environment, Error, Prepared, Request, Result};

/// Where secret values live. The app backs this with an encrypted file whose key is in the OS credential store.
///
/// Secrets are stored as one map per environment so that sending a request
/// costs a single lookup (and, on macOS, at most one keychain access prompt).
pub trait SecretStore {
    /// Missing entries load as an empty map.
    fn load(&self, collection: &str, env: &str) -> Result<HashMap<String, String>>;
    /// Saving an empty map removes the entry.
    fn save(&self, collection: &str, env: &str, secrets: &HashMap<String, String>) -> Result<()>;
}

/// One row of the environment editor. Secret values are never handed out:
/// `value` is empty for secrets, and `stored` says whether one is set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvVar {
    pub name: String,
    #[serde(default)]
    pub value: String,
    pub secret: bool,
    #[serde(default)]
    pub stored: bool,
}

impl Collection {
    pub fn env_vars(&self, env: &str, store: &dyn SecretStore) -> Result<Vec<EnvVar>> {
        let e = self.load_environment(env)?;
        let stored = self.stored_secrets(&e, env, store)?;
        let plain = e.vars.into_iter().map(|(name, value)| EnvVar { name, value, secret: false, stored: false });
        let secret = e.secrets.into_iter().map(|name| EnvVar {
            stored: stored.contains_key(&name),
            name,
            value: String::new(),
            secret: true,
        });
        Ok(plain.chain(secret).collect())
    }

    /// Plain values go to the environment file, secret values to `store`.
    /// A secret with an empty value keeps whatever the store already has, and
    /// secrets that were removed or made plain are dropped from the store.
    pub fn update_environment(&self, env: &str, vars: &[EnvVar], store: &dyn SecretStore) -> Result<()> {
        let mut stored = store.load(self.id(), env)?;
        let mut file = Environment::default();
        for var in vars {
            let name = var.name.trim();
            if name.is_empty() {
                continue;
            }
            if var.secret {
                if !var.value.is_empty() {
                    stored.insert(name.to_string(), var.value.clone());
                }
                file.secrets.push(name.to_string());
            } else {
                file.vars.insert(name.to_string(), var.value.clone());
            }
        }
        stored.retain(|name, _| file.secrets.contains(name));
        store.save(self.id(), env, &stored)?;
        self.save_environment(env, &file)
    }

    /// Skips the keychain round trip (and any OS prompt) when the file declares no secrets.
    fn stored_secrets(&self, e: &Environment, env: &str, store: &dyn SecretStore) -> Result<HashMap<String, String>> {
        if e.secrets.is_empty() { Ok(HashMap::new()) } else { store.load(self.id(), env) }
    }

    pub fn delete_environment(&self, env: &str, store: &dyn SecretStore) -> Result<()> {
        store.save(self.id(), env, &HashMap::new())?;
        self.delete_environment_file(env)
    }

    /// Like `crate::prepare`, with variables from `env` and its secrets.
    pub fn prepare(&self, req: &Request, env: &str, store: &dyn SecretStore) -> Result<Prepared> {
        let e = self.load_environment(env)?;
        let mut stored = self.stored_secrets(&e, env, store)?;
        let mut vars: HashMap<String, String> = e.vars.into_iter().collect();
        for name in &e.secrets {
            if let Some(value) = stored.remove(name) {
                vars.insert(name.clone(), value);
            }
        }
        crate::prepare(req, &vars).map_err(|err| match err {
            Error::MissingVars { undefined, .. } => {
                let (unset_secrets, undefined) = undefined.into_iter().partition(|n| e.secrets.contains(n));
                Error::MissingVars { undefined, unset_secrets }
            }
            other => other,
        })
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct MemStore(std::sync::Mutex<HashMap<String, HashMap<String, String>>>);

#[cfg(test)]
impl SecretStore for MemStore {
    fn load(&self, collection: &str, env: &str) -> Result<HashMap<String, String>> {
        Ok(self.0.lock().unwrap().get(&format!("{collection}#{env}")).cloned().unwrap_or_default())
    }
    fn save(&self, collection: &str, env: &str, secrets: &HashMap<String, String>) -> Result<()> {
        let mut all = self.0.lock().unwrap();
        let key = format!("{collection}#{env}");
        if secrets.is_empty() { all.remove(&key) } else { all.insert(key, secrets.clone()) };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{header, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::{Auth, build, default_client, send};

    fn var(name: &str, value: &str, secret: bool) -> EnvVar {
        EnvVar { name: name.into(), value: value.into(), secret, stored: false }
    }

    #[tokio::test]
    async fn secrets_come_from_the_store_never_the_file() {
        let server = MockServer::start().await;
        Mock::given(path("/me"))
            .and(header("authorization", "Bearer s3cret"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let c = Collection::open(dir.path()).unwrap();
        let store = MemStore::default();
        c.create_environment("dev").unwrap();
        c.update_environment("dev", &[var("base", &server.uri(), false), var("token", "s3cret", true)], &store)
            .unwrap();

        let file = std::fs::read_to_string(dir.path().join("environments/dev.toml")).unwrap();
        assert!(file.contains("token") && !file.contains("s3cret"), "{file}");
        let token = c.env_vars("dev", &store).unwrap().into_iter().find(|v| v.name == "token").unwrap();
        assert_eq!((token.value.as_str(), token.stored), ("", true));

        let req = Request {
            url: "{{base}}/me".into(),
            auth: Some(Auth::Bearer { token: "{{token}}".into() }),
            ..Default::default()
        };
        let send_ok = async |c: &Collection| {
            let p = c.prepare(&req, "dev", &store).unwrap();
            let client = default_client(Default::default());
            assert_eq!(send(&client, build(&client, &p).unwrap()).await.unwrap().status, 200);
        };
        send_ok(&c).await;

        c.update_environment("dev", &[var("base", &server.uri(), false), var("token", "", true)], &store)
            .unwrap();
        send_ok(&c).await;

        c.create_environment("prod").unwrap();
        c.update_environment("prod", &[var("token", "", true)], &store).unwrap();
        match c.prepare(&req, "prod", &store).unwrap_err() {
            Error::MissingVars { undefined, unset_secrets } => {
                assert_eq!((undefined, unset_secrets), (vec!["base".to_string()], vec!["token".to_string()]));
            }
            other => panic!("unexpected: {other}"),
        }

        c.delete_environment("dev", &store).unwrap();
        assert!(store.load(c.id(), "dev").unwrap().is_empty());
        assert_eq!(c.environments().unwrap(), ["prod"]);
    }
}
