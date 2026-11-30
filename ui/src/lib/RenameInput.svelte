<script lang="ts">
  import { untrack } from 'svelte'

  /** Enter or leaving the field commits; Escape, an empty or unchanged name gives `null`. */
  let { value, onfinish }: { value: string; onfinish: (name: string | null) => void } = $props()

  let text = $state(untrack(() => value))
  let done = false

  function finish(commit: boolean) {
    if (done) return
    done = true
    const name = text.trim()
    onfinish(commit && name && name !== value ? name : null)
  }

  // Stopped so the tree row's click / Enter / Space handlers and window shortcuts don't fire.
  function keydown(e: KeyboardEvent) {
    e.stopPropagation()
    if (e.key === 'Enter') finish(true)
    else if (e.key === 'Escape') finish(false)
  }
</script>

<input
  class="rename"
  bind:value={text}
  spellcheck="false"
  {@attach (el) => (el.focus(), el.select())}
  onkeydown={keydown}
  onblur={() => finish(true)}
  onclick={(e) => e.stopPropagation()}
/>

<style>
  .rename { flex: 1; min-width: 0; padding: 1px 4px; font: inherit; }
</style>
