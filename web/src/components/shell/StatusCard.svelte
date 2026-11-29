<script lang="ts">
  import type { IconName } from '../../lib/icons';
  import Icon from '../ui/Icon.svelte';

  // A calm card in the middle of the stage: loading, offline, an error, or nothing to show yet.
  let { icon, title, body = null, action = null, onAction = () => {}, busy = false }: {
    icon: IconName; title: string; body?: string | null; action?: string | null; onAction?: () => void; busy?: boolean;
  } = $props();
</script>

<div class="wrap">
  <div class="card" role={busy ? 'status' : 'alert'} aria-busy={busy || undefined}>
    <span class="ic" class:busy><Icon name={icon} size={28} /></span>
    <h2>{title}</h2>
    {#if body}<p>{body}</p>{/if}
    {#if action}<button type="button" class="ws-btn primary" onclick={onAction}>{action}</button>{/if}
  </div>
</div>

<style>
  .wrap { position: absolute; inset: 0; display: grid; place-items: center; padding: var(--ws-space-4); background: var(--ws-color-sunken); }
  .card { max-width: 380px; text-align: center; display: grid; justify-items: center; gap: var(--ws-space-2); padding: var(--ws-space-6); border-radius: var(--ws-radius-xl); background: var(--ws-color-surface); border: 1px solid var(--ws-color-border); box-shadow: var(--ws-elevation-1); }
  .ic { display: grid; place-items: center; width: 48px; height: 48px; border-radius: 50%; background: var(--ws-color-sunken); color: var(--ws-color-text-muted); }
  .ic.busy { animation: breathe 1.6s var(--ws-easing-standard) infinite; }
  @keyframes breathe { 50% { opacity: 0.45; } }
  h2 { margin: 0; font: var(--ws-type-title-weight) var(--ws-type-title-size) / var(--ws-type-title-line) var(--font-ui); }
  p { margin: 0; color: var(--ws-color-text-muted); }
  button { margin-top: var(--ws-space-2); }
</style>
