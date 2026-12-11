<script lang="ts">
  let { rows }: { rows: [string, string][] } = $props()
</script>

<table class="mono">
  <tbody>
    {#each rows as [k, v]}
      <tr><td class="k">{k}</td><td class="v">{v}</td></tr>
    {/each}
  </tbody>
</table>

<style>
  table { border-collapse: collapse; font-size: 12px; user-select: text; -webkit-user-select: text; }
  td { padding: 4px 16px 4px 0; vertical-align: top; border-bottom: 1px solid var(--panel-2); }
  .k { color: var(--blue); white-space: nowrap; }
  .v { word-break: break-all; }
</style>
