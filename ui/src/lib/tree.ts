import type { Node } from './api'

export const parentOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf('/')))
export const baseName = (path: string) => path.slice(path.lastIndexOf('/') + 1)
/** `path` is `root` itself or somewhere inside it. */
export const isWithin = (path: string, root: string) => path === root || path.startsWith(root + '/')

// Local edits to the sidebar tree, so a change doesn't re-read every request file.

export function removeNode(nodes: Node[], path: string) {
  const i = nodes.findIndex((n) => n.path === path)
  if (i >= 0) return void nodes.splice(i, 1)
  for (const n of nodes) if (n.kind === 'folder' && isWithin(path, n.path)) removeNode(n.children, path)
}

export function setMethod(nodes: Node[], path: string, method: string) {
  for (const n of nodes) {
    if (n.kind === 'request' && n.path === path) n.method = method
    else if (n.kind === 'folder' && isWithin(path, n.path)) setMethod(n.children, path, method)
  }
}

/** `from` and everything under it now live at `to`. */
export function renameNode(nodes: Node[], from: string, to: string) {
  const rebase = (n: Node) => {
    n.path = to + n.path.slice(from.length)
    if (n.kind === 'folder') n.children.forEach(rebase)
  }
  for (const n of nodes) {
    if (n.path === from) {
      n.name = baseName(to).replace(/\.toml$/, '')
      return rebase(n)
    }
    if (n.kind === 'folder' && isWithin(from, n.path)) return renameNode(n.children, from, to)
  }
}

/** `folder` `""` is the top level. */
export function setChildren(nodes: Node[], folder: string, children: Node[]) {
  if (!folder) return void nodes.splice(0, nodes.length, ...children)
  for (const n of nodes) {
    if (n.kind !== 'folder' || !isWithin(folder, n.path)) continue
    if (n.path === folder) n.children = children
    else setChildren(n.children, folder, children)
    return
  }
}
