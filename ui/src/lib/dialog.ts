import { ask, confirm, open } from '@tauri-apps/plugin-dialog'

export const confirmWarn = (message: string) => confirm(message, { title: 'soapi', kind: 'warning' })

/** Runs `fn`, reporting any thrown error instead of letting it go unhandled. */
export async function attempt(fn: () => Promise<unknown>, onerror: (msg: string) => void) {
  try {
    await fn()
  } catch (e) {
    onerror(String(e))
  }
}

export async function pickJsonFiles(title: string): Promise<string[]> {
  const picked = await open({ multiple: true, title, filters: [{ name: 'JSON', extensions: ['json'] }] })
  return Array.isArray(picked) ? picked : picked ? [picked] : []
}

/** Two named choices; resolves true for `ok`. */
export const choose = (message: string, ok: string, cancel: string) =>
  ask(message, { title: 'soapi', kind: 'warning', okLabel: ok, cancelLabel: cancel })
