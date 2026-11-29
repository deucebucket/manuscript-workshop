<script lang="ts">
  import { onMount } from 'svelte';
  import { applyUpdate, install, pwa, startPwa } from '../lib/pwa.svelte';
  onMount(startPwa);
</script>

{#if pwa.updateReady || (pwa.installable && !pwa.installed)}
  <div class="pwabar" role="status">
    {#if pwa.updateReady}
      <span>Update available</span>
      <button type="button" data-test="pwa-update" onclick={applyUpdate}>Reload</button>
    {:else}
      <button type="button" data-test="pwa-install" onclick={install}>Install app</button>
    {/if}
  </div>
{/if}

<style>
  .pwabar { position: fixed; z-index: 80; left: 50%; transform: translateX(-50%); bottom: max(10px, env(safe-area-inset-bottom)); display: flex; align-items: center; gap: 10px;
            padding: 6px 8px 6px 14px; border-radius: 24px; background: var(--panel-2, #262019); color: var(--text, #f1e9da); border: 1px solid var(--accent, #e8b04b); box-shadow: 0 4px 14px rgba(0, 0, 0, 0.5); font-size: 0.9rem; }
  button { min-height: 44px; padding: 0 16px; border-radius: 22px; border: 0; background: var(--accent, #e8b04b); color: #17120b; font: inherit; font-weight: 700; cursor: pointer; }
</style>
