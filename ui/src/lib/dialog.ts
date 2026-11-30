import { confirm } from '@tauri-apps/plugin-dialog'

export const confirmWarn = (message: string) => confirm(message, { title: 'soapi', kind: 'warning' })

/** Runs `fn`, reporting any thrown error instead of letting it go unhandled. */
export async function attempt(fn: () => Promise<unknown>, onerror: (msg: string) => void) {
  try {
    await fn()
  } catch (e) {
    onerror(String(e))
  }
}
