// The editor works on a flat, form-friendly "draft"; files store a `Request`.
import type { Request } from './api'

export interface Row {
  key: string
  value: string
}

export type AuthType = 'none' | 'bearer' | 'basic'
export type BodyType = 'none' | 'json' | 'text' | 'form'

export interface Draft {
  method: string
  url: string
  query: Row[]
  headers: Row[]
  authType: AuthType
  token: string
  username: string
  password: string
  bodyType: BodyType
  bodyText: string
  form: Row[]
  preRequest: string
}

/** Key/value editors always end with one blank row to type into. */
export function keepTrailingBlank<T>(rows: T[], blank: () => T, isBlank: (row: T) => boolean) {
  if (!rows.length || !isBlank(rows[rows.length - 1])) rows.push(blank())
}

export const blankRow = (): Row => ({ key: '', value: '' })
export const isBlankRow = (r: Row) => !r.key && !r.value

const toRows = (m?: Record<string, string>): Row[] => [
  ...Object.entries(m ?? {}).map(([key, value]) => ({ key, value })),
  blankRow(),
]

const toMap = (rows: Row[]): Record<string, string> => {
  const out: Record<string, string> = {}
  for (const { key, value } of rows) if (key.trim()) out[key.trim()] = value
  return out
}

// CodeMirror turns \r\n into \n on load; normalising here keeps the request from looking edited.
const lf = (text: string) => text.replace(/\r\n?/g, '\n')

export const emptyDraft = (): Draft => toDraft({ method: 'GET', url: '' })

export function toDraft(r: Request): Draft {
  const body = r.body ?? null
  return {
    method: r.method.toUpperCase(),
    url: r.url,
    query: toRows(r.query),
    headers: toRows(r.headers),
    authType: r.auth?.type ?? 'none',
    token: r.auth?.type === 'bearer' ? r.auth.token : '',
    username: r.auth?.type === 'basic' ? r.auth.username : '',
    password: r.auth?.type === 'basic' ? r.auth.password : '',
    bodyType: body?.type ?? 'none',
    bodyText: body && body.type !== 'form' ? lf(body.content) : '',
    form: toRows(body?.type === 'form' ? body.fields : undefined),
    preRequest: lf(r.pre_request ?? ''),
  }
}

export function toRequest(d: Draft): Request {
  const r: Request = { method: d.method, url: d.url.trim() }
  if (d.preRequest.trim()) r.pre_request = d.preRequest
  const query = toMap(d.query)
  const headers = toMap(d.headers)
  if (Object.keys(query).length) r.query = query
  if (Object.keys(headers).length) r.headers = headers
  if (d.authType === 'bearer') r.auth = { type: 'bearer', token: d.token }
  if (d.authType === 'basic') r.auth = { type: 'basic', username: d.username, password: d.password }
  if (d.bodyType === 'json' || d.bodyType === 'text') r.body = { type: d.bodyType, content: d.bodyText }
  if (d.bodyType === 'form') r.body = { type: 'form', fields: toMap(d.form) }
  return r
}

export const filledRows = (rows: Row[]) => rows.filter((r) => r.key.trim()).length
