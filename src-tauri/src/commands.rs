//! Commands that touch files or the keychain use `#[tauri::command(async)]`, so that I/O (which
//! can block on a keychain unlock prompt) runs off the main thread and never freezes the UI.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use soapi_core::reqwest::Client;
use soapi_core::{Collection, CookieInfo, CookieJar, EnvVar, ImportReport, Node, Request, Response, Sent, Trust, TrustList};
use tauri::{AppHandle, Manager, State};

use crate::secrets::Vault;

/// Crosses IPC as a plain string so the UI can show it as-is.
pub struct CmdError(String);

impl Serialize for CmdError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl From<soapi_core::Error> for CmdError {
    fn from(e: soapi_core::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<String> for CmdError {
    fn from(e: String) -> Self {
        Self(e)
    }
}

type Res<T> = Result<T, CmdError>;

pub struct AppState {
    collection: Mutex<Option<Collection>>,
    client: Client,
    cookies: Arc<CookieJar>,
    keychain: Arc<Vault>,
    trust: TrustList,
}

impl AppState {
    pub fn new(trust_file: PathBuf, secrets_dir: PathBuf) -> Self {
        let cookies = Arc::new(CookieJar::default());
        Self {
            collection: Mutex::new(None),
            client: soapi_core::default_client(cookies.clone()),
            cookies,
            keychain: Arc::new(Vault::new(secrets_dir)),
            trust: TrustList::new(trust_file),
        }
    }

    /// Cloned out of the lock (it is just a path and an id) so slow I/O never holds it.
    fn collection(&self) -> Res<Collection> {
        self.collection.lock().unwrap().clone().ok_or_else(|| "no collection is open".to_string().into())
    }
}

/// New collections go in `~/Documents/soapi/<name>`, so creating one only needs a name.
fn collections_dir(app: &AppHandle) -> Res<PathBuf> {
    let dir = app.path().document_dir().map_err(|e| e.to_string())?.join("soapi");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

#[derive(Serialize)]
pub struct CollectionInfo {
    name: String,
    path: String,
}

#[tauri::command(async)]
pub fn list_collections(app: AppHandle) -> Res<Vec<CollectionInfo>> {
    let dir = collections_dir(&app)?;
    let mut list: Vec<CollectionInfo> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            (!name.starts_with('.')).then(|| CollectionInfo { name, path: e.path().to_string_lossy().into_owned() })
        })
        .collect();
    list.sort_by_key(|c| c.name.to_lowercase());
    Ok(list)
}

#[tauri::command(async)]
pub fn create_collection(app: AppHandle, name: String) -> Res<String> {
    let collection = Collection::create(&collections_dir(&app)?, &name)?;
    Ok(collection.root().to_string_lossy().into_owned())
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OpenResult {
    Opened { tree: Vec<Node>, envs: Vec<String> },
    /// Another folder has the same id; the UI asks and calls again with a `decision`.
    SharedId { other: String },
}

/// `decision` answers a previous `SharedId`: "share" its secrets, or "new_id" for this copy.
#[tauri::command(async)]
pub fn open_collection(state: State<'_, AppState>, path: String, decision: Option<String>) -> Res<OpenResult> {
    let mut collection = Collection::open(path)?;
    match decision.as_deref() {
        Some("share") => state.trust.allow(&collection)?,
        Some("new_id") => {
            collection = collection.with_new_id()?;
            state.trust.check(&collection)?;
        }
        _ => {
            if let Trust::SharedWith(other) = state.trust.check(&collection)? {
                return Ok(OpenResult::SharedId { other: other.to_string_lossy().into_owned() });
            }
        }
    }
    let opened = OpenResult::Opened { tree: collection.tree()?, envs: collection.environments()? };
    *state.collection.lock().unwrap() = Some(collection);
    // Cookies from one project must not leak into another.
    state.cookies.clear();
    Ok(opened)
}

#[tauri::command(async)]
pub fn tree(state: State<'_, AppState>, folder: String) -> Res<Vec<Node>> {
    Ok(state.collection()?.children(&folder)?)
}

#[tauri::command(async)]
pub fn load_request(state: State<'_, AppState>, path: String) -> Res<Request> {
    Ok(state.collection()?.load_request(&path)?)
}

#[tauri::command(async)]
pub fn save_request(state: State<'_, AppState>, path: String, request: Request) -> Res<()> {
    Ok(state.collection()?.save_request(&path, &request)?)
}

#[tauri::command(async)]
pub fn create_request(state: State<'_, AppState>, folder: String, name: String, request: Option<Request>) -> Res<String> {
    Ok(state.collection()?.create_request(&folder, &name, &request.unwrap_or_default())?)
}

#[tauri::command(async)]
pub fn duplicate_request(state: State<'_, AppState>, path: String) -> Res<String> {
    Ok(state.collection()?.duplicate_request(&path)?)
}

#[tauri::command(async)]
pub fn create_folder(state: State<'_, AppState>, parent: String, name: String) -> Res<String> {
    Ok(state.collection()?.create_folder(&parent, &name)?)
}

#[tauri::command(async)]
pub fn move_node(state: State<'_, AppState>, from: String, folder: String, anchor: Option<String>, after: bool) -> Res<String> {
    Ok(state.collection()?.move_node(&from, &folder, anchor.as_deref(), after)?)
}

#[tauri::command(async)]
pub fn rename_node(state: State<'_, AppState>, path: String, name: String) -> Res<String> {
    Ok(state.collection()?.rename(&path, &name)?)
}

#[tauri::command(async)]
pub fn delete_node(state: State<'_, AppState>, path: String) -> Res<()> {
    Ok(state.collection()?.delete(&path)?)
}

#[tauri::command(async)]
pub fn list_environments(state: State<'_, AppState>) -> Res<Vec<String>> {
    Ok(state.collection()?.environments()?)
}

#[tauri::command(async)]
pub fn load_environment(state: State<'_, AppState>, name: String) -> Res<Vec<EnvVar>> {
    Ok(state.collection()?.env_vars(&name, &*state.keychain)?)
}

#[tauri::command(async)]
pub fn save_environment(state: State<'_, AppState>, name: String, rows: Vec<EnvVar>) -> Res<()> {
    Ok(state.collection()?.update_environment(&name, &rows, &*state.keychain)?)
}

#[tauri::command(async)]
pub fn create_environment(state: State<'_, AppState>, name: String) -> Res<()> {
    Ok(state.collection()?.create_environment(&name)?)
}

#[tauri::command(async)]
pub fn delete_environment(state: State<'_, AppState>, name: String) -> Res<()> {
    Ok(state.collection()?.delete_environment(&name, &*state.keychain)?)
}

/// A file that fails to import becomes a warning instead of aborting the rest.
/// `environments_only` refuses collection files (the environment editor's Import).
#[tauri::command(async)]
pub fn import_postman(state: State<'_, AppState>, paths: Vec<String>, environments_only: bool) -> Res<ImportReport> {
    let collection = state.collection()?;
    let mut report = ImportReport::default();
    for path in paths {
        let result = std::fs::read_to_string(&path)
            .map_err(|e| soapi_core::Error::Import(e.to_string()))
            .and_then(|json| match environments_only {
                true => collection.import_postman_environment(&json, &*state.keychain, &mut report),
                false => collection.import_postman(&json, &*state.keychain, &mut report),
            });
        if let Err(e) = result {
            report.warnings.push(format!("{}: {e}", file_name_of(&path)));
        }
    }
    Ok(report)
}

fn file_name_of(path: &str) -> String {
    match std::path::Path::new(path).file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_string(),
    }
}

#[tauri::command(async)]
pub fn export_collection(state: State<'_, AppState>, path: String) -> Res<()> {
    let json = state.collection()?.export_postman_collection()?;
    std::fs::write(&path, json).map_err(|e| format!("{path}: {e}"))?;
    Ok(())
}

#[tauri::command(async)]
pub fn export_environment(state: State<'_, AppState>, name: String, path: String) -> Res<()> {
    let json = state.collection()?.export_postman_environment(&name)?;
    std::fs::write(&path, json).map_err(|e| format!("{path}: {e}"))?;
    Ok(())
}

/// One send, for the response pane and the console. It failed when `outcome` is an error:
/// `sent` is then missing if the request never got built (a script error, an unset variable).
#[derive(Serialize)]
pub struct Exchange {
    /// `console.log` output of the pre-request script.
    logs: Vec<String>,
    sent: Option<Sent>,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Response(Response),
    Error(String),
}

/// Sends the request as currently shown in the editor (saved or not).
#[tauri::command]
pub async fn send_request(state: State<'_, AppState>, request: Request, env: Option<String>) -> Res<Exchange> {
    // Off the async runtime: reading secrets can wait on a keychain prompt, and a
    // pre-request script can run for seconds.
    let target = env.map(|name| state.collection().map(|c| (c, name))).transpose()?;
    let keychain = state.keychain.clone();
    let prepared = tauri::async_runtime::spawn_blocking(move || match target {
        Some((collection, name)) => collection.prepare(&request, &name, &*keychain),
        None => soapi_core::prepare(&request, &HashMap::new()),
    })
    .await
    .map_err(|e| e.to_string())?;
    let failed = |logs, sent, e: soapi_core::Error| Exchange { logs, sent, outcome: Outcome::Error(e.to_string()) };
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(e) => return Ok(failed(Vec::new(), None, e)),
    };
    let request = match soapi_core::build(&state.client, &prepared) {
        Ok(request) => request,
        Err(e) => return Ok(failed(prepared.logs, None, e)),
    };
    let sent = Some(Sent::of(&request, &state.cookies));
    Ok(match soapi_core::send(&state.client, request).await {
        Ok(response) => Exchange { logs: prepared.logs, sent, outcome: Outcome::Response(response) },
        Err(e) => failed(prepared.logs, sent, e),
    })
}

#[tauri::command]
pub fn list_cookies(state: State<'_, AppState>) -> Vec<CookieInfo> {
    state.cookies.list()
}

#[tauri::command]
pub fn delete_cookie(state: State<'_, AppState>, domain: String, path: String, name: String) {
    state.cookies.remove(&domain, &path, &name);
}

#[tauri::command]
pub fn clear_cookies(state: State<'_, AppState>) {
    state.cookies.clear();
}
