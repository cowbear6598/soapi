//! Keychain secrets are keyed by the collection id in `soapi.toml`, and that file
//! travels with git. Without this, anyone could copy a team collection's id into
//! a collection of their own, point its requests at their server, and receive
//! your secrets when you press Send. So each id is bound to the folder(s) you
//! have used it from, kept in a file outside every collection.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::collection::read_id;
use crate::files::{io, read, write};
use crate::{Collection, Error, Result};

#[derive(Debug, PartialEq)]
pub enum Trust {
    Trusted,
    /// Another folder that still exists has the same id. Ask before sharing its secrets.
    SharedWith(PathBuf),
}

pub struct TrustList {
    file: PathBuf,
}

type Map = HashMap<String, Vec<PathBuf>>;

impl TrustList {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    /// The first folder seen with an id is trusted, and so is a folder the id
    /// moved to (the old one is gone or no longer has it).
    pub fn check(&self, c: &Collection) -> Result<Trust> {
        let here = canonical(c.root())?;
        let mut map = self.load()?;
        let paths = map.entry(c.id().to_string()).or_default();
        if paths.contains(&here) {
            return Ok(Trust::Trusted);
        }
        if let Some(other) = paths.iter().find(|p| read_id(p).as_deref() == Some(c.id())) {
            return Ok(Trust::SharedWith(other.clone()));
        }
        *paths = vec![here];
        self.save(&map)?;
        Ok(Trust::Trusted)
    }

    /// The user confirmed this folder may share its id's secrets.
    pub fn allow(&self, c: &Collection) -> Result<()> {
        let here = canonical(c.root())?;
        let mut map = self.load()?;
        let paths = map.entry(c.id().to_string()).or_default();
        if !paths.contains(&here) {
            paths.push(here);
        }
        self.save(&map)
    }

    fn load(&self) -> Result<Map> {
        if !self.file.exists() {
            return Ok(Map::new());
        }
        serde_json::from_str(&read(&self.file)?).map_err(|e| Error::Secret(format!("{}: {e}", self.file.display())))
    }

    fn save(&self, map: &Map) -> Result<()> {
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
        }
        let json = serde_json::to_string_pretty(map).map_err(|e| Error::Secret(e.to_string()))?;
        write(&self.file, &json)
    }
}

fn canonical(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|e| io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_id_needs_approval_before_sharing_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let trust = TrustList::new(dir.path().join("app/trusted.json"));
        let team = Collection::create(dir.path(), "team").unwrap();
        assert_eq!(trust.check(&team).unwrap(), Trust::Trusted);

        // Someone ships a collection carrying the team collection's id.
        let evil = Collection::create(dir.path(), "evil").unwrap();
        std::fs::write(evil.root().join("soapi.toml"), format!("id = \"{}\"\n", team.id())).unwrap();
        let evil = Collection::open(evil.root()).unwrap();
        assert_eq!(evil.id(), team.id());
        assert!(matches!(trust.check(&evil).unwrap(), Trust::SharedWith(p) if p.ends_with("team")));

        // Declining gives the copy its own id, which then opens normally.
        let evil = evil.with_new_id().unwrap();
        assert_ne!(evil.id(), team.id());
        assert_eq!(Collection::open(evil.root()).unwrap().id(), evil.id());
        assert_eq!(trust.check(&evil).unwrap(), Trust::Trusted);

        // A second clone the user approves keeps sharing.
        let clone = dir.path().join("clone");
        std::fs::create_dir(&clone).unwrap();
        std::fs::copy(team.root().join("soapi.toml"), clone.join("soapi.toml")).unwrap();
        let clone = Collection::open(&clone).unwrap();
        assert!(matches!(trust.check(&clone).unwrap(), Trust::SharedWith(_)));
        trust.allow(&clone).unwrap();
        assert_eq!(trust.check(&clone).unwrap(), Trust::Trusted);
        assert_eq!(trust.check(&team).unwrap(), Trust::Trusted);

        // Moving a folder is not a copy: the old path no longer exists.
        let moved = dir.path().join("moved");
        std::fs::rename(team.root(), &moved).unwrap();
        std::fs::remove_dir_all(clone.root()).unwrap();
        assert_eq!(trust.check(&Collection::open(&moved).unwrap()).unwrap(), Trust::Trusted);
    }
}
