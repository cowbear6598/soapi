<script lang="ts">
  import { filledRows, type AuthType, type BodyType, type Draft } from './draft'
  import Editor from './Editor.svelte'
  import KeyValue from './KeyValue.svelte'
  import VarInput from './VarInput.svelte'

  // The request editor below the URL bar: params, headers, body and auth.
  let { draft = $bindable() }: { draft: Draft } = $props()

  type Tab = 'params' | 'headers' | 'body' | 'auth'
  // Each pair is [value, label].
  const TABS: [Tab, string][] = [['params', 'Params'], ['headers', 'Headers'], ['body', 'Body'], ['auth', 'Auth']]
  const BODY_TYPES: [BodyType, string][] = [['none', 'none'], ['json', 'json'], ['text', 'text'], ['form', 'form-urlencoded']]
  const AUTH_TYPES: [AuthType, string][] = [['none', 'none'], ['bearer', 'Bearer token'], ['basic', 'Basic']]

  let tab = $state<Tab>('params')
  const badges = $derived<Record<Tab, string | number>>({
    params: filledRows(draft.query) || '',
    headers: filledRows(draft.headers) || '',
    body: draft.bodyType === 'none' ? '' : draft.bodyType,
    auth: draft.authType === 'none' ? '' : draft.authType,
  })

  /** Switching to an empty JSON body seeds an empty object so there is somewhere to type. */
  function setBodyType(type: BodyType) {
    draft.bodyType = type
    if (type === 'json' && !draft.bodyText.trim()) draft.bodyText = '{\n  \n}'
  }
</script>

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
  {:else if tab === 'body'}
    <div class="choices">
      {#each BODY_TYPES as [type, label] (type)}
        <label><input type="radio" checked={draft.bodyType === type} onchange={() => setBodyType(type)} /> {label}</label>
      {/each}
    </div>
    {#if draft.bodyType === 'json' || draft.bodyType === 'text'}
      <div class="body-editor"><Editor bind:value={draft.bodyText} lang={draft.bodyType === 'json' ? 'json' : 'text'} highlightVars /></div>
    {:else if draft.bodyType === 'form'}
      <KeyValue bind:rows={draft.form} keyPlaceholder="field" />
    {/if}
  {:else}
    <div class="choices">
      {#each AUTH_TYPES as [type, label] (type)}
        <label><input type="radio" bind:group={draft.authType} value={type} /> {label}</label>
      {/each}
    </div>
    <div class="auth">
      {#if draft.authType === 'bearer'}
        <VarInput class="mono" placeholder={'{{token}}'} bind:value={draft.token} />
      {:else if draft.authType === 'basic'}
        <VarInput class="mono" placeholder="username" bind:value={draft.username} />
        <input class="mono" type="password" placeholder="password" bind:value={draft.password} />
      {/if}
    </div>
  {/if}
</div>

<style>
  .pane { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; }
  .choices { display: flex; gap: 16px; padding: 10px 12px 4px; color: var(--muted); }
  .choices label { display: flex; align-items: center; gap: 5px; cursor: pointer; }
  .choices input { accent-color: var(--accent); }
  .body-editor { flex: 1; min-height: 0; margin: 6px 12px 10px; border: 1px solid var(--border); border-radius: 5px; overflow: hidden; }
  .auth { display: flex; flex-direction: column; gap: 6px; padding: 10px 12px; max-width: 520px; }
</style>
