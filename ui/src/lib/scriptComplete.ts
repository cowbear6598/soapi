// Keep in sync with PRELUDE in crates/soapi-core/src/script.rs.
import type { Completion, CompletionContext, CompletionResult } from '@codemirror/autocomplete'
import { syntaxTree } from '@codemirror/language'
import { javascriptLanguage } from '@codemirror/lang-javascript'
import { suggest } from './vars.svelte'

const fn = (label: string, detail: string, info: string): Completion => ({ label, detail, info, type: 'function' })

const VARS: Completion[] = [
  fn('get', '(name)', 'Value of a variable from the selected environment (or set earlier in this script); undefined if unset.'),
  fn('set', '(name, value)', 'Set {{name}} for this send. Objects are stored as JSON. Variables the environment defines can only be read.'),
  fn('has', '(name)', 'Whether the variable is set.'),
  fn('unset', '(name)', 'Remove a variable this script set.'),
]

const JWT: Completion[] = [
  fn(
    'sign',
    '(payload, key, { alg?, header? })',
    "Signed JWT. alg defaults to HS256 (HMAC-SHA256, key used as text); RS*/PS*/ES*/EdDSA take a PEM private key. header adds fields such as { kid }.",
  ),
]

const MEMBERS: Record<string, Completion[]> = {
  vars: VARS,
  jwt: JWT,
  soapi: [
    fn('hmac', "(alg, key, data, encoding = 'hex')", "alg: sha256 | sha384 | sha512; encoding: hex | base64 | base64url."),
    fn('hash', "(alg, data, encoding = 'hex')", "alg: sha256 | sha384 | sha512; encoding: hex | base64 | base64url."),
    fn('base64', '(text)', 'Base64 of the UTF-8 text.'),
    fn('base64url', '(text)', 'Base64url (no padding) of the UTF-8 text.'),
    fn('uuid', '()', 'Random UUID v4.'),
  ],
  console: [fn('log', '(...values)', 'Shown in the Console tab under the response.')],
}

const GLOBALS: Completion[] = [
  { label: 'vars', type: 'namespace', detail: 'variables', info: 'Read environment variables and set {{…}} values for this send.', boost: 2 },
  { label: 'jwt', type: 'namespace', detail: 'JWT', info: 'jwt.sign(payload, key, options)', boost: 2 },
  { label: 'soapi', type: 'namespace', detail: 'helpers', info: 'hmac, hash, base64, base64url, uuid', boost: 1 },
  { label: 'console', type: 'namespace', info: 'console.log shows in the Console tab under the response.' },
]

const VAR_ARG_RE = /\bvars\.(?:get|set|has|unset)\(\s*(['"`])([^'"`]*)$/
const MEMBER_RE = /\b(\w+)\.(\w*)$/
const IGNORED = new Set(['LineComment', 'BlockComment', 'String', 'TemplateString'])

function complete(ctx: CompletionContext): CompletionResult | null {
  const arg = ctx.matchBefore(VAR_ARG_RE)
  if (arg) {
    const typed = arg.text.match(VAR_ARG_RE)![2]
    // Ranked like the {{…}} suggestions, so the same names come up in the same order.
    return {
      from: ctx.pos - typed.length,
      filter: false,
      options: suggest(typed).map(([label, detail]) => ({ label, detail, type: 'variable' })),
    }
  }
  if (IGNORED.has(syntaxTree(ctx.state).resolveInner(ctx.pos, -1).name)) return null

  const member = ctx.matchBefore(MEMBER_RE)
  if (member) {
    const [, object, typed] = member.text.match(MEMBER_RE)!
    const options = MEMBERS[object]
    return options ? { from: ctx.pos - typed.length, options, validFor: /^\w*$/ } : null
  }

  const word = ctx.matchBefore(/[\w$]+$/)
  if (!word && !ctx.explicit) return null
  // Not after a dot: that's some other object's member.
  const from = word?.from ?? ctx.pos
  if (ctx.state.sliceDoc(from - 1, from) === '.') return null
  return { from, options: GLOBALS, validFor: /^[\w$]*$/ }
}

export const scriptCompletions = javascriptLanguage.data.of({ autocomplete: complete })
