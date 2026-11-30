<script lang="ts">
  import { blankRow, isBlankRow, keepTrailingBlank, type Row } from './draft'

  let {
    rows = $bindable(),
    keyPlaceholder = 'Key',
    valuePlaceholder = 'Value',
  }: { rows: Row[]; keyPlaceholder?: string; valuePlaceholder?: string } = $props()

  const keepBlank = () => keepTrailingBlank(rows, blankRow, isBlankRow)

  function remove(i: number) {
    rows.splice(i, 1)
    keepBlank()
  }
</script>

<div class="kv">
  {#each rows as row, i (i)}
    <div class="row">
      <input class="mono" placeholder={keyPlaceholder} spellcheck="false" bind:value={row.key} oninput={keepBlank} />
      <input class="mono" placeholder={valuePlaceholder} spellcheck="false" bind:value={row.value} oninput={keepBlank} />
      <button class="ghost danger" title="Remove" disabled={i === rows.length - 1} onclick={() => remove(i)}>×</button>
    </div>
  {/each}
</div>

<style>
  .kv { display: flex; flex-direction: column; gap: 4px; padding: 10px 12px; }
  .row { display: grid; grid-template-columns: minmax(120px, 1fr) 2fr 28px; gap: 6px; }
  .row button { padding: 0; }
</style>
