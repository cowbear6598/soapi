use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Environment, Error, Request, Result};

const CONFIG_FILE: &str = "soapi.toml";
pub(crate) const ENV_DIR: &str = "environments";

/// A collection is a folder on disk. Every `*.toml` file under it (except the
/// config file and the `environments/` folder) is one request.
#[derive(Debug, Clone)]
pub struct Collection {
    root: PathBuf,
    id: String,
}

/// Tree entry. `path` is relative to the collection root and always uses `/`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Folder { name: String, path: String, children: Vec<Node> },
    Request { name: String, path: String, method: String },
}

/// `tree()` only needs the method; serde skips the rest of the file.
#[derive(Deserialize)]
struct MethodOnly {
    method: String,
}

impl Collection {
    /// Open an existing folder as a collection, creating `soapi.toml` and
    /// `environments/` if they are missing.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        if !root.is_dir() {
            return Err(Error::InvalidPath(root.display().to_string()));
        }
        let id = ensure_id(&root.join(CONFIG_FILE))?;
        let envs = root.join(ENV_DIR);
        fs::create_dir_all(&envs).map_err(|e| io(&envs, e))?;
        Ok(Self { root, id })
    }

    pub fn create(parent: &Path, name: &str) -> Result<Self> {
        let dir = parent.join(file_name(name)?);
        if dir.exists() {
            return Err(Error::AlreadyExists(format!("collection {}", name.trim())));
        }
        fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
        Self::open(dir)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Stable identity from `soapi.toml`. Unlike the folder path, it survives
    /// moving the folder or cloning it elsewhere, so it is what secrets key on.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Give this copy a fresh id (and so its own, empty, set of secrets).
    pub fn with_new_id(self) -> Result<Self> {
        let config = self.root.join(CONFIG_FILE);
        let id = uuid::Uuid::new_v4().to_string();
        // Only the top-level `id`: stop looking at the first [table] header.
        let mut top_level = true;
        let text: String = read(&config)?
            .lines()
            .map(|line| {
                top_level &= !line.trim_start().starts_with('[');
                let is_id = top_level && line.split_once('=').is_some_and(|(k, _)| k.trim() == "id");
                if is_id { format!("id = \"{id}\"\n") } else { format!("{line}\n") }
            })
            .collect();
        write(&config, &text)?;
        Ok(Self { id, ..self })
    }

    pub fn tree(&self) -> Result<Vec<Node>> {
        self.read_dir(&self.root, true)
    }

    fn read_dir(&self, dir: &Path, top: bool) -> Result<Vec<Node>> {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .map_err(|e| io(dir, e))?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());

        let mut folders = Vec::new();
        let mut requests = Vec::new();
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            // Symlinks are skipped: a cloned repo could point one outside the collection.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() || name.starts_with('.') || (top && (name == CONFIG_FILE || name == ENV_DIR)) {
                continue;
            }
            let rel = self.rel(&path);
            if kind.is_dir() {
                let children = self.read_dir(&path, false)?;
                folders.push(Node::Folder { name, path: rel, children });
            } else if let Some(stem) = name.strip_suffix(".toml") {
                // A broken file should not hide the rest of the collection.
                let method = read(&path)
                    .and_then(|text| parse::<MethodOnly>(&path, &text))
                    .map(|m| m.method.to_uppercase())
                    .unwrap_or_else(|_| "???".into());
                requests.push(Node::Request { name: stem.to_string(), path: rel, method });
            }
        }
        folders.extend(requests);
        Ok(folders)
    }

    pub fn load_request(&self, rel: &str) -> Result<Request> {
        let path = self.resolve(rel)?;
        parse(&path, &read(&path)?)
    }

    pub fn save_request(&self, rel: &str, request: &Request) -> Result<()> {
        let path = self.resolve(rel)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
        }
        write(&path, &to_toml(&path, request)?)
    }

    /// Create a new request file and return its relative path.
    /// `folder` is relative to the root; use `""` for the root itself.
    pub fn create_request(&self, folder: &str, name: &str, request: &Request) -> Result<String> {
        let rel = join(folder, &format!("{}.toml", file_name(name)?));
        if self.resolve(&rel)?.exists() {
            return Err(Error::AlreadyExists(rel));
        }
        self.save_request(&rel, request)?;
        Ok(rel)
    }

    pub fn create_folder(&self, parent: &str, name: &str) -> Result<String> {
        let rel = join(parent, file_name(name)?);
        let path = self.resolve(&rel)?;
        fs::create_dir_all(&path).map_err(|e| io(&path, e))?;
        Ok(rel)
    }

    /// Permanently delete a request file or folder. Callers should confirm first.
    pub fn delete(&self, rel: &str) -> Result<()> {
        let path = self.resolve(rel)?;
        let result = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        result.map_err(|e| io(&path, e))
    }

    pub fn environments(&self) -> Result<Vec<String>> {
        let dir = self.root.join(ENV_DIR);
        let mut names: Vec<String> = fs::read_dir(&dir)
            .map_err(|e| io(&dir, e))?
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".toml").map(String::from))
            .collect();
        names.sort();
        Ok(names)
    }

    pub fn load_environment(&self, name: &str) -> Result<Environment> {
        let path = self.env_path(name)?;
        parse(&path, &read(&path)?)
    }

    pub fn save_environment(&self, name: &str, env: &Environment) -> Result<()> {
        let path = self.env_path(name)?;
        write(&path, &to_toml(&path, env)?)
    }

    pub fn create_environment(&self, name: &str) -> Result<()> {
        if self.env_path(name)?.exists() {
            return Err(Error::AlreadyExists(format!("environment {name}")));
        }
        self.save_environment(name, &Environment::default())
    }

    /// Only the file; `Collection::delete_environment` also clears its secrets.
    pub(crate) fn delete_environment_file(&self, name: &str) -> Result<()> {
        let path = self.env_path(name)?;
        fs::remove_file(&path).map_err(|e| io(&path, e))
    }

    fn env_path(&self, name: &str) -> Result<PathBuf> {
        self.resolve(&format!("{ENV_DIR}/{}.toml", file_name(name)?))
    }

    /// Turn a relative path from the UI into an absolute one, refusing anything
    /// that could escape the collection folder.
    pub(crate) fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let p = Path::new(rel);
        let safe = !rel.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)));
        if !safe {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        let mut path = self.root.clone();
        for part in p.components() {
            path.push(part);
            if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(Error::InvalidPath(rel.to_string()));
            }
        }
        Ok(path)
    }

    fn rel(&self, path: &Path) -> String {
        let rel = path.strip_prefix(&self.root).unwrap_or(path);
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// Read `id` from the config file, adding one if it is missing. The id is
/// prepended rather than re-serialising, so user comments and keys survive.
/// The id in `root`'s config, without creating anything.
pub(crate) fn read_id(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(CONFIG_FILE)).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    table.get("id")?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

fn ensure_id(config: &Path) -> Result<String> {
    let text = if config.exists() { read(config)? } else { "# soapi collection\n".to_string() };
    let table: toml::Table = parse(config, &text)?;
    if let Some(id) = table.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return Ok(id.to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    write(config, &format!("# Identifies this collection; keep it when moving or cloning.\nid = \"{id}\"\n{text}"))?;
    Ok(id)
}

fn file_name(name: &str) -> Result<&str> {
    let name = name.trim();
    let bad = name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
    if bad { Err(Error::InvalidPath(name.to_string())) } else { Ok(name) }
}

pub(crate) fn join(parent: &str, child: &str) -> String {
    if parent.is_empty() { child.to_string() } else { format!("{parent}/{child}") }
}

pub(crate) fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

pub(crate) fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| io(path, e))
}

/// Write via a temp file + rename so a crash never leaves a half-written file.
pub(crate) fn write(path: &Path, content: &str) -> Result<()> {
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, content).map_err(|e| io(&tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| io(path, e))
}

fn parse<T: serde::de::DeserializeOwned>(path: &Path, text: &str) -> Result<T> {
    toml::from_str(text).map_err(|e| Error::Toml { path: path.to_path_buf(), message: e.to_string() })
}

fn to_toml<T: Serialize>(path: &Path, value: &T) -> Result<String> {
    toml::to_string_pretty(value)
        .map_err(|e| Error::Toml { path: path.to_path_buf(), message: e.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Body;

    #[test]
    fn round_trips_requests_and_builds_tree() {
        let parent = tempfile::tempdir().unwrap();
        let c = Collection::create(parent.path(), "shop").unwrap();

        c.create_folder("", "users").unwrap();
        let rel = c.create_request("users", "create user", &Request::default()).unwrap();
        assert_eq!(rel, "users/create user.toml");

        let mut req = c.load_request(&rel).unwrap();
        req.method = "POST".into();
        req.url = "{{base}}/users".into();
        req.headers.insert("X-Trace".into(), "1".into());
        req.body = Some(Body::Json { content: "{\n  \"name\": \"soap\"\n}".into() });
        c.save_request(&rel, &req).unwrap();
        assert_eq!(c.load_request(&rel).unwrap(), req);

        c.create_request("", "health", &Request::default()).unwrap();

        // Nothing may reach outside the collection: not `..`, not a symlink a cloned repo could carry.
        assert!(c.create_request("", "../evil", &Request::default()).is_err());
        assert!(c.load_request("../soapi.toml").is_err());
        assert!(!parent.path().join("evil.toml").exists());
        #[cfg(unix)]
        {
            let outside = parent.path().join("outside.toml");
            std::fs::write(&outside, "method = \"GET\"\n").unwrap();
            std::os::unix::fs::symlink(&outside, c.root().join("link.toml")).unwrap();
            std::os::unix::fs::symlink(parent.path(), c.root().join("linkdir")).unwrap();
            assert!(c.load_request("link.toml").is_err());
            assert!(c.save_request("linkdir/x.toml", &req).is_err());
        }
        let tree = c.tree().unwrap();
        assert_eq!(tree.len(), 2, "config and environments/ must be hidden: {tree:?}");
        match &tree[0] {
            Node::Folder { name, children, .. } => {
                assert_eq!(name, "users");
                assert!(matches!(&children[0], Node::Request { method, .. } if method == "POST"));
            }
            other => panic!("folders should sort first: {other:?}"),
        }
    }

    #[test]
    fn id_is_created_once_and_survives_moves() {
        let a = tempfile::tempdir().unwrap();
        std::fs::write(a.path().join(CONFIG_FILE), "# keep me\n[extra]\nx = 1\n").unwrap();
        let id = Collection::open(a.path()).unwrap().id().to_string();
        assert!(!id.is_empty());
        assert_eq!(Collection::open(a.path()).unwrap().id(), id, "must not change on reopen");
        let text = std::fs::read_to_string(a.path().join(CONFIG_FILE)).unwrap();
        assert!(text.contains("# keep me") && text.contains("[extra]"), "{text}");

        let b = tempfile::tempdir().unwrap();
        let moved = b.path().join("moved");
        std::fs::rename(a.path(), &moved).unwrap();
        assert_eq!(Collection::open(&moved).unwrap().id(), id);
    }
}
