/** Variables that `{{name}}` can resolve to right now (selected env, secrets that have a value). */
export const vars = $state({ names: new Set<string>() })

// Same rule as interpolate.rs: `{{`, then up to the first `}}`, name trimmed.
export const VAR_RE = /\{\{(.*?)\}\}/g

export type Segment = { text: string; known?: boolean }

export function segments(value: string, names: Set<string>): Segment[] {
  const out: Segment[] = []
  let last = 0
  for (const m of value.matchAll(VAR_RE)) {
    if (m.index > last) out.push({ text: value.slice(last, m.index) })
    out.push({ text: m[0], known: names.has(m[1].trim()) })
    last = m.index + m[0].length
  }
  if (last < value.length) out.push({ text: value.slice(last) })
  return out
}
