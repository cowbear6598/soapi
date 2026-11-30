<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { segments, vars } from './vars.svelte'

  // A text input that colours `{{var}}`. The input's own text is transparent;
  // a layer on top draws the same text with colours and follows its scroll.
  let { value = $bindable(''), class: cls = '', ...rest }: HTMLInputAttributes & { value?: string } = $props()

  let input: HTMLInputElement
  let layer: HTMLDivElement
  const parts = $derived(segments(value ?? '', vars.names))

  const sync = () => requestAnimationFrame(() => layer && (layer.scrollLeft = input.scrollLeft))
</script>

<div class="var-input">
  <input
    bind:this={input}
    bind:value
    class={cls}
    spellcheck="false"
    {...rest}
    onscroll={sync}
    onkeyup={sync}
    onclick={sync}
    onselect={sync}
    oninputcapture={sync}
  />
  <!-- Kept on one line: the layer uses white-space: pre, so markup whitespace would show. -->
  <div class="layer {cls}" bind:this={layer} aria-hidden="true">{#each parts as p, i (i)}{#if p.known === undefined}{p.text}{:else}<span class={p.known ? 'ok' : 'missing'}>{p.text}</span>{/if}{/each}</div>
</div>

<style>
  .var-input { position: relative; display: flex; flex: 1; min-width: 0; }
  input { flex: 1; color: transparent; caret-color: var(--text); }
  .layer {
    position: absolute; inset: 0; pointer-events: none;
    display: flex; align-items: center; white-space: pre; overflow: hidden;
    padding: 5px 8px; border: 1px solid transparent; color: var(--text);
  }
  .ok { color: var(--green); }
  .missing { color: var(--red); }
</style>
