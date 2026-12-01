<script lang="ts">
  import type { ImportReport } from './api'
  import Modal from './Modal.svelte'

  /** What a Postman import created, and anything it could not carry over. */
  let { report, onclose }: { report: ImportReport; onclose: () => void } = $props()
</script>

<Modal {onclose}>
  <div class="dialog report">
    <div class="report-title">Import finished</div>
    <ul>
      {#if report.requests}
        <li>{report.requests} requests → <span class="mono">{report.folders.join(', ')}</span></li>
      {/if}
      {#if report.environments.length}
        <li>Environments: <span class="mono">{report.environments.join(', ')}</span></li>
      {/if}
      {#if report.secrets}<li>{report.secrets} values stored in the keychain</li>{/if}
    </ul>
    {#if report.warnings.length}
      <ul class="warnings mono">
        {#each report.warnings as warning, i (i)}<li>{warning}</li>{/each}
      </ul>
    {/if}
    <div class="report-actions"><button class="primary" onclick={onclose}>OK</button></div>
  </div>
</Modal>

<style>
  .report { width: min(640px, 90vw); max-height: 80vh; padding: 16px; display: flex; flex-direction: column; gap: 10px; }
  .report-title { font-weight: 600; }
  .report ul { margin: 0; padding-left: 18px; }
  .report .warnings { flex: 1; overflow: auto; font-size: 12px; color: var(--yellow); background: var(--bg); border: 1px solid var(--border); border-radius: 5px; padding: 8px 8px 8px 24px; user-select: text; -webkit-user-select: text; }
  .report-actions { display: flex; justify-content: flex-end; }
</style>
