<script lang="ts">
  import { onMount } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import { open, save as saveDialog } from '@tauri-apps/plugin-dialog'
  import { api, type CollectionInfo, type ImportReport, type Node, type Request, type Response } from './lib/api'
  import { attempt, confirmWarn } from './lib/dialog'
  import { emptyDraft, filledRows, toDraft, toRequest, type AuthType, type BodyType, type Draft } from './lib/draft'
  import Editor from './lib/Editor.svelte'
  import EnvEditor from './lib/EnvEditor.svelte'
  import KeyValue from './lib/KeyValue.svelte'
  import Modal from './lib/Modal.svelte'
  import Prompt from './lib/Prompt.svelte'
  import ResponseView from './lib/ResponseView.svelte'
  import Tree from './lib/Tree.svelte'

  const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']
  type Tab = 'params' | 'headers' | 'body' | 'auth'
  const TABS: [Tab, string][] = [['params', 'Params'], ['headers', 'Headers'], ['body', 'Body'], ['auth', 'Auth']]
  const BODY_TYPES: [BodyType, string][] = [['none', 'none'], ['json', 'json'], ['text', 'text'], ['form', 'form-urlencoded']]
  const AUTH_TYPES: [AuthType, string][] = [['none', 'none'], ['bearer', 'Bearer token'], ['basic', 'Basic']]

  let root = $state<string | null>(null)
  let collections = $state<CollectionInfo[]>([])
  let menuOpen = $state(false)
  let nodes = $state<Node[]>([])
  let envs = $state<string[]>([])
  let env = $state('')
  const collapsed = new SvelteSet<string>()

  /** Path of the open request file; null means an unsaved scratch request. */
  let current = $state<string | null>(null)
  let draft = $state<Draft>(emptyDraft())
  let saved = $state<Request>(toRequest(emptyDraft()))
  const dirty = $derived(JSON.stringify(toRequest(draft)) !== JSON.stringify(saved))
  let tab = $state<Tab>('params')

  let response = $state<Response | null>(null)
  let sendError = $state<string | null>(null)
  let sending = $state(false)
  let sendSeq = 0

  let toast = $state<string | null>(null)
  let toastTimer: ReturnType<typeof setTimeout> | undefined
  let showEnv = $state(false)
  let importReport = $state<ImportReport | null>(null)
  let prompt = $state<{ title: string; placeholder?: string; resolve: (v: string | null) => void } | null>(null)

  const rootName = $derived(root?.split(/[\\/]/).filter(Boolean).pop() ?? '')
  const currentName = $derived(current?.split('/').pop()?.replace(/\.toml$/, '') ?? 'Untitled')
  const badges = $derived<Record<Tab, string | number>>({
    params: filledRows(draft.query) || '',
    headers: filledRows(draft.headers) || '',
    body: draft.bodyType === 'none' ? '' : draft.bodyType,
    auth: draft.authType === 'none' ? '' : draft.authType,
  })

  function notify(msg: string) {
    toast = msg
    clearTimeout(toastTimer)
    toastTimer = setTimeout(() => (toast = null), 4000)
  }

  const run = (fn: () => Promise<unknown>) => attempt(fn, notify)

  function ask(title: string, placeholder?: string): Promise<string | null> {
    return new Promise((resolve) => (prompt = { title, placeholder, resolve }))
  }

  const guardDirty = async () => !dirty || (await confirmWarn('You have unsaved changes. Discard them?'))

  /** Show a request in the editor; `path` null starts an unsaved scratch request. */
  function loadDraft(path: string | null, req?: Request) {
    current = path
    draft = req ? toDraft(req) : emptyDraft()
    saved = toRequest(draft)
    response = null
    sendError = null
  }

  /** `restoring`: reopening last session's folder, which may have moved since. */
  async function openCollection(path: string, restoring = false) {
    try {
      nodes = await api.openCollection(path)
      root = path
      envs = await api.listEnvironments()
      const lastEnv = localStorage.getItem(`env:${path}`) ?? ''
      env = envs.includes(lastEnv) ? lastEnv : ''
      localStorage.setItem('collection', path)
      loadDraft(null)
    } catch (e) {
      if (restoring) localStorage.removeItem('collection')
      else notify(String(e))
    }
  }

  const loadCollections = () => run(async () => (collections = await api.listCollections()))

  async function switchTo(path: string) {
    menuOpen = false
    if (path !== root && (await guardDirty())) await openCollection(path)
  }

  /** Asks for a name, creates `~/soapi/<name>` and opens it. Returns whether it did. */
  async function createCollection(title = 'Create collection'): Promise<boolean> {
    menuOpen = false
    if (!(await guardDirty())) return false
    const name = await ask(title, 'e.g. shop-api')
    if (!name) return false
    let path = ''
    await run(async () => {
      path = await api.createCollection(name)
    })
    if (!path) return false
    await openCollection(path)
    await loadCollections()
    return root === path
  }

  /** For collections kept elsewhere, such as a cloned git repo. */
  async function openFolder() {
    menuOpen = false
    if (!(await guardDirty())) return
    const path = await open({ directory: true, title: 'Open a collection folder' })
    if (typeof path === 'string') await openCollection(path)
  }

  const refresh = () =>
    run(async () => {
      ;[nodes, envs] = await Promise.all([api.tree(), api.listEnvironments()])
      if (env && !envs.includes(env)) env = ''
    })

  async function importPostman() {
    const picked = await open({
      multiple: true,
      title: 'Import Postman collection or environment',
      filters: [{ name: 'Postman JSON', extensions: ['json'] }],
    })
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : []
    if (!paths.length) return
    if (!root && !(await createCollection('Create collection for the import'))) return
    await run(async () => {
      importReport = await api.importPostman(paths)
      await refresh()
    })
  }

  async function exportCollection() {
    const path = await saveDialog({
      defaultPath: `${rootName}.postman_collection.json`,
      filters: [{ name: 'Postman collection', extensions: ['json'] }],
    })
    if (!path) return
    await run(async () => {
      await api.exportCollection(path)
      notify(`Exported to ${path}`)
    })
  }

  async function select(path: string) {
    if (path === current || !(await guardDirty())) return
    await run(async () => loadDraft(path, await api.loadRequest(path)))
  }

  async function save() {
    if (!root) return notify('Open a collection folder first to save requests.')
    const req = toRequest(draft)
    await run(async () => {
      const isNew = !current
      if (current) {
        await api.saveRequest(current, req)
      } else {
        const name = await ask('Save request as', 'e.g. list users')
        if (!name) return
        current = await api.createRequest('', name, req)
      }
      // The tree shows only names and methods; nothing else needs a reload.
      if (isNew || req.method !== saved.method) nodes = await api.tree()
      saved = req
    })
  }

  async function send() {
    if (!draft.url.trim() || sending) return
    const seq = ++sendSeq
    sending = true
    sendError = null
    try {
      const res = await api.sendRequest(toRequest(draft), env || null)
      if (seq === sendSeq) response = res
    } catch (e) {
      if (seq === sendSeq) {
        sendError = String(e)
        response = null
      }
    } finally {
      if (seq === sendSeq) sending = false
    }
  }

  async function newRequest(folder: string) {
    const name = await ask('New request', 'e.g. create user')
    if (!name) return
    await run(async () => {
      const path = await api.createRequest(folder, name)
      collapsed.delete(folder)
      nodes = await api.tree()
      await select(path)
    })
  }

  async function newFolder(parent: string) {
    const name = await ask('New folder', 'e.g. users')
    if (!name) return
    await run(async () => {
      await api.createFolder(parent, name)
      collapsed.delete(parent)
      nodes = await api.tree()
    })
  }

  async function remove(node: Node) {
    const what = node.kind === 'folder' ? `folder "${node.name}" and everything in it` : `request "${node.name}"`
    if (!(await confirmWarn(`Delete ${what}? This cannot be undone.`))) return
    await run(async () => {
      await api.deleteNode(node.path)
      if (current === node.path || current?.startsWith(node.path + '/')) loadDraft(null)
      nodes = await api.tree()
    })
  }

  async function newScratch() {
    if (await guardDirty()) loadDraft(null)
  }

  const clearCookies = () =>
    run(async () => {
      await api.clearCookies()
      notify('Cookies cleared.')
    })

  function keydown(e: KeyboardEvent) {
    if (!(e.metaKey || e.ctrlKey) || prompt || showEnv || importReport) return
    if (e.key === 's') {
      e.preventDefault()
      save()
    } else if (e.key === 'Enter') {
      e.preventDefault()
      send()
    }
  }

  $effect(() => {
    if (root) localStorage.setItem(`env:${root}`, env)
  })

  /** Switching to an empty JSON body seeds `{}` so there is somewhere to type. */
  function setBodyType(t: BodyType) {
    draft.bodyType = t
    if (t === 'json' && !draft.bodyText.trim()) draft.bodyText = '{\n  \n}'
  }

  onMount(() => {
    loadCollections()
    const last = localStorage.getItem('collection')
    if (last) openCollection(last, true)
  })
</script>

<svelte:window onkeydown={keydown} />

<div class="app">
  <aside class="sidebar">
    <div class="collection">
      <button class="ghost name" title={root ?? ''} onclick={() => (menuOpen = !menuOpen)}>
        <span class="label">{root ? rootName : 'No collection'}</span><span class="caret">▾</span>
      </button>
      {#if menuOpen}
        <div class="menu-backdrop" role="presentation" onclick={() => (menuOpen = false)}></div>
        <div class="menu">
          {#each collections as c (c.path)}
            <button class:active={c.path === root} onclick={() => switchTo(c.path)}>{c.name}</button>
          {/each}
          {#if collections.length}<hr />{/if}
          <button onclick={() => createCollection()}>Create collection…</button>
          <button onclick={openFolder}>Open folder…</button>
        </div>
      {/if}
      {#if root}
        <span class="tools">
          <button class="ghost" title="New request" onclick={() => newRequest('')}>+</button>
          <button class="ghost" title="New folder" onclick={() => newFolder('')}>⊞</button>
          <button class="ghost" title="Reload from disk" onclick={refresh}>↻</button>
        </span>
      {/if}
    </div>

    {#if root}
      <div class="env">
        <select bind:value={env} title="Environment">
          <option value="">No environment</option>
          {#each envs as name (name)}<option value={name}>{name}</option>{/each}
        </select>
        <button class="ghost" title="Edit environments" onclick={() => (showEnv = true)}>⚙</button>
      </div>
    {/if}

    <nav class="tree">
      {#if root}
        {#if nodes.length}
          <Tree {nodes} selected={current} {collapsed} onselect={select} onnewrequest={newRequest} onnewfolder={newFolder} ondelete={remove} />
        {:else}
          <div class="hint muted">Empty collection. Press + to add a request.</div>
        {/if}
      {:else}
        <div class="start">
          <button class="primary" onclick={() => createCollection()}>Create collection</button>
        </div>
      {/if}
    </nav>

    <div class="footer">
      <button class="ghost" title="Import Postman collection / environment JSON" onclick={importPostman}>Import</button>
      <button class="ghost" title="Export as Postman collection JSON" disabled={!root} onclick={exportCollection}>Export</button>
      <span class="spacer"></span>
      <button class="ghost" title="Forget all cookies received in this session" onclick={clearCookies}>Clear cookies</button>
    </div>
  </aside>

  <main>
    <header class="title">
      <span class="name">{currentName}</span>
      {#if !current}<span class="badge muted">scratch</span>{/if}
      {#if dirty && current}<span class="dot" title="Unsaved changes"></span>{/if}
      <span class="spacer"></span>
      <button class="ghost" onclick={newScratch}>New</button>
      <button class="ghost" onclick={save} disabled={!!current && !dirty} title="⌘S">Save</button>
    </header>

    <div class="urlbar">
      <select class="method mono m-{draft.method}" bind:value={draft.method}>
        {#each METHODS as m (m)}<option value={m}>{m}</option>{/each}
      </select>
      <input
        class="url mono"
        spellcheck="false"
        bind:value={draft.url}
        onkeydown={(e) => e.key === 'Enter' && send()}
      />
      <button class="primary" onclick={send} disabled={!draft.url.trim() || sending} title="⌘↵">
        {sending ? 'Sending…' : 'Send'}
      </button>
    </div>

    <section class="request">
      <div class="tabs">
        {#each TABS as [id, label] (id)}
          <button class:active={tab === id} onclick={() => (tab = id)}>
            {label}{#if badges[id]}<span class="count">{badges[id]}</span>{/if}
          </button>
        {/each}
      </div>

      <div class="pane">
        {#if tab === 'params'}
          <KeyValue bind:rows={draft.query} keyPlaceholder="param" />
        {:else if tab === 'headers'}
          <KeyValue bind:rows={draft.headers} keyPlaceholder="Header" />
          <p class="hint muted">Need a cookie? Add a <span class="mono">Cookie</span> header, or send a login request first: cookies it sets are kept for this session.</p>
        {:else if tab === 'body'}
          <div class="choices">
            {#each BODY_TYPES as [t, label] (t)}
              <label><input type="radio" checked={draft.bodyType === t} onchange={() => setBodyType(t)} /> {label}</label>
            {/each}
          </div>
          {#if draft.bodyType === 'json' || draft.bodyType === 'text'}
            <div class="body-editor"><Editor bind:value={draft.bodyText} lang={draft.bodyType === 'json' ? 'json' : 'text'} /></div>
          {:else if draft.bodyType === 'form'}
            <KeyValue bind:rows={draft.form} keyPlaceholder="field" />
          {:else}
            <p class="hint muted">This request has no body.</p>
          {/if}
        {:else}
          <div class="choices">
            {#each AUTH_TYPES as [t, label] (t)}
              <label><input type="radio" bind:group={draft.authType} value={t} /> {label}</label>
            {/each}
          </div>
          <div class="auth">
            {#if draft.authType === 'bearer'}
              <input class="mono" placeholder={'{{token}}'} spellcheck="false" bind:value={draft.token} />
            {:else if draft.authType === 'basic'}
              <input class="mono" placeholder="username" spellcheck="false" bind:value={draft.username} />
              <input class="mono" type="password" placeholder={'password or {{password}}'} bind:value={draft.password} />
            {/if}
          </div>
          {#if draft.authType !== 'none'}
            <p class="hint muted">Tip: use a secret variable like <span class="mono">{'{{token}}'}</span> so the real value stays in the keychain instead of this file.</p>
          {/if}
        {/if}
      </div>
    </section>

    <ResponseView {response} error={sendError} {sending} />
  </main>
</div>

{#if showEnv}
  <EnvEditor
    {envs}
    initial={env}
    {ask}
    onchanged={refresh}
    onclose={() => (showEnv = false)}
    onerror={notify}
  />
{/if}

{#if importReport}
  <Modal onclose={() => (importReport = null)}>
    <div class="dialog report">
      <div class="report-title">Import finished</div>
      <ul>
        {#if importReport.requests}
          <li>{importReport.requests} requests → <span class="mono">{importReport.folders.join(', ')}</span></li>
        {/if}
        {#if importReport.environments.length}
          <li>Environments: <span class="mono">{importReport.environments.join(', ')}</span></li>
        {/if}
        {#if importReport.secrets}<li>{importReport.secrets} values stored in the keychain</li>{/if}
      </ul>
      {#if importReport.warnings.length}
        <ul class="warnings mono">
          {#each importReport.warnings as w, i (i)}<li>{w}</li>{/each}
        </ul>
      {/if}
      <div class="report-actions"><button class="primary" onclick={() => (importReport = null)}>OK</button></div>
    </div>
  </Modal>
{/if}

{#if prompt}
  <Prompt
    title={prompt.title}
    placeholder={prompt.placeholder}
    onresult={(v) => {
      prompt?.resolve(v)
      prompt = null
    }}
  />
{/if}

{#if toast}<div class="toast" role="status">{toast}</div>{/if}

<style>
  .app { display: grid; grid-template-columns: 260px 1fr; height: 100%; }

  .sidebar { background: var(--panel); border-right: 1px solid var(--border); display: flex; flex-direction: column; min-height: 0; }
  .collection { display: flex; align-items: center; padding: 10px 8px 6px; gap: 2px; position: relative; }
  .collection .name { flex: 1; min-width: 0; display: flex; align-items: center; gap: 6px; text-align: left; font-weight: 600; color: var(--text); }
  .collection .label { overflow: hidden; text-overflow: ellipsis; }
  .caret { color: var(--muted); font-size: 10px; }
  .menu-backdrop { position: fixed; inset: 0; z-index: 5; }
  .menu { position: absolute; top: 100%; left: 8px; right: 8px; z-index: 6; display: flex; flex-direction: column; padding: 4px; background: var(--panel-2); border: 1px solid var(--border); border-radius: 6px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4); max-height: 60vh; overflow: auto; }
  .menu button { background: none; border: none; text-align: left; padding: 6px 8px; }
  .menu button.active { color: var(--accent); }
  .menu hr { border: none; border-top: 1px solid var(--border); margin: 4px 0; width: 100%; }
  .start { padding: 16px 14px; }
  .start button { width: 100%; }
  .tools { display: flex; }
  .tools button { padding: 3px 7px; }
  .env { display: flex; gap: 4px; padding: 0 8px 8px; border-bottom: 1px solid var(--border); }
  .env select { flex: 1; }
  .tree { flex: 1; overflow: auto; padding: 6px 0; }
  .hint { padding: 8px 14px; font-size: 12px; margin: 0; }
  .footer { display: flex; gap: 2px; border-top: 1px solid var(--border); padding: 6px; }
  .footer button { font-size: 12px; }

  main { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .title { display: flex; align-items: center; gap: 8px; padding: 8px 12px 0; }
  .title .name { font-weight: 600; font-size: 14px; }
  .badge { font-size: 11px; border: 1px solid var(--border); border-radius: 4px; padding: 0 6px; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--accent); }
  .spacer { flex: 1; }

  .urlbar { display: flex; gap: 6px; padding: 8px 12px; }
  .method { font-weight: 700; width: 104px; }
  .url { flex: 1; font-size: 13px; }
  .urlbar .primary { padding: 5px 20px; }

  .request { height: 42%; min-height: 160px; display: flex; flex-direction: column; border-bottom: 1px solid var(--border); }
  .pane { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; }
  .choices { display: flex; gap: 16px; padding: 10px 12px 4px; color: var(--muted); }
  .choices label { display: flex; align-items: center; gap: 5px; cursor: pointer; }
  .choices input { accent-color: var(--accent); }
  .body-editor { flex: 1; min-height: 0; margin: 6px 12px 10px; border: 1px solid var(--border); border-radius: 5px; overflow: hidden; }
  .auth { display: flex; flex-direction: column; gap: 6px; padding: 10px 12px; max-width: 520px; }

  .report { width: min(640px, 90vw); max-height: 80vh; padding: 16px; display: flex; flex-direction: column; gap: 10px; }
  .report-title { font-weight: 600; }
  .report ul { margin: 0; padding-left: 18px; }
  .report .warnings { flex: 1; overflow: auto; font-size: 12px; color: var(--yellow); background: var(--bg); border: 1px solid var(--border); border-radius: 5px; padding: 8px 8px 8px 24px; user-select: text; -webkit-user-select: text; }
  .report-actions { display: flex; justify-content: flex-end; }
  .toast { position: fixed; bottom: 16px; right: 16px; max-width: 480px; background: var(--panel-2); border: 1px solid var(--border); border-left: 3px solid var(--accent); padding: 10px 14px; border-radius: 6px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4); z-index: 30; white-space: pre-wrap; }
</style>
