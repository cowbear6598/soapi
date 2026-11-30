<script lang="ts">
  import { onMount } from 'svelte'
  import { save as saveDialog } from '@tauri-apps/plugin-dialog'
  import { api, type EnvRow } from './api'
  import { attempt, confirmWarn, pickJsonFiles } from './dialog'
  import { keepTrailingBlank } from './draft'
  import Modal from './Modal.svelte'

  interface Props {
    envs: string[]
    initial: string
    ask: (title: string, placeholder?: string) => Promise<string | null>
    onchanged: () => Promise<void>
    onsaved: () => Promise<void>
    onclose: () => void
    onerror: (msg: string) => void
  }
  let { envs, initial, ask, onchanged, onsaved, onclose, onerror }: Props = $props()

  let current = $state('')
  let rows = $state<EnvRow[]>([])
  let snapshot = $state('[]')
  const dirty = $derived(JSON.stringify(rows) !== snapshot)

  const blank = (): EnvRow => ({ name: '', value: '', secret: false })
  const isBlank = (r: EnvRow) => !r.name && !r.value
  const keepBlank = () => keepTrailingBlank(rows, blank, isBlank)
  const run = (fn: () => Promise<unknown>) => attempt(fn, onerror)
  const guardDirty = async () => !dirty || (await confirmWarn('Discard unsaved changes?'))

  async function load(name: string) {
    const loaded = name ? [...(await api.loadEnvironment(name)), blank()] : []
    current = name
    rows = loaded
    snapshot = JSON.stringify(rows)
  }

  onMount(() => run(() => load(initial || envs[0] || '')))

  async function select(name: string) {
    if (await guardDirty()) await run(() => load(name))
  }

  function remove(i: number) {
    rows.splice(i, 1)
    keepBlank()
  }

  const save = () =>
    run(async () => {
      await api.saveEnvironment(current, rows)
      await Promise.all([onsaved(), load(current)])
    })

  async function create() {
    if (!(await guardDirty())) return
    const name = await ask('New environment', 'e.g. dev')
    if (!name) return
    await run(async () => {
      await api.createEnvironment(name)
      await onchanged()
      await load(name)
    })
  }

  async function removeEnv() {
    if (!(await confirmWarn(`Delete environment "${current}" and its keychain secrets?`))) return
    await run(async () => {
      await api.deleteEnvironment(current)
      const next = envs.find((e) => e !== current) ?? ''
      await onchanged()
      await load(next)
    })
  }

  async function importEnv() {
    if (!(await guardDirty())) return
    const paths = await pickJsonFiles('Import Postman environment')
    if (!paths.length) return
    await run(async () => {
      const report = await api.importPostman(paths, true)
      await onchanged()
      if (report.environments.length) await load(report.environments[0])
      if (report.warnings.length) onerror(report.warnings.join('\n'))
    })
  }

  /** Exports the saved file, so it is disabled while there are unsaved edits. */
  async function exportEnv() {
    const path = await saveDialog({
      defaultPath: `${current}.postman_environment.json`,
      filters: [{ name: 'Postman environment', extensions: ['json'] }],
    })
    if (path) await run(() => api.exportEnvironment(current, path))
  }

  async function close() {
    if (await guardDirty()) onclose()
  }
</script>

<Modal onclose={close}>
  <div class="dialog">
    <aside>
      <div class="head muted">Environments</div>
      {#each envs as name (name)}
        <button class="env" class:active={name === current} onclick={() => select(name)}>{name}</button>
      {/each}
      <button class="ghost add" onclick={create}>+ New</button>
      <div class="bottom">
        <button class="ghost add" onclick={importEnv}>Import</button>
      </div>
    </aside>

    <main>
      {#if current}
        <div class="top">
          <span class="title">{current}</span>
          <span>
            <button class="ghost" disabled={dirty} title="Export as Postman environment (secret values are left out)" onclick={exportEnv}>Export</button>
            <button class="ghost danger" onclick={removeEnv}>Delete</button>
          </span>
        </div>
        <div class="grid head muted">
          <span>Variable</span><span>Value</span><span title="Stored in the OS keychain, never written to the file">Secret</span><span></span>
        </div>
        <div class="rows">
          {#each rows as row, i (i)}
            <div class="grid">
              <input class="mono" placeholder="name" spellcheck="false" bind:value={row.name} oninput={keepBlank} />
              {#if row.secret}
                <input class="mono" type="password" placeholder={row.stored ? 'in keychain' : 'value'} bind:value={row.value} oninput={keepBlank} />
              {:else}
                <input class="mono" placeholder="value" spellcheck="false" bind:value={row.value} oninput={keepBlank} />
              {/if}
              <input type="checkbox" bind:checked={row.secret} />
              <button class="ghost danger" disabled={i === rows.length - 1} onclick={() => remove(i)}>×</button>
            </div>
          {/each}
        </div>
      {/if}
      <div class="actions">
        <button class="ghost" onclick={close}>Close</button>
        <button class="primary" disabled={!current || !dirty} onclick={save}>Save</button>
      </div>
    </main>
  </div>
</Modal>

<style>
  .dialog { width: min(860px, 92vw); height: min(560px, 85vh); display: flex; overflow: hidden; }
  aside { width: 180px; border-right: 1px solid var(--border); padding: 10px 6px; display: flex; flex-direction: column; gap: 2px; overflow: auto; }
  .head { font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; padding: 4px 8px; }
  .env { background: none; border: none; text-align: left; }
  .env.active { background: var(--hover); }
  .add { text-align: left; margin-top: 4px; }
  .bottom { margin-top: auto; padding-top: 6px; border-top: 1px solid var(--border); display: flex; flex-direction: column; }
  .bottom .add { margin-top: 0; }
  main { flex: 1; display: flex; flex-direction: column; min-width: 0; padding: 12px 16px; gap: 8px; }
  .top { display: flex; justify-content: space-between; align-items: center; }
  .title { font-weight: 600; font-size: 14px; }
  .grid { display: grid; grid-template-columns: minmax(120px, 1fr) 2fr 52px 28px; gap: 6px; align-items: center; }
  .grid.head { padding: 0; }
  .grid input[type='checkbox'] { justify-self: center; accent-color: var(--accent); }
  .grid button { padding: 0; }
  .rows { flex: 1; overflow: auto; display: flex; flex-direction: column; gap: 4px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: auto; }
</style>
