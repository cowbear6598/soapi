<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity'
  import { statusClass, type LogEntry } from './api'
  import Headers from './Headers.svelte'

  let { entries }: { entries: LogEntry[] } = $props()

  // Details are only built for the entries someone opened: a body can be 100 KB of text.
  const opened = new SvelteSet<LogEntry>()

  let el: HTMLElement
  // Follow the newest entry, like a terminal.
  $effect(() => {
    void entries.length
    el.scrollTop = el.scrollHeight
  })

  const time = (d: Date) => d.toLocaleTimeString([], { hour12: false })
</script>

{#snippet section(title: string, rows: [string, string][] | undefined, text: string | null | undefined)}
  {#if rows?.length}
    <div class="title">{title} headers</div>
    <Headers {rows} />
  {/if}
  {#if text}
    <div class="title">{title} body</div>
    <pre>{text}</pre>
  {/if}
{/snippet}

<div class="console mono" bind:this={el}>
  {#if !entries.length}<div class="empty muted">Every request you send is logged here.</div>{/if}
  {#each entries as e (e)}
    <details ontoggle={(event) => (event.currentTarget.open ? opened.add(e) : opened.delete(e))}>
      <summary>
        <span class="muted">{time(e.at)}</span>
        <span class="strong m-{e.method}">{e.method}</span>
        <span class="url">{e.url}</span>
        {#if e.response}
          <span class="status {statusClass(e.response.status)}">{e.response.status}</span>
          <span class="muted">{e.response.elapsed_ms} ms</span>
        {:else}
          <span class="status server">failed</span>
        {/if}
      </summary>
      {#if opened.has(e)}
        <div class="detail">
          <div class="muted">{e.name}</div>
          {@render section('Request', e.sent?.headers, e.sent?.body)}
          {@render section('Response', e.response?.headers, e.response?.body)}
        </div>
      {/if}
    </details>
    {#each e.logs as line}
      <pre class="line">{line}</pre>
    {/each}
    {#if e.error}<pre class="line error">{e.error}</pre>{/if}
  {/each}
</div>

<style>
  .console { flex: 1; min-height: 0; overflow: auto; padding: 6px 12px; font-size: 12px; word-break: break-all; user-select: text; -webkit-user-select: text; }
  .empty { font-family: var(--sans); padding: 6px 0; }
  summary { display: flex; gap: 10px; padding: 2px 0; cursor: pointer; white-space: nowrap; }
  summary::before { content: '▸'; color: var(--faint); }
  details[open] > summary::before { content: '▾'; }
  .url { overflow: hidden; text-overflow: ellipsis; }
  details[open] .url { white-space: normal; }
  .detail { margin: 2px 0 8px 18px; padding-left: 10px; border-left: 1px solid var(--border); }
  .title { color: var(--faint); margin-top: 6px; }
  pre { margin: 0; font: inherit; white-space: pre-wrap; }
  .line { padding-left: 18px; color: var(--muted); }
  .line.error { color: var(--red); }
</style>
