//! Parsed as loose JSON rather than typed structs because real Postman exports vary a lot (a URL may be a string or
//! an object, auth params may be arrays or objects, `request` may be a bare URL).

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Value, json};

use crate::collection::{ENV_DIR, entries, join};
use crate::{Auth, Body, Collection, EnvVar, Error, Request, Result, SecretStore};

const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

/// Names that are probably credentials even when Postman didn't mark them secret.
const SENSITIVE: &[&str] =
    &["token", "secret", "password", "passwd", "pwd", "apikey", "api_key", "api-key", "auth", "cookie", "session", "credential", "private"];

#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    /// Top-level folders created, one per imported collection.
    pub folders: Vec<String>,
    pub environments: Vec<String>,
    pub requests: usize,
    /// Values put in the secret store instead of an environment file.
    pub secrets: usize,
    /// What could not be carried over, prefixed with where it was.
    pub warnings: Vec<String>,
}

impl Collection {
    /// Import a Postman collection (into a new top-level folder) or a Postman
    /// environment (as a new environment). Names that already exist get a suffix.
    pub fn import_postman(&self, json: &str, store: &dyn SecretStore, report: &mut ImportReport) -> Result<()> {
        let v = parse_json(json)?;
        match v.get("item").and_then(Value::as_array) {
            Some(items) => self.import_collection(&v, items, store, report),
            None => self.import_environment_value(&v, store, report),
        }
    }

    /// Like `import_postman`, but refuses collection files.
    pub fn import_postman_environment(&self, json: &str, store: &dyn SecretStore, report: &mut ImportReport) -> Result<()> {
        self.import_environment_value(&parse_json(json)?, store, report)
    }

    fn import_environment_value(&self, v: &Value, store: &dyn SecretStore, report: &mut ImportReport) -> Result<()> {
        let Some(values) = v.get("values").and_then(Value::as_array) else {
            return Err(Error::Import("not a Postman environment".into()));
        };
        let name = self.unique_name(|n| format!("{ENV_DIR}/{n}.toml"), &safe_name(str_at(v, "name")))?;
        let vars = values
            .iter()
            .filter(|x| x.get("enabled").and_then(Value::as_bool) != Some(false))
            .filter_map(|x| {
                let key = x.get("key")?.as_str()?;
                let secret = str_at(x, "type") == "secret" || looks_sensitive(key);
                Some(EnvVar { name: key.to_string(), value: text(x.get("value")), secret, stored: false })
            })
            .collect::<Vec<_>>();
        self.import_env(&name, &vars, store, report)
    }

    fn import_collection(&self, v: &Value, items: &[Value], store: &dyn SecretStore, report: &mut ImportReport) -> Result<()> {
        let base = safe_name(v.pointer("/info/name").and_then(Value::as_str).unwrap_or(""));
        let folder = self.unique_name(|n| n.to_string(), &base)?;
        self.create_folder("", &folder)?;
        report.folders.push(folder.clone());
        if has_scripts(v) {
            report.warnings.push(format!("{folder}: collection scripts were skipped"));
        }
        self.import_items(&folder, items, non_null(v.get("auth")), report)?;

        // soapi has no collection-level variables; an environment is the closest fit.
        let vars: Vec<EnvVar> = v
            .get("variable")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|x| x.get("disabled").and_then(Value::as_bool) != Some(true))
            .filter_map(|x| {
                let key = x.get("key")?.as_str()?;
                Some(EnvVar { name: key.to_string(), value: text(x.get("value")), secret: looks_sensitive(key), stored: false })
            })
            .collect();
        if !vars.is_empty() {
            let env = self.unique_name(|n| format!("{ENV_DIR}/{n}.toml"), &folder)?;
            report.warnings.push(format!("{folder}: collection variables were imported as environment \"{env}\""));
            self.import_env(&env, &vars, store, report)?;
        }
        Ok(())
    }

    fn import_items(&self, dir: &str, items: &[Value], inherited: Option<&Value>, report: &mut ImportReport) -> Result<()> {
        let mut order = Vec::new();
        for item in items {
            let name = safe_name(str_at(item, "name"));
            let auth = non_null(item.get("auth")).or(inherited);
            if let Some(children) = item.get("item").and_then(Value::as_array) {
                let folder = self.unique_name(|n| join(dir, n), &name)?;
                let path = self.create_folder(dir, &folder)?;
                order.push(folder);
                if has_scripts(item) {
                    report.warnings.push(format!("{path}: folder scripts were skipped"));
                }
                self.import_items(&path, children, auth, report)?;
            } else if let Some(r) = item.get("request") {
                let file = self.unique_name(|n| join(dir, &format!("{n}.toml")), &name)?;
                let label = join(dir, &file);
                let mut warnings = Vec::new();
                let mut req = convert_request(r, auth, &mut warnings);
                for (listen, script) in scripts(item) {
                    if listen != "prerequest" {
                        warnings.push(format!("{listen} script was skipped"));
                        continue;
                    }
                    if let Some(api) = POSTMAN_ONLY.iter().find(|api| script.contains(*api)) {
                        warnings.push(format!("pre-request script uses {api}, which soapi doesn't have; edit it before sending"));
                    }
                    req.pre_request = script;
                }
                self.save_request(&format!("{label}.toml"), &req)?;
                order.push(format!("{file}.toml"));
                report.requests += 1;
                report.warnings.extend(warnings.into_iter().map(|w| format!("{label}: {w}")));
            }
        }
        // Keep Postman's order rather than sorting alphabetically.
        self.set_order(dir, order)
    }

    fn import_env(&self, name: &str, vars: &[EnvVar], store: &dyn SecretStore, report: &mut ImportReport) -> Result<()> {
        self.create_environment(name)?;
        self.update_environment(name, vars, store)?;
        report.secrets += vars.iter().filter(|v| v.secret && !v.value.is_empty()).count();
        report.environments.push(name.to_string());
        Ok(())
    }


    pub fn export_postman_collection(&self) -> Result<String> {
        let doc = json!({
            "info": { "name": self.name(), "schema": SCHEMA },
            "item": self.export_folder("")?,
        });
        Ok(serde_json::to_string_pretty(&doc).expect("JSON values always serialize"))
    }

    /// Walks the folders in tree order, reading each request file once.
    fn export_folder(&self, folder: &str) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        for (file, is_folder) in entries(&self.folder_dir(folder)?, folder.is_empty())? {
            let path = join(folder, &file);
            if is_folder {
                items.push(json!({ "name": file, "item": self.export_folder(&path)? }));
            } else {
                let name = file.strip_suffix(".toml").unwrap_or(&file);
                let req = self.load_request(&path)?;
                let mut item = json!({ "name": name, "request": to_postman(&req) });
                if !req.pre_request.is_empty() {
                    let exec: Vec<&str> = req.pre_request.split('\n').collect();
                    item["event"] = json!([{ "listen": "prerequest", "script": { "type": "text/javascript", "exec": exec } }]);
                }
                items.push(item);
            }
        }
        Ok(items)
    }

    /// Secret values are never exported; secrets appear with an empty value.
    pub fn export_postman_environment(&self, env: &str) -> Result<String> {
        let e = self.load_environment(env)?;
        let plain = e.vars.iter().map(|(k, v)| json!({ "key": k, "value": v, "type": "default", "enabled": true }));
        let secret = e.secrets.iter().map(|k| json!({ "key": k, "value": "", "type": "secret", "enabled": true }));
        let doc = json!({
            "name": env,
            "values": plain.chain(secret).collect::<Vec<_>>(),
            "_postman_variable_scope": "environment",
        });
        Ok(serde_json::to_string_pretty(&doc).expect("JSON values always serialize"))
    }
}

fn convert_request(r: &Value, auth: Option<&Value>, warnings: &mut Vec<String>) -> Request {
    if let Some(url) = r.as_str() {
        return Request { url: url.to_string(), ..Default::default() };
    }
    let mut req = Request {
        method: r.get("method").and_then(Value::as_str).unwrap_or("GET").to_uppercase(),
        url: convert_url(r.get("url")),
        headers: enabled_pairs(r.get("header")),
        body: convert_body(r.get("body"), warnings),
        ..Default::default()
    };
    apply_auth(non_null(r.get("auth")).or(auth), &mut req, warnings);
    // The debug text holds every field of the request, so one search covers them all.
    if format!("{req:?}").contains("{{$") {
        warnings.push("uses Postman dynamic variables like {{$guid}}, which soapi doesn't support".into());
    }
    req
}

/// Keeps the query string inside the URL, exactly as Postman's `raw` has it,
/// so nothing gets percent-encoded twice.
fn convert_url(u: Option<&Value>) -> String {
    let Some(u) = u else { return String::new() };
    if let Some(raw) = u.as_str() {
        return raw.to_string();
    }
    let raw = match u.get("raw").and_then(Value::as_str) {
        Some(raw) => raw.to_string(),
        None => build_url(u),
    };
    // Path variables: `/users/:id` with `id = 7` becomes `/users/7`.
    let vars = enabled_pairs(u.get("variable"));
    if vars.is_empty() {
        return raw;
    }
    let (base, query) = match raw.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (raw.as_str(), None),
    };
    let base = base
        .split('/')
        .map(|seg| match seg.strip_prefix(':').and_then(|k| vars.get(k)) {
            Some(v) if !v.is_empty() => v.as_str(),
            _ => seg,
        })
        .collect::<Vec<_>>()
        .join("/");
    match query {
        Some(q) => format!("{base}?{q}"),
        None => base,
    }
}

fn build_url(u: &Value) -> String {
    let parts = |key: &str, sep: &str| match u.get(key) {
        Some(Value::Array(list)) => list.iter().map(|p| text(Some(p))).collect::<Vec<_>>().join(sep),
        other => text(other),
    };
    let mut url = String::new();
    if let Some(p) = u.get("protocol").and_then(Value::as_str) {
        url.push_str(&format!("{p}://"));
    }
    url.push_str(&parts("host", "."));
    let path = parts("path", "/");
    if !path.is_empty() {
        url.push('/');
        url.push_str(&path);
    }
    let query = enabled_pairs(u.get("query"));
    if !query.is_empty() {
        url.push('?');
        url.push_str(&query.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"));
    }
    url
}

fn convert_body(b: Option<&Value>, warnings: &mut Vec<String>) -> Option<Body> {
    let b = non_null(b)?;
    if b.get("disabled").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    match b.get("mode").and_then(Value::as_str)? {
        "raw" => {
            // Postman keeps Windows line endings; the editor would rewrite them and mark the request changed.
            let content = text(b.get("raw")).replace("\r\n", "\n");
            if content.is_empty() {
                return None;
            }
            let json = b.pointer("/options/raw/language").and_then(Value::as_str) == Some("json");
            Some(if json { Body::Json { content } } else { Body::Text { content } })
        }
        "urlencoded" => Some(Body::Form { fields: enabled_pairs(b.get("urlencoded")) }),
        "formdata" => {
            let fields = b.get("formdata").and_then(Value::as_array).cloned().unwrap_or_default();
            let (files, plain): (Vec<_>, Vec<_>) = fields.into_iter().partition(|f| str_at(f, "type") == "file");
            if !files.is_empty() {
                warnings.push(format!("{} multipart file field(s) were dropped", files.len()));
            }
            warnings.push("multipart form-data was imported as form-urlencoded".into());
            Some(Body::Form { fields: enabled_pairs(Some(&Value::Array(plain))) })
        }
        "graphql" => {
            let query = text(b.pointer("/graphql/query"));
            let variables = b
                .pointer("/graphql/variables")
                .and_then(Value::as_str)
                .and_then(|v| serde_json::from_str::<Value>(v).ok())
                .unwrap_or_else(|| json!({}));
            let content = serde_json::to_string_pretty(&json!({ "query": query, "variables": variables }))
                .expect("JSON values always serialize");
            Some(Body::Json { content })
        }
        other => {
            warnings.push(format!("{other} body isn't supported and was dropped"));
            None
        }
    }
}

fn apply_auth(auth: Option<&Value>, req: &mut Request, warnings: &mut Vec<String>) {
    let Some(a) = auth else { return };
    let ty = str_at(a, "type");
    // v2.1 stores params as [{key, value}], older exports as {key: value}.
    let param = |key: &str| match a.get(ty) {
        Some(Value::Array(list)) => text(list.iter().find(|p| str_at(p, "key") == key).and_then(|p| p.get("value"))),
        Some(obj) => text(obj.get(key)),
        None => String::new(),
    };
    match ty {
        "" | "noauth" => {}
        "bearer" => req.auth = Some(Auth::Bearer { token: param("token") }),
        "basic" => req.auth = Some(Auth::Basic { username: param("username"), password: param("password") }),
        "apikey" => {
            let target = if param("in") == "query" { &mut req.query } else { &mut req.headers };
            target.insert(param("key"), param("value"));
        }
        other => warnings.push(format!("{other} auth isn't supported and was dropped")),
    }
}

fn to_postman(r: &Request) -> Value {
    let pairs = |m: &IndexMap<String, String>| m.iter().map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>();
    let url = if r.query.is_empty() {
        json!(r.url)
    } else {
        let qs = r.query.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        let sep = if r.url.contains('?') { '&' } else { '?' };
        json!({ "raw": format!("{}{sep}{qs}", r.url), "query": pairs(&r.query) })
    };
    let mut out = json!({ "method": r.method, "header": pairs(&r.headers), "url": url });
    if let Some(auth) = &r.auth {
        out["auth"] = match auth {
            Auth::Bearer { token } => json!({ "type": "bearer", "bearer": [{ "key": "token", "value": token }] }),
            Auth::Basic { username, password } => json!({
                "type": "basic",
                "basic": [{ "key": "username", "value": username }, { "key": "password", "value": password }],
            }),
        };
    }
    if let Some(body) = &r.body {
        out["body"] = match body {
            Body::Json { content } => json!({ "mode": "raw", "raw": content, "options": { "raw": { "language": "json" } } }),
            Body::Text { content } => json!({ "mode": "raw", "raw": content }),
            Body::Form { fields } => json!({ "mode": "urlencoded", "urlencoded": pairs(fields) }),
        };
    }
    out
}

fn enabled_pairs(v: Option<&Value>) -> IndexMap<String, String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|p| p.get("disabled").and_then(Value::as_bool) != Some(true))
        .filter_map(|p| Some((p.get("key")?.as_str()?.to_string(), text(p.get("value")))))
        .filter(|(k, _)| !k.trim().is_empty())
        .collect()
}

fn has_scripts(v: &Value) -> bool {
    scripts(v).next().is_some()
}

/// Postman script APIs soapi doesn't have; its scripts use `vars` and `jwt` instead.
const POSTMAN_ONLY: &[&str] = &["pm.", "postman.", "CryptoJS", "require("];

/// `(listen, source)` for each non-empty script, e.g. `("prerequest", "…")`.
fn scripts(v: &Value) -> impl Iterator<Item = (&str, String)> {
    v.get("event").and_then(Value::as_array).into_iter().flatten().filter_map(|e| {
        let source = match e.pointer("/script/exec") {
            Some(Value::Array(lines)) => lines.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
            Some(Value::String(s)) => s.clone(),
            _ => return None,
        };
        (!source.trim().is_empty()).then(|| (str_at(e, "listen"), source))
    })
}

fn looks_sensitive(key: &str) -> bool {
    let key = key.to_lowercase();
    SENSITIVE.iter().any(|s| key.contains(s))
}

fn parse_json(json: &str) -> Result<Value> {
    serde_json::from_str(json).map_err(|e| Error::Import(e.to_string()))
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .take(100)
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    if cleaned.is_empty() { "untitled".into() } else { cleaned.into() }
}

fn non_null(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| !v.is_null())
}

fn str_at<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Node;
    use crate::environment::MemStore;

    const COLLECTION: &str = r#"{
      "info": { "name": "Shop API", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
      "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "{{token}}", "type": "string" }] },
      "variable": [{ "key": "base_url", "value": "https://shop.dev" }],
      "item": [
        { "name": "Users", "item": [
          { "name": "Get user", "request": {
              "method": "GET",
              "header": [{ "key": "X-On", "value": "1" }, { "key": "X-Off", "value": "1", "disabled": true }],
              "url": { "raw": "{{base_url}}/users/:id?expand=orders", "variable": [{ "key": "id", "value": "42" }] }
          }},
          { "name": "Create user", "event": [
              { "listen": "test", "script": { "exec": ["pm.test('ok')"] } },
              { "listen": "prerequest", "script": { "exec": ["const t = CryptoJS.SHA256('x')", "pm.environment.set('t', t)"] } }
            ],
            "request": {
              "method": "POST",
              "url": "{{base_url}}/users",
              "body": { "mode": "raw", "raw": "{\"name\":\"soap\"}", "options": { "raw": { "language": "json" } } }
          }}
        ]},
        { "name": "Upload", "request": {
            "method": "POST", "url": "{{base_url}}/upload", "auth": { "type": "noauth" },
            "body": { "mode": "formdata", "formdata": [{ "key": "note", "value": "hi", "type": "text" }, { "key": "file", "type": "file", "src": "/tmp/a.png" }] }
        }},
        { "name": "Health", "request": "https://shop.dev/health" }
      ]
    }"#;

    const ENVIRONMENT: &str = r#"{
      "name": "Shop Dev",
      "values": [
        { "key": "base_url", "value": "https://shop.dev", "enabled": true },
        { "key": "access_token", "value": "abc", "type": "default", "enabled": true },
        { "key": "old", "value": "x", "enabled": false }
      ],
      "_postman_variable_scope": "environment"
    }"#;

    #[test]
    fn imports_postman_files_and_exports_them_back() {
        let dir = tempfile::tempdir().unwrap();
        let c = Collection::open(dir.path()).unwrap();
        let store = MemStore::default();
        let mut report = ImportReport::default();
        c.import_postman(COLLECTION, &store, &mut report).unwrap();
        c.import_postman(ENVIRONMENT, &store, &mut report).unwrap();

        assert_eq!(report.folders, ["Shop API"]);
        assert_eq!(report.environments, ["Shop API", "Shop Dev"]);
        assert_eq!(report.requests, 4);
        assert_eq!(report.secrets, 1);
        let warnings = report.warnings.join("\n");
        for expected in ["Create user: test script was skipped", "Create user: pre-request script uses pm.", "1 multipart file field(s) were dropped", "as environment \"Shop API\""] {
            assert!(warnings.contains(expected), "missing {expected:?} in:\n{warnings}");
        }

        let get = c.load_request("Shop API/Users/Get user.toml").unwrap();
        assert_eq!(get.url, "{{base_url}}/users/42?expand=orders");
        assert_eq!(get.headers.keys().collect::<Vec<_>>(), ["X-On"]);
        assert_eq!(get.auth, Some(Auth::Bearer { token: "{{token}}".into() }), "inherits collection auth");

        let create = c.load_request("Shop API/Users/Create user.toml").unwrap();
        assert_eq!(create.body, Some(Body::Json { content: r#"{"name":"soap"}"#.into() }));
        assert_eq!(create.pre_request, "const t = CryptoJS.SHA256('x')\npm.environment.set('t', t)");

        let upload = c.load_request("Shop API/Upload.toml").unwrap();
        assert_eq!(upload.auth, None, "noauth overrides the inherited auth");
        assert!(matches!(upload.body, Some(Body::Form { ref fields }) if fields.len() == 1));
        assert_eq!(c.load_request("Shop API/Health.toml").unwrap().url, "https://shop.dev/health");

        let env_file = std::fs::read_to_string(dir.path().join("environments/Shop Dev.toml")).unwrap();
        assert!(env_file.contains("access_token") && !env_file.contains("abc") && !env_file.contains("old"));
        assert_eq!(store.load(c.id(), "Shop Dev").unwrap()["access_token"], "abc");

        // Importing again doesn't overwrite; it lands next to the first copy.
        let mut again = ImportReport::default();
        c.import_postman(COLLECTION, &store, &mut again).unwrap();
        assert_eq!(again.folders, ["Shop API (2)"]);

        let exported = c.export_postman_collection().unwrap();
        let other_dir = tempfile::tempdir().unwrap();
        let other = Collection::open(other_dir.path()).unwrap();
        other.import_postman(&exported, &store, &mut ImportReport::default()).unwrap();
        let name = other.tree().unwrap().into_iter().find_map(|n| match n {
            Node::Folder { name, .. } => Some(name),
            _ => None,
        });
        let root = name.unwrap();
        assert_eq!(other.load_request(&format!("{root}/Shop API/Users/Get user.toml")).unwrap(), get);
        assert_eq!(other.load_request(&format!("{root}/Shop API/Users/Create user.toml")).unwrap(), create);

        let env_json = c.export_postman_environment("Shop Dev").unwrap();
        assert!(env_json.contains("access_token") && !env_json.contains("abc"), "{env_json}");
    }
}
