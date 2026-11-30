<script lang="ts">
  import type { Response } from './api'
  import Editor from './Editor.svelte'

  let { response, error, sending }: { response: Response | null; error: string | null; sending: boolean } = $props()

  let tab = $state<'body' | 'headers'>('body')

  const statusClass = (s: number) => (s < 300 ? 'ok' : s < 400 ? 'redirect' : s < 500 ? 'client' : 'server')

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
    </div>
    <div class="meta">
      {#if sending}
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
    {#if error && !sending}
      <div class="error mono">{error}</div>
    {:else if !response}
      <div class="empty muted">{sending ? '' : 'Send a request to see the response.  ⌘↵'}</div>
    {:else if tab === 'body'}
      {#if response.binary}<div class="note muted">Body is not valid UTF-8; shown lossily.</div>{/if}
      <Editor value={response.body} readonly lang={response.json ? 'json' : 'text'} />
    {:else}
      <table class="headers mono">
        <tbody>
          {#each response.headers as [k, v], i (i)}
            <tr><td class="k">{k}</td><td class="v">{v}</td></tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
</section>

<style>
  .response { display: flex; flex-direction: column; min-height: 0; flex: 1; }
  .bar { display: flex; justify-content: space-between; align-items: center; border-bottom: 1px solid var(--border); padding-right: 12px; }
  .bar .tabs { border-bottom: none; }
  .meta { display: flex; align-items: center; gap: 14px; font-size: 12px; }
  .status { font-weight: 600; }
  .status.ok { color: var(--green); }
  .status.redirect { color: var(--blue); }
  .status.client { color: var(--yellow); }
  .status.server { color: var(--red); }
  .content { flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: auto; }
  .empty { margin: auto; }
  .error { margin: 16px; padding: 12px; border: 1px solid rgba(240, 113, 120, 0.35); background: rgba(240, 113, 120, 0.08); border-radius: 6px; color: var(--red); white-space: pre-wrap; user-select: text; -webkit-user-select: text; }
  .note { padding: 6px 12px; font-size: 12px; }
  .headers { border-collapse: collapse; margin: 8px 12px; font-size: 12px; user-select: text; -webkit-user-select: text; }
  .headers td { padding: 4px 16px 4px 0; vertical-align: top; border-bottom: 1px solid var(--panel-2); }
  .headers .k { color: var(--blue); white-space: nowrap; }
  .headers .v { word-break: break-all; }
</style>
