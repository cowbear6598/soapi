<script lang="ts">
  import { onMount } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import { open, save as saveDialog } from '@tauri-apps/plugin-dialog'
  import { relaunch } from '@tauri-apps/plugin-process'
  import { check } from '@tauri-apps/plugin-updater'
  import { api, type CollectionInfo, type Exchange, type ImportReport, type LogEntry, type Node, type Request } from './lib/api'
  import { attempt, choose, confirmWarn, pickJsonFiles } from './lib/dialog'
  import { emptyDraft, toDraft, toRequest, type Draft } from './lib/draft'
  import EnvEditor from './lib/EnvEditor.svelte'
  import ContextMenu from './lib/ContextMenu.svelte'
  import Cookies from './lib/Cookies.svelte'
  import Icon from './lib/Icon.svelte'
  import ImportReportDialog from './lib/ImportReportDialog.svelte'
  import Popover from './lib/Popover.svelte'
  import Prompt from './lib/Prompt.svelte'
  import RequestTabs from './lib/RequestTabs.svelte'
  import RenameInput from './lib/RenameInput.svelte'
  import Resizer from './lib/Resizer.svelte'
  import ResponseView from './lib/ResponseView.svelte'
  import Select from './lib/Select.svelte'
  import Tree, { type TreeOps } from './lib/Tree.svelte'
  import VarInput from './lib/VarInput.svelte'
  import { vars } from './lib/vars.svelte'
  import { displayName, isWithin, parentOf, removeNode, renameNode, setChildren, setMethod } from './lib/tree'
  import { drag, endDrag } from './lib/drag.svelte'

  const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']

  let root = $state<string | null>(null)
  let collections = $state<CollectionInfo[]>([])
  let menuOpen = $state(false)
  let nodes = $state<Node[]>([])
  let envs = $state<string[]>([])
  let env = $state('')
  const collapsed = new SvelteSet<string>()

  const SIDEBAR_DEFAULT = 260
  const SIDEBAR_MIN = 200
  const SIDEBAR_MAX = 640
  const MAIN_MIN_WIDTH = 400
  // Same as the CSS min-height / max-height on .request.
  const REQUEST_MIN = 120
  const RESPONSE_MIN = 200

  const savedNumber = (key: string) => Number(localStorage.getItem(key)) || null
  const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(max, value))
  let sidebarWidth = $state(savedNumber('sidebarWidth') ?? SIDEBAR_DEFAULT)
  /** Pixel height of the request pane; null keeps the default share of the window. */
  let requestHeight = $state<number | null>(savedNumber('requestHeight'))
  let mainEl: HTMLElement
  let requestEl: HTMLElement

  const resizeSidebar = (x: number) =>
    (sidebarWidth = clamp(Math.round(x), SIDEBAR_MIN, Math.min(SIDEBAR_MAX, window.innerWidth - MAIN_MIN_WIDTH)))
  const resizeRequest = (y: number) =>
    (requestHeight = clamp(Math.round(y - requestEl.getBoundingClientRect().top), REQUEST_MIN, mainEl.clientHeight - RESPONSE_MIN))
  const persistSizes = () => {
    localStorage.setItem('sidebarWidth', String(sidebarWidth))
    if (requestHeight) localStorage.setItem('requestHeight', String(requestHeight))
  }

  /** Path of the open request file; null means an unsaved scratch request. */
  let current = $state<string | null>(null)
  let draft = $state<Draft>(emptyDraft())
  // `saved`, `exchange`, `log` and `importReport` are only ever replaced whole, so `$state.raw`
  // skips the deep change-tracking that `$state` would add to every nested value.
  let saved = $state.raw<Request>(toRequest(emptyDraft()))
  // `saved` changes rarely, so its JSON is kept instead of rebuilt on every keystroke.
  const savedJson = $derived(JSON.stringify(saved))
  const dirty = $derived(JSON.stringify(toRequest(draft)) !== savedJson)

  /** The last send of the open request. */
  let exchange = $state.raw<Exchange | null>(null)
  let sending = $state(false)
  /** Counts sends, so an answer to an older send can't replace a newer one. */
  let sendSeq = 0
  let cookieVersion = $state(0)
  /** Every send this session, oldest first; in memory only, since it holds resolved secrets. */
  let log = $state.raw<LogEntry[]>([])
  const LOG_MAX = 200
  const LOG_BODY_MAX = 100_000
  // Bodies are cut for the log, so 200 large ones don't stay in memory.
  const cut = <T extends { body: string | null }>(part: T): T =>
    part.body && part.body.length > LOG_BODY_MAX ? { ...part, body: part.body.slice(0, LOG_BODY_MAX) + '\n… truncated' } : part

  function record(name: string, request: Request, { logs, sent, response, error }: Exchange) {
    const entry: LogEntry = {
      at: new Date(),
      name,
      method: sent?.method ?? request.method,
      url: sent?.url ?? request.url,
      logs,
      sent: sent && cut(sent),
      response: response && cut(response),
      error,
    }
    log = [...log, entry].slice(-LOG_MAX)
  }

  let toast = $state<string | null>(null)
  let toastTimer: ReturnType<typeof setTimeout> | undefined
  let showEnv = $state(false)
  let importReport = $state.raw<ImportReport | null>(null)
  let prompt = $state<{ title: string; placeholder?: string; resolve: (v: string | null) => void } | null>(null)
  let contextMenu = $state<{ x: number; y: number; node: Node } | null>(null)
  let renaming = $state<{ path: string; where: 'tree' | 'title' } | null>(null)

  // Last folder name of the path; splits on both / and \ for Windows.
  const rootName = $derived(root?.split(/[\\/]/).filter(Boolean).pop() ?? '')
  const currentName = $derived(current ? displayName(current) : 'Untitled')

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

  function loadDraft(path: string | null, req?: Request) {
    current = path
    draft = req ? toDraft(req) : emptyDraft()
    saved = toRequest(draft)
    exchange = null
  }

  /** `restoring`: reopening last session's folder, which may have moved since. */
  async function openCollection(path: string, restoring = false) {
    try {
      let opened = await api.openCollection(path)
      if (opened.status === 'shared_id') {
        const share = await choose(
          `This collection has the same id as\n${opened.other}\n\nOnly share keychain secrets if it is your own copy of that collection.`,
          'Share secrets',
          'Give it its own id',
        )
        opened = await api.openCollection(path, share ? 'share' : 'new_id')
      }
      if (opened.status !== 'opened') return
      ;({ tree: nodes, envs } = opened)
      root = path
      const lastEnv = localStorage.getItem(`env:${path}`) ?? ''
      env = envs.includes(lastEnv) ? lastEnv : ''
      localStorage.setItem('collection', path)
      loadDraft(null)
      cookieVersion++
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

  /** Asks for a name, creates `~/Documents/soapi/<name>` and opens it. */
  async function createCollection() {
    menuOpen = false
    if (!(await guardDirty())) return
    const name = await ask('Create collection', 'e.g. shop-api')
    if (!name) return
    let path = ''
    await run(async () => {
      path = await api.createCollection(name)
    })
    if (!path) return
    await openCollection(path)
    await loadCollections()
  }

  /** For collections kept elsewhere, such as a cloned git repo. */
  async function openFolder() {
    menuOpen = false
    if (!(await guardDirty())) return
    const path = await open({ directory: true, title: 'Open a collection folder' })
    if (typeof path === 'string') await openCollection(path)
  }

  async function showEnvs(list: string[]) {
    envs = list
    if (env && !envs.includes(env)) env = ''
    await loadVarNames()
  }

  const refresh = () =>
    run(async () => {
      const [tree, list] = await Promise.all([api.tree(), api.listEnvironments()])
      nodes = tree
      await showEnvs(list)
    })

  /** Only the environments changed, so the (possibly large) request tree is left alone. */
  const refreshEnvs = () => run(async () => showEnvs(await api.listEnvironments()))

  async function importPostman() {
    const paths = await pickJsonFiles('Import Postman collection or environment')
    if (!paths.length) return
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
      const method = req.method.toUpperCase()
      if (current) {
        await api.saveRequest(current, req)
        setMethod(nodes, current, method)
      } else {
        const name = await ask('Save request as', 'e.g. list users')
        if (!name) return
        current = await api.createRequest('', name, req)
        await reloadFolder('')
      }
      saved = req
    })
  }

  async function send() {
    if (!draft.url.trim() || sending) return
    const seq = ++sendSeq
    sending = true
    const request = toRequest(draft)
    const name = currentName
    try {
      // A rejection means it failed before the request was even prepared (the collection went away, say).
      const result = await api
        .sendRequest(request, env || null)
        .catch((e): Exchange => ({ logs: [], sent: null, error: String(e) }))
      record(name, request, result)
      if (seq === sendSeq) exchange = result
    } finally {
      if (seq === sendSeq) sending = false
      cookieVersion++
    }
  }

  async function newRequest(folder: string) {
    const name = await ask('New request', 'e.g. create user')
    if (!name) return
    await run(async () => {
      const path = await api.createRequest(folder, name)
      collapsed.delete(folder)
      await reloadFolder(folder)
      await select(path)
    })
  }

  async function duplicate(node: Node) {
    await run(async () => {
      const copy = await api.duplicateRequest(node.path)
      await reloadFolder(parentOf(node.path))
      await select(copy)
    })
  }

  async function newFolder(parent: string) {
    const name = await ask('New folder', 'e.g. users')
    if (!name) return
    await run(async () => {
      await api.createFolder(parent, name)
      await reloadFolder(parent)
      collapsed.delete(parent)
    })
  }

  // New and moved items land wherever the folder's order file puts them, so re-list that folder.
  const reloadFolder = async (folder: string) => setChildren(nodes, folder, await api.tree(folder))

  /** Point the open request and collapsed folders at `from`'s new path. */
  function rebasePaths(from: string, to: string) {
    const movePath = (path: string) => (isWithin(path, from) ? to + path.slice(from.length) : path)
    if (current) current = movePath(current)
    // A set can't rename its items: take the old paths out, then put the new ones in.
    const moved = [...collapsed].filter((path) => isWithin(path, from))
    for (const path of moved) collapsed.delete(path)
    for (const path of moved) collapsed.add(movePath(path))
  }

  async function move(from: string, folder: string, anchor: string | null, after: boolean) {
    await run(async () => {
      const to = await api.moveNode(from, folder, anchor, after)
      rebasePaths(from, to)
      if (folder) collapsed.delete(folder)
      const children = await api.tree(folder)
      removeNode(nodes, from)
      setChildren(nodes, folder, children)
    })
  }

  function treeDragover(e: DragEvent) {
    if (!drag.path) return
    e.preventDefault()
    drag.target = null
  }

  /** Dropped on empty space below the tree: last at the top level. */
  function treeDrop(e: DragEvent) {
    e.preventDefault()
    const from = drag.path
    endDrag()
    if (from) move(from, '', null, false)
  }

  async function rename(path: string, name: string | null) {
    renaming = null
    if (!name) return
    await run(async () => {
      const to = await api.renameNode(path, name)
      rebasePaths(path, to)
      renameNode(nodes, path, to)
    })
  }

  const ops: TreeOps = {
    select,
    newRequest,
    newFolder,
    remove,
    move,
    rename,
    context: (e, node) => (contextMenu = { x: e.clientX, y: e.clientY, node }),
  }

  async function remove(node: Node) {
    const what = node.kind === 'folder' ? `folder "${node.name}" and everything in it` : `request "${node.name}"`
    if (!(await confirmWarn(`Delete ${what}? This cannot be undone.`))) return
    await run(async () => {
      await api.deleteNode(node.path)
      if (current && isWithin(current, node.path)) loadDraft(null)
      removeNode(nodes, node.path)
    })
  }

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

  const SECRET_MASK = '••••••'
  /** Counts loads, so an older, slower load can't overwrite a newer one. */
  let varsSeq = 0
  /** Names the selected environment defines; a secret counts only if it has a value here. */
  let envVars = $state.raw(new Map<string, string>())
  async function loadVarNames() {
    const seq = ++varsSeq
    const rows = env ? await api.loadEnvironment(env).catch(() => []) : []
    if (seq !== varsSeq) return
    const known = new Map<string, string>()
    for (const row of rows) {
      if (!row.name || (row.secret && !row.stored)) continue
      known.set(row.name, row.secret ? SECRET_MASK : row.value)
    }
    envVars = known
  }

  // `….set('name', …)` calls in the pre-request script, so `{{name}}` isn't shown as undefined.
  // Kept as one string so typing elsewhere in the script doesn't recolour every editor.
  const SCRIPT_SET_RE = /\bvars\.set\(\s*(['"`])([^'"`]+)\1/g
  const scriptVarNames = $derived([...new Set([...draft.preRequest.matchAll(SCRIPT_SET_RE)].map((m) => m[2]))].join('\n'))

  $effect(() => {
    const known = new Map(envVars)
    for (const name of scriptVarNames.split('\n')) if (name) known.set(name, 'set by pre-request')
    vars.known = known
  })

  // Reload the names whenever the environment or the collection changes.
  $effect(() => {
    void env
    void root
    loadVarNames()
  })


  /** Offers the newest GitHub release; dev builds skip it so they never replace themselves. */
  async function checkForUpdate() {
    const update = await check().catch(() => null)
    if (!update) return
    const wantsUpdate = await choose(`soapi ${update.version} is available (you have ${update.currentVersion}).`, 'Update and restart', 'Later')
    if (!wantsUpdate || !(await guardDirty())) return
    notify('Downloading update…')
    await run(async () => {
      await update.downloadAndInstall()
      await relaunch()
    })
  }

  onMount(() => {
    if (import.meta.env.PROD) checkForUpdate()
    loadCollections()
    const last = localStorage.getItem('collection')
    if (last) openCollection(last, true)
  })
</script>

<svelte:window onkeydown={keydown} />

<div class="app" style:grid-template-columns="{sidebarWidth}px 1fr">
  <aside class="sidebar">
    <Resizer axis="x" ondrag={resizeSidebar} onend={persistSizes} />
    <div class="collection">
      <Popover bind:open={menuOpen} grow>
        {#snippet trigger()}
          <button class="ghost name" title={root ?? ''} onclick={() => (menuOpen = !menuOpen)}>
            <span class="label">{root ? rootName : 'No collection'}</span>
            <svg class="caret" viewBox="0 0 10 6" aria-hidden="true"><path d="M1 1l4 4 4-4" /></svg>
          </button>
        {/snippet}
        {#each collections as c (c.path)}
          <button class:selected={c.path === root} onclick={() => switchTo(c.path)}>{c.name}</button>
        {/each}
        {#if collections.length}<hr />{/if}
        <button onclick={createCollection}>Create collection…</button>
        <button onclick={openFolder}>Open folder…</button>
      </Popover>
      {#if root}
        <span class="tools">
          <button class="ghost" title="New request" onclick={() => newRequest('')}><Icon name="plus" /></button>
          <button class="ghost" title="New folder" onclick={() => newFolder('')}><Icon name="folder-plus" /></button>
          <button class="ghost" title="Reload from disk" onclick={refresh}><Icon name="refresh" /></button>
        </span>
      {/if}
    </div>

    {#if root}
      <div class="env">
        <Select bind:value={env} options={['', ...envs]} label={(name) => name || 'No environment'} grow />
        <button class="ghost" title="Edit environments" onclick={() => (showEnv = true)}><Icon name="sliders" /></button>
      </div>
    {/if}

    <nav class="tree" ondragover={treeDragover} ondrop={treeDrop}>
      {#if root}
        <Tree
          {nodes}
          selected={current}
          {collapsed}
          renaming={renaming?.where === 'tree' ? renaming.path : null}
          {ops}
        />
      {:else}
        <div class="start">
          <button class="primary" onclick={createCollection}>Create collection</button>
        </div>
      {/if}
    </nav>

    {#if root}
      <div class="footer">
        <button class="ghost" title="Import Postman collection / environment JSON" onclick={importPostman}>Import</button>
        <button class="ghost" title="Export as Postman collection JSON" onclick={exportCollection}>Export</button>
      </div>
    {/if}
  </aside>

  <main bind:this={mainEl}>
    <header class="title">
      {#if current && renaming?.where === 'title' && renaming.path === current}
        <RenameInput value={currentName} onfinish={(n) => rename(renaming!.path, n)} />
      {:else if current}
        <button class="ghost name" class:dirty onclick={() => current && (renaming = { path: current, where: 'title' })}>
          {currentName}{dirty ? ' *' : ''}
        </button>
      {:else}
        <span class="name">{currentName}</span>
      {/if}
      {#if !current}<span class="badge muted">scratch</span>{/if}
    </header>

    <div class="urlbar">
      <div class="method">
        <Select bind:value={draft.method} options={METHODS} optionClass={(m) => `mono strong m-${m}`} grow />
      </div>
      <div class="url">
        <VarInput class="mono" bind:value={draft.url} onenter={send} />
      </div>
      <button class="primary" onclick={send} disabled={!draft.url.trim() || sending} title="⌘↵">
        {sending ? 'Sending…' : 'Send'}
      </button>
    </div>

    <section class="request" bind:this={requestEl} style:height={requestHeight ? `${requestHeight}px` : null}>
      <Resizer axis="y" ondrag={resizeRequest} onend={persistSizes} />
      <RequestTabs bind:draft>
        {#snippet actions()}<Cookies version={cookieVersion} onerror={notify} />{/snippet}
      </RequestTabs>
    </section>

    <ResponseView {exchange} {sending} {log} onclearlog={() => (log = [])} />
  </main>
</div>

{#if showEnv}
  <EnvEditor
    {envs}
    initial={env}
    {ask}
    onchanged={refreshEnvs}
    onsaved={loadVarNames}
    onclose={() => (showEnv = false)}
    onerror={notify}
  />
{/if}

{#if importReport}
  <ImportReportDialog report={importReport} onclose={() => (importReport = null)} />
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

{#if contextMenu}
  {@const node = contextMenu.node}
  <ContextMenu x={contextMenu.x} y={contextMenu.y} onclose={() => (contextMenu = null)}>
    {#if node.kind === 'folder'}
      <button onclick={() => newRequest(node.path)}>New request</button>
      <button onclick={() => newFolder(node.path)}>New folder</button>
      <hr />
    {:else}
      <button onclick={() => duplicate(node)}>Duplicate</button>
    {/if}
    <button onclick={() => (renaming = { path: node.path, where: 'tree' })}>Rename</button>
    <button class="danger" onclick={() => remove(node)}>Delete</button>
  </ContextMenu>
{/if}

{#if toast}<div class="toast" role="status">{toast}</div>{/if}

<style>
  .app { display: grid; grid-template-columns: 260px 1fr; height: 100%; }

  .sidebar { position: relative; background: var(--panel); border-right: 1px solid var(--border); display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .collection { display: flex; align-items: center; padding: 10px 8px 6px; gap: 2px; position: relative; }
  .collection .name { flex: 1; min-width: 0; display: flex; align-items: center; gap: 6px; text-align: left; font-weight: 600; color: var(--text); }
  .collection .label { overflow: hidden; text-overflow: ellipsis; }
  .caret { width: 10px; height: 6px; flex-shrink: 0; fill: none; stroke: var(--muted); stroke-width: 1.5; }
  .start { padding: 16px 14px; }
  .start button { width: 100%; }
  .tools { display: flex; }
  .tools button, .env button { padding: 5px; }
  .env { display: flex; gap: 4px; padding: 0 8px 8px; border-bottom: 1px solid var(--border); }
  .tree { flex: 1; overflow: auto; padding: 6px 0; }
  .footer { display: flex; gap: 2px; border-top: 1px solid var(--border); padding: 6px; }
  .footer button { font-size: 12px; }

  main { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .title { display: flex; align-items: center; gap: 8px; padding: 8px 12px 0; min-height: 34px; }
  .title .name { font-weight: 600; font-size: 14px; padding: 2px 4px; margin-left: -4px; color: var(--text); }
  .title :global(.rename) { flex: 0 1 360px; font-weight: 600; font-size: 14px; }
  .badge { font-size: 11px; border: 1px solid var(--border); border-radius: 4px; padding: 0 6px; }
  .title .dirty { color: var(--red); }

  .urlbar { display: flex; gap: 6px; padding: 8px 12px; }
  .method { width: 104px; display: flex; }
  .url { flex: 1; display: flex; min-width: 0; }
  .urlbar .primary { padding: 5px 20px; }

  .request { position: relative; height: 42%; min-height: 120px; max-height: calc(100% - 200px); flex-shrink: 0; display: flex; flex-direction: column; border-bottom: 1px solid var(--border); }

  .toast { position: fixed; bottom: 16px; right: 16px; max-width: 480px; background: var(--panel-2); border: 1px solid var(--border); border-left: 3px solid var(--accent); padding: 10px 14px; border-radius: 6px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4); z-index: 30; white-space: pre-wrap; }
</style>
