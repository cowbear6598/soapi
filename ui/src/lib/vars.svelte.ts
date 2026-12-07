/** `known` maps each name to the value shown in suggestions. */
export const vars = $state({ known: new Map<string, string>() })

// Same rule as interpolate.rs: `{{`, then up to the first `}}`, name trimmed.
export const VAR_RE = /\{\{(.*?)\}\}/g

export const OPEN_VAR_RE = /\{\{([^{}]*)$/

/** Known names containing `typed`, prefix matches first. */
export function suggest(typed: string): [string, string][] {
  const q = typed.trim().toLowerCase()
  const rank = (n: string) => (n.toLowerCase().startsWith(q) ? 0 : 1)
  return [...vars.known]
    .filter(([n]) => n.toLowerCase().includes(q))
    .sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b))
}

/** Text that finishes `{{name`, given what follows the caret. */
export const completeVar = (name: string, after: string) => name + (after.startsWith('}}') ? '' : '}}')
