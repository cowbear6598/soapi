// Keep in sync with src-tauri/src/commands.rs.
import { invoke } from '@tauri-apps/api/core'

export type Auth =
  | { type: 'bearer'; token: string }
  | { type: 'basic'; username: string; password: string }

export type Body =
  | { type: 'json'; content: string }
  | { type: 'text'; content: string }
  | { type: 'form'; fields: Record<string, string> }

export interface Request {
  method: string
  url: string
  /** JavaScript run before sending; variables it sets fill `{{…}}` in this request. */
  pre_request?: string
  query?: Record<string, string>
  headers?: Record<string, string>
  auth?: Auth | null
  body?: Body | null
}

export type Node =
  | { kind: 'folder'; name: string; path: string; children: Node[] }
  | { kind: 'request'; name: string; path: string; method: string }

export interface Response {
  status: number
  status_text: string
  headers: [string, string][]
  /** Already pretty-printed (in Rust, exactly) when `json` is true. */
  body: string
  json: boolean
  binary: boolean
  size: number
  elapsed_ms: number
}

/** The request as it went out, variables filled in. */
export interface Sent {
  method: string
  url: string
  headers: [string, string][]
  body: string | null
}

/** One send. `sent` is null when the request never got built (a script error, an unset variable). */
export type Exchange = {
  /** `console.log` output of the pre-request script. */
  logs: string[]
  sent: Sent | null
} & ({ response: Response; error?: undefined } | { error: string; response?: undefined })

/** A console line: `method` and `url` are the editor's when there is no `sent`. */
export interface LogEntry {
  at: Date
  name: string
  method: string
  url: string
  logs: string[]
  sent: Sent | null
  response?: Response
  error?: string
}

export const statusClass = (status: number) =>
  status < 300 ? 'ok' : status < 400 ? 'redirect' : status < 500 ? 'client' : 'server'

export interface Cookie {
  domain: string
  path: string
  name: string
  value: string
  /** Unix seconds; null is a session cookie, kept until the app quits, the jar is cleared or the collection changes. */
  expires: number | null
  secure: boolean
  http_only: boolean
}

/** `stored` is only set when loading: whether the keychain already holds a value. */
export interface EnvRow {
  name: string
  value: string
  secret: boolean
  stored?: boolean
}

export interface ImportReport {
  folders: string[]
  environments: string[]
  requests: number
  secrets: number
  warnings: string[]
}

export interface CollectionInfo {
  name: string
  path: string
}

export type OpenResult =
  | { status: 'opened'; tree: Node[]; envs: string[] }
  | { status: 'shared_id'; other: string }

export const api = {
  listCollections: () => invoke<CollectionInfo[]>('list_collections'),
  createCollection: (name: string) => invoke<string>('create_collection', { name }),
  openCollection: (path: string, decision?: 'share' | 'new_id') =>
    invoke<OpenResult>('open_collection', { path, decision }),
  /** `folder` defaults to the whole collection. */
  tree: (folder = '') => invoke<Node[]>('tree', { folder }),
  loadRequest: (path: string) => invoke<Request>('load_request', { path }),
  saveRequest: (path: string, request: Request) => invoke<void>('save_request', { path, request }),
  createRequest: (folder: string, name: string, request?: Request) =>
    invoke<string>('create_request', { folder, name, request }),
  duplicateRequest: (path: string) => invoke<string>('duplicate_request', { path }),
  createFolder: (parent: string, name: string) => invoke<string>('create_folder', { parent, name }),
  renameNode: (path: string, name: string) => invoke<string>('rename_node', { path, name }),
  deleteNode: (path: string) => invoke<void>('delete_node', { path }),
  moveNode: (from: string, folder: string, anchor: string | null, after: boolean) =>
    invoke<string>('move_node', { from, folder, anchor, after }),
  listEnvironments: () => invoke<string[]>('list_environments'),
  loadEnvironment: (name: string) => invoke<EnvRow[]>('load_environment', { name }),
  saveEnvironment: (name: string, rows: EnvRow[]) => invoke<void>('save_environment', { name, rows }),
  createEnvironment: (name: string) => invoke<void>('create_environment', { name }),
  deleteEnvironment: (name: string) => invoke<void>('delete_environment', { name }),
  importPostman: (paths: string[], environmentsOnly = false) =>
    invoke<ImportReport>('import_postman', { paths, environmentsOnly }),
  exportCollection: (path: string) => invoke<void>('export_collection', { path }),
  exportEnvironment: (name: string, path: string) => invoke<void>('export_environment', { name, path }),
  sendRequest: (request: Request, env: string | null) => invoke<Exchange>('send_request', { request, env }),
  listCookies: () => invoke<Cookie[]>('list_cookies'),
  deleteCookie: (c: Pick<Cookie, 'domain' | 'path' | 'name'>) =>
    invoke<void>('delete_cookie', { domain: c.domain, path: c.path, name: c.name }),
  clearCookies: () => invoke<void>('clear_cookies'),
}
