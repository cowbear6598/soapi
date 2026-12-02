use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::{io, parse, read, to_toml, write};
use crate::{Environment, Error, Request, Result};

const CONFIG_FILE: &str = "soapi.toml";
/// Per-folder display order, shared through git like everything else.
const ORDER_FILE: &str = ".order.toml";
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
        self.children("")
    }

    /// The subtree under `folder` (`""` for the whole tree), so the UI can refresh one folder.
    pub fn children(&self, folder: &str) -> Result<Vec<Node>> {
        self.read_dir(&self.folder_dir(folder)?, folder.is_empty())
    }

    fn read_dir(&self, dir: &Path, top: bool) -> Result<Vec<Node>> {
        let mut nodes = Vec::new();
        for (name, is_dir) in entries(dir, top)? {
            let path = dir.join(&name);
            let rel = self.rel(&path);
            if is_dir {
                let children = self.read_dir(&path, false)?;
                nodes.push(Node::Folder { name, path: rel, children });
            } else {
                // A broken file should not hide the rest of the collection.
                let method = read(&path)
                    .and_then(|text| parse::<MethodOnly>(&path, &text))
                    .map(|m| m.method.to_uppercase())
                    .unwrap_or_else(|_| "???".into());
                let name = name.strip_suffix(".toml").unwrap_or(&name).to_string();
                nodes.push(Node::Request { name, path: rel, method });
            }
        }
        Ok(nodes)
    }

    /// `anchor` is a sibling's file name in `folder`; without one the node goes last.
    pub fn move_node(&self, from: &str, folder: &str, anchor: Option<&str>, after: bool) -> Result<String> {
        let src = self.resolve(from)?;
        let (old_folder, name) = split_parent(from);
        // A folder can't move into itself or anything inside it.
        if folder == from || folder.starts_with(&format!("{from}/")) {
            return Err(Error::InvalidPath(folder.to_string()));
        }
        let dir = self.folder_dir(folder)?;
        if !dir.is_dir() {
            return Err(Error::InvalidPath(folder.to_string()));
        }
        let to = join(folder, name);
        if old_folder != folder {
            let dest = self.resolve(&to)?;
            if dest.exists() {
                return Err(Error::AlreadyExists(to));
            }
            fs::rename(&src, &dest).map_err(|e| io(&src, e))?;
            forget_order(src.parent().unwrap_or(&self.root), name)?;
        }
        let mut names: Vec<String> =
            entries(&dir, folder.is_empty())?.into_iter().map(|(n, _)| n).filter(|n| n != name).collect();
        let anchor_index = anchor.and_then(|a| names.iter().position(|n| n == a));
        let insert_at = match anchor_index {
            Some(i) if after => i + 1,
            Some(i) => i,
            None => names.len(),
        };
        names.insert(insert_at, name.to_string());
        write_order(&dir, names)?;
        Ok(to)
    }

    /// Rename a request (`name` without `.toml`) or folder in place, keeping its position.
    pub fn rename(&self, rel: &str, name: &str) -> Result<String> {
        let src = self.resolve(rel)?;
        let (folder, old) = split_parent(rel);
        let name = file_name(name)?;
        let new = if src.is_dir() { name.to_string() } else { format!("{name}.toml") };
        let to = join(folder, &new);
        let dir = self.folder_dir(folder)?;
        let mut names: Vec<String> = entries(&dir, folder.is_empty())?.into_iter().map(|(n, _)| n).collect();
        // On a case-insensitive disk `dest` exists for a case-only rename of `src`
        // itself; only a sibling listed under exactly the new name is a clash.
        let case_only = new.to_lowercase() == old.to_lowercase();
        let dest = self.resolve(&to)?;
        if dest.exists() && (!case_only || names.contains(&new)) {
            return Err(Error::AlreadyExists(to));
        }
        fs::rename(&src, &dest).map_err(|e| io(&src, e))?;
        // Pin the current display order so the new name doesn't re-sort.
        for n in &mut names {
            if *n == old {
                *n = new.clone();
            }
        }
        write_order(&dir, names)?;
        Ok(to)
    }

    pub(crate) fn set_order(&self, folder: &str, names: Vec<String>) -> Result<()> {
        write_order(&self.folder_dir(folder)?, names)
    }

    /// `""` is the collection root, which `resolve` rejects.
    pub(crate) fn folder_dir(&self, folder: &str) -> Result<PathBuf> {
        if folder.is_empty() { Ok(self.root.clone()) } else { self.resolve(folder) }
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

    /// Copy a request to `<name> copy` (or `<name> copy (2)`…) right after the original.
    /// The file is copied as-is, so comments and formatting carry over.
    pub fn duplicate_request(&self, rel: &str) -> Result<String> {
        let src = self.resolve(rel)?;
        let (folder, file) = split_parent(rel);
        let stem = file.strip_suffix(".toml").ok_or_else(|| Error::InvalidPath(rel.to_string()))?;
        let text = read(&src)?;
        parse::<Request>(&src, &text)?;
        let rel_of = |name: &str| join(folder, &format!("{name}.toml"));
        let copy = rel_of(&self.unique_name(rel_of, &format!("{stem} copy"))?);
        write(&self.resolve(&copy)?, &text)?;
        self.move_node(&copy, folder, Some(file), true)
    }

    /// `base`, or `base (2)`, `base (3)`… whichever path `rel` doesn't exist yet.
    pub(crate) fn unique_name(&self, rel: impl Fn(&str) -> String, base: &str) -> Result<String> {
        let mut n = 1;
        loop {
            let candidate = if n == 1 { base.to_string() } else { format!("{base} ({n})") };
            if !self.resolve(&rel(&candidate))?.exists() {
                return Ok(candidate);
            }
            n += 1;
        }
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
        result.map_err(|e| io(&path, e))?;
        forget_order(path.parent().unwrap_or(&self.root), split_parent(rel).1)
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

#[derive(Default, Serialize, Deserialize)]
struct Order {
    items: Vec<String>,
}

/// Children of `dir` that belong in the tree, as `(file name, is folder)` in
/// display order: as listed in the folder's order file, then folders before
/// requests, alphabetically.
pub(crate) fn entries(dir: &Path, top: bool) -> Result<Vec<(String, bool)>> {
    let mut list: Vec<(String, bool)> = fs::read_dir(dir)
        .map_err(|e| io(dir, e))?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let kind = e.file_type().ok()?;
            // Symlinks are skipped: a cloned repo could point one outside the collection.
            if kind.is_symlink() || name.starts_with('.') || (top && (name == CONFIG_FILE || name == ENV_DIR)) {
                return None;
            }
            let is_dir = kind.is_dir();
            (is_dir || name.ends_with(".toml")).then_some((name, is_dir))
        })
        .collect();
    // Name → place in the order file. The first listing wins if a name repeats.
    let mut place: HashMap<String, usize> = HashMap::new();
    for (i, name) in read_order(dir).into_iter().enumerate() {
        place.entry(name).or_insert(i);
    }
    let place_of = |name: &str| place.get(name).copied().unwrap_or(usize::MAX);
    list.sort_by(|a, b| place_of(&a.0).cmp(&place_of(&b.0)).then(b.1.cmp(&a.1)).then_with(|| a.0.cmp(&b.0)));
    Ok(list)
}

fn read_order(dir: &Path) -> Vec<String> {
    let path = dir.join(ORDER_FILE);
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Vec::new();
    }
    read(&path).and_then(|text| parse::<Order>(&path, &text)).map(|o| o.items).unwrap_or_default()
}

fn write_order(dir: &Path, items: Vec<String>) -> Result<()> {
    let path = dir.join(ORDER_FILE);
    write(&path, &to_toml(&path, &Order { items })?)
}

/// Drop a name that left `dir`, so a new item reusing it lands last, not in its old spot.
fn forget_order(dir: &Path, name: &str) -> Result<()> {
    let mut order = read_order(dir);
    let before = order.len();
    order.retain(|n| n != name);
    if order.len() == before { Ok(()) } else { write_order(dir, order) }
}

/// The id in `root`'s config, without creating anything.
pub(crate) fn read_id(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(CONFIG_FILE)).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    table.get("id")?.as_str().filter(|s| is_canonical_uuid(s)).map(String::from)
}

/// Ids key keychain entries as `{id}#{env}`, so they must be exactly a
/// lowercase hyphenated UUID: nothing that could make two accounts collide.
fn is_canonical_uuid(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s)
}

/// Read `id` from the config file, adding one if it is missing. The id is
/// prepended rather than re-serialising, so user comments and keys survive.
fn ensure_id(config: &Path) -> Result<String> {
    let text = if config.exists() { read(config)? } else { "# soapi collection\n".to_string() };
    let table: toml::Table = parse(config, &text)?;
    if let Some(id) = table.get("id") {
        return match id.as_str() {
            Some(id) if is_canonical_uuid(id) => Ok(id.to_string()),
            _ => Err(Error::Toml { path: config.to_path_buf(), message: "`id` must be a lowercase UUID".into() }),
        };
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

/// `("a/b", "c.toml")` for `"a/b/c.toml"`; the parent is `""` at the top level.
fn split_parent(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

pub(crate) fn join(parent: &str, child: &str) -> String {
    if parent.is_empty() { child.to_string() } else { format!("{parent}/{child}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Body;

    #[test]
    fn duplicates_requests_next_to_the_original() {
        let parent = tempfile::tempdir().unwrap();
        let c = Collection::create(parent.path(), "shop").unwrap();
        c.create_folder("", "users").unwrap();
        let req = Request { url: "{{base}}/users".into(), pre_request: "vars.set('a', 1)".into(), ..Default::default() };
        let rel = c.create_request("users", "create", &req).unwrap();
        c.create_request("users", "list", &Request::default()).unwrap();

        assert_eq!(c.duplicate_request(&rel).unwrap(), "users/create copy.toml");
        assert_eq!(c.duplicate_request(&rel).unwrap(), "users/create copy (2).toml");
        assert_eq!(c.load_request("users/create copy.toml").unwrap(), req);
        let names: Vec<_> = c
            .children("users")
            .unwrap()
            .into_iter()
            .map(|n| match n {
                Node::Folder { name, .. } | Node::Request { name, .. } => name,
            })
            .collect();
        assert_eq!(names, ["create", "create copy (2)", "create copy", "list"]);
    }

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
        req.pre_request = "const t = `a\\nb \"q\" '''`\nsoapi.vars.set('t', t)\n".into();
        c.save_request(&rel, &req).unwrap();
        assert_eq!(c.load_request(&rel).unwrap(), req);
        let file = std::fs::read_to_string(c.root().join(&rel)).unwrap();
        assert!(file.contains("pre_request = \"\"\""), "a script is stored as a readable multi-line string:\n{file}");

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
            // A planted temp-file symlink must not redirect the write.
            std::os::unix::fs::symlink(&outside, c.root().join(".order.toml.tmp")).unwrap();
            c.set_order("", vec!["users".into()]).unwrap();
            assert_eq!(std::fs::read_to_string(&outside).unwrap(), "method = \"GET\"\n");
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

        // Drag and drop: into a folder ahead of a sibling, then reorder the top level.
        assert_eq!(c.move_node("health.toml", "users", Some("create user.toml"), false).unwrap(), "users/health.toml");
        c.create_folder("", "admin").unwrap();
        c.move_node("admin", "", Some("users"), true).unwrap();
        let names = |nodes: &[Node]| {
            nodes.iter().map(|n| match n { Node::Folder { name, .. } | Node::Request { name, .. } => name.clone() }).collect::<Vec<_>>()
        };
        let tree = c.tree().unwrap();
        assert_eq!(names(&tree), ["users", "admin"], "custom order beats alphabetical");
        match &tree[0] {
            Node::Folder { children, .. } => assert_eq!(names(children), ["health", "create user"]),
            other => panic!("{other:?}"),
        }
        c.create_folder("users", "sub").unwrap();
        assert!(c.move_node("users", "users/sub", None, false).is_err(), "a folder can't go inside itself");

        assert_eq!(c.rename("users/health.toml", "ping").unwrap(), "users/ping.toml");
        assert_eq!(c.rename("users", "people").unwrap(), "people");
        assert!(c.rename("people/ping.toml", "create user").is_err());
        let tree = c.tree().unwrap();
        assert_eq!(names(&tree), ["people", "admin"]);
        match &tree[0] {
            Node::Folder { children, .. } => assert_eq!(names(children), ["ping", "create user", "sub"]),
            other => panic!("{other:?}"),
        }
        // Also where no order file exists yet: the item must not jump to its alphabetical spot.
        c.create_request("people/sub", "a", &Request::default()).unwrap();
        c.create_request("people/sub", "b", &Request::default()).unwrap();
        c.rename("people/sub/a.toml", "z").unwrap();
        assert_eq!(names(&c.children("people/sub").unwrap()), ["z", "b"]);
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

        // Anything but a canonical UUID could forge another collection's keychain account (`{id}#{env}`).
        std::fs::write(moved.join(CONFIG_FILE), format!("id = \"{id}#prod\"\n")).unwrap();
        assert!(Collection::open(&moved).is_err());
    }
}
