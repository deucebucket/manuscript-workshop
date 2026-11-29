<script lang="ts">
  import { onMount } from 'svelte';
  import { applyUpdate, dismissInstall, install, pwa, startPwa } from '../lib/pwa.svelte';
  import Icon from './ui/Icon.svelte';
  onMount(startPwa);
</script>

{#if pwa.updateReady || (pwa.installable && !pwa.installed && !pwa.pillHidden)}
  <div class="pwabar" role="status">
    {#if pwa.updateReady}
      <Icon name="arrows-clockwise" size={18} />
      <span>A new version is ready</span>
      <button type="button" class="ws-btn primary" data-test="pwa-update" onclick={applyUpdate}>Reload</button>
    {:else}
      <Icon name="download-simple" size={18} />
      <span>Use it like an app, offline too</span>
      <button type="button" class="ws-btn primary" data-test="pwa-install" onclick={install}>Install</button>
      <button type="button" class="ws-icon ghost" aria-label="Not now" title="Not now (the menu still has Install)" data-test="pwa-dismiss" onclick={dismissInstall}><Icon name="x" size={18} /></button>
    {/if}
  </div>
{/if}

<style>
  .pwabar {
    position: fixed; z-index: 80; right: var(--ws-space-4); bottom: max(var(--ws-space-4), env(safe-area-inset-bottom));
    display: flex; align-items: center; gap: var(--ws-space-2); max-width: calc(100vw - 2 * var(--ws-space-4)); box-sizing: border-box;
    padding: var(--ws-space-2) var(--ws-space-2) var(--ws-space-2) var(--ws-space-3); border-radius: var(--ws-radius-xl);
    background: var(--ws-color-overlay); color: var(--ws-color-text); border: 1px solid var(--ws-color-border); box-shadow: var(--ws-elevation-3);
    font-size: var(--ws-type-label-size); animation: rise var(--ws-motion-slow) var(--ws-easing-standard);
  }
  @keyframes rise { from { opacity: 0; transform: translateY(8px); } }
  span { flex: 1; min-width: 0; }
  /* Phones: above the docked viewer toolbar, never on it. */
  @media (max-width: 899px) { .pwabar { left: var(--ws-space-2); right: var(--ws-space-2); bottom: calc(var(--ws-size-touch) + var(--ws-space-4) + env(safe-area-inset-bottom)); } }
</style>
