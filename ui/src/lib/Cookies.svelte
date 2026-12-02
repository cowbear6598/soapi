<script lang="ts">
  import { api, type Cookie } from './api'
  import { attempt } from './dialog'
  import Popover from './Popover.svelte'

  /** Bump after anything that may have changed the jar (a send, opening a collection). */
  let { version, onerror }: { version: number; onerror: (msg: string) => void } = $props()

  let open = $state(false)
  let cookies = $state.raw<Cookie[]>([])

  /** Runs `change` on the jar, then shows the jar as it now is. */
  const update = (change?: () => Promise<unknown>) =>
    attempt(async () => {
      await change?.()
      cookies = await api.listCookies()
    }, onerror)

  $effect(() => {
    void version
    update()
  })

  // The list arrives sorted by domain, so the groups come out in order.
  const byDomain = $derived.by(() => {
    const groups = new Map<string, Cookie[]>()
    for (const c of cookies) {
      const group = groups.get(c.domain)
      if (group) group.push(c)
      else groups.set(c.domain, [c])
    }
    return [...groups]
  })

  const expiry = (c: Cookie) => (c.expires === null ? 'session' : new Date(c.expires * 1000).toLocaleString())
</script>

<Popover bind:open alignRight>
  {#snippet trigger()}
    <button title="Cookies received in this session" onclick={() => (open = !open)}>
      Cookies{#if cookies.length}<span class="count">{cookies.length}</span>{/if}
    </button>
  {/snippet}
  <div class="panel">
    <div class="head">
      <span class="title">Cookies</span>
      <button class="clear danger" disabled={!cookies.length} onclick={() => update(api.clearCookies)}>Clear all</button>
    </div>
    {#if !cookies.length}
      <p class="empty muted">No cookies. Cookies that responses set are sent on later requests until you clear them, switch collections or quit.</p>
    {:else}
      <div class="list">
        {#each byDomain as [domain, list] (domain)}
          <div class="domain mono">{domain || '(no domain)'}</div>
          {#each list as c (`${c.path}\n${c.name}`)}
            <div class="cookie">
              <div class="main">
                <span class="name mono">{c.name}</span>
                <span class="value mono" title={c.value}>{c.value}</span>
              </div>
              <div class="meta muted">
                {c.path} · {expiry(c)}{c.secure ? ' · Secure' : ''}{c.http_only ? ' · HttpOnly' : ''}
              </div>
              <button class="remove" title="Delete cookie" onclick={() => update(() => api.deleteCookie(c))}>×</button>
            </div>
          {/each}
        {/each}
      </div>
    {/if}
  </div>
</Popover>

<style>
  .panel { width: 440px; max-width: calc(100vw - 40px); display: flex; flex-direction: column; min-height: 0; }
  .head { display: flex; align-items: center; justify-content: space-between; padding: 4px 6px 6px 8px; }
  .title { font-weight: 600; }
  .panel .clear { font-size: 12px; padding: 3px 8px; color: var(--muted); }
  .empty { margin: 4px 8px 8px; font-size: 12px; white-space: normal; }
  .list { display: flex; flex-direction: column; }
  .domain { font-size: 11px; color: var(--blue); padding: 8px 8px 2px; border-top: 1px solid var(--border); }
  .cookie { position: relative; padding: 4px 28px 4px 8px; border-radius: 4px; }
  .cookie:hover { background: var(--hover); }
  .main { display: flex; gap: 8px; font-size: 12px; min-width: 0; }
  .name { color: var(--text); flex-shrink: 0; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .value { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--green); user-select: text; -webkit-user-select: text; }
  .meta { font-size: 11px; }
  .panel .remove { position: absolute; top: 4px; right: 4px; padding: 0 6px; color: var(--faint); visibility: hidden; }
  .cookie:hover .remove { visibility: visible; }
  .panel .remove:hover { color: var(--red); }
</style>
