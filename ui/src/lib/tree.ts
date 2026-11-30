import type { Node } from './api'

// Local edits to the sidebar tree, so creating or deleting one item doesn't
// re-read every request file. Ordering must match `Collection::tree` in Rust:
// folders first, then requests, each sorted by file name.

const fileName = (n: Node) => (n.kind === 'folder' ? n.name : `${n.name}.toml`)
const before = (a: Node, b: Node) =>
  a.kind !== b.kind ? a.kind === 'folder' : fileName(a) < fileName(b)

function childrenOf(nodes: Node[], folder: string): Node[] | undefined {
  if (!folder) return nodes
  for (const n of nodes) {
    if (n.kind !== 'folder') continue
    if (n.path === folder) return n.children
    if (folder.startsWith(n.path + '/')) return childrenOf(n.children, folder)
  }
}

/** `path` as returned by the backend, e.g. `users/create user.toml`. */
export function insertNode(nodes: Node[], path: string, method?: string) {
  const slash = path.lastIndexOf('/')
  const parent = slash < 0 ? '' : path.slice(0, slash)
  const base = path.slice(slash + 1)
  const node: Node = method
    ? { kind: 'request', name: base.replace(/\.toml$/, ''), path, method }
    : { kind: 'folder', name: base, path, children: [] }
  const list = childrenOf(nodes, parent)
  if (!list) return
  const i = list.findIndex((n) => before(node, n))
  list.splice(i < 0 ? list.length : i, 0, node)
}

export function removeNode(nodes: Node[], path: string) {
  const i = nodes.findIndex((n) => n.path === path)
  if (i >= 0) return void nodes.splice(i, 1)
  for (const n of nodes) if (n.kind === 'folder' && path.startsWith(n.path + '/')) removeNode(n.children, path)
}

export function setMethod(nodes: Node[], path: string, method: string) {
  for (const n of nodes) {
    if (n.kind === 'request' && n.path === path) n.method = method
    else if (n.kind === 'folder' && path.startsWith(n.path + '/')) setMethod(n.children, path, method)
  }
}
