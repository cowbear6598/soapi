<script lang="ts">
  import { statusClass, type Exchange, type LogEntry } from './api'
  import Console from './Console.svelte'
  import Editor from './Editor.svelte'
  import Headers from './Headers.svelte'

  let {
    exchange,
    sending,
    log,
    onclearlog,
  }: { exchange: Exchange | null; sending: boolean; log: LogEntry[]; onclearlog: () => void } = $props()

  let tab = $state<'body' | 'headers' | 'console'>('body')
  const response = $derived(exchange?.response)
  // The script's output is often what explains a failed send (a URL it built, say).
  const error = $derived(
    exchange?.error && exchange.error + (exchange.logs.length ? `\n\nconsole:\n${exchange.logs.join('\n')}` : ''),
  )

  function size(n: number) {
    if (n < 1024) return `${n} B`
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
    return `${(n / 1024 / 1024).toFixed(2)} MB`
  }

  let copied = $state(false)
  async function copy() {
    await navigator.clipboard.writeText(response!.body)
    copied = true
    setTimeout(() => (copied = false), 1200)
  }
</script>

<section class="response">
  <div class="bar">
    <div class="tabs">
      <button class:active={tab === 'body'} onclick={() => (tab = 'body')}>Body</button>
      <button class:active={tab === 'headers'} onclick={() => (tab = 'headers')}>
        Headers{#if response}<span class="count">{response.headers.length}</span>{/if}
      </button>
      <button class:active={tab === 'console'} onclick={() => (tab = 'console')}>
        Console{#if log.length}<span class="count">{log.length}</span>{/if}
      </button>
    </div>
    <div class="meta">
      {#if tab === 'console'}
        {#if log.length}<button class="ghost" onclick={onclearlog}>Clear</button>{/if}
      {:else if sending}
        <span class="muted">Sending…</span>
      {:else if response}
        <span class="status mono {statusClass(response.status)}">{response.status} {response.status_text}</span>
        <span class="muted mono">{response.elapsed_ms} ms</span>
        <span class="muted mono">{size(response.size)}</span>
        {#if tab === 'body'}<button class="ghost" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>{/if}
      {/if}
    </div>
  </div>

  <div class="content">
    {#if tab === 'console'}
      <Console entries={log} />
    {:else if error && !sending}
      <div class="error mono">{error}</div>
    {/if}
    {#if response}
      <!-- Kept mounted on the other tabs so a large body isn't re-parsed and keeps its scroll;
           a fresh editor per response, so the old cursor and scroll don't carry over. -->
      {#key response}
        <div class="body" class:hidden={tab !== 'body'}>
          {#if response.binary}<div class="note muted">Body is not valid UTF-8; shown lossily.</div>{/if}
          <Editor value={response.body} readonly links lang={response.json ? 'json' : 'text'} />
        </div>
      {/key}
      {#if tab === 'headers'}<div class="headers"><Headers rows={response.headers} /></div>{/if}
    {/if}
  </div>
</section>

<style>
  .response { display: flex; flex-direction: column; min-height: 0; flex: 1; }
  .bar { display: flex; justify-content: space-between; align-items: center; border-bottom: 1px solid var(--border); padding-right: 12px; }
  .bar .tabs { border-bottom: none; }
  .meta { display: flex; align-items: center; gap: 14px; font-size: 12px; }
  .content { flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: auto; }
  .error { margin: 16px; padding: 12px; border: 1px solid rgba(240, 113, 120, 0.35); background: rgba(240, 113, 120, 0.08); border-radius: 6px; color: var(--red); white-space: pre-wrap; user-select: text; -webkit-user-select: text; }
  .body { display: contents; }
  .body.hidden { display: none; }
  .note { padding: 6px 12px; font-size: 12px; }
  .headers { padding: 8px 12px; }
</style>
