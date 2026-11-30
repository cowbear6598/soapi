<script lang="ts">
  import Modal from './Modal.svelte'

  let {
    title,
    placeholder = '',
    onresult,
  }: { title: string; placeholder?: string; onresult: (value: string | null) => void } = $props()

  let value = $state('')
  let input: HTMLInputElement

  $effect(() => input.focus())

  function keydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && value.trim()) onresult(value.trim())
    if (e.key === 'Escape') onresult(null)
  }
</script>

<Modal top onclose={() => onresult(null)}>
  <div class="dialog">
    <div class="title">{title}</div>
    <input bind:this={input} bind:value {placeholder} spellcheck="false" onkeydown={keydown} />
    <div class="actions">
      <button class="ghost" onclick={() => onresult(null)}>Cancel</button>
      <button class="primary" disabled={!value.trim()} onclick={() => onresult(value.trim())}>OK</button>
    </div>
  </div>
</Modal>

<style>
  .dialog { width: 380px; padding: 16px; display: flex; flex-direction: column; gap: 12px; }
  .title { font-weight: 600; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
