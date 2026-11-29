<script lang="ts">
  import type { Command } from '../../lib/commands';
  import { shortcutText, useCommands } from '../../lib/cmdhost';
  import Icon from '../ui/Icon.svelte';

  // One command as an icon button. The label is the accessible name; the tooltip adds the shortcut.
  let { cmd, ctx, text = false }: { cmd: Command<any>; ctx: any; text?: boolean } = $props();
  const host = useCommands<any>();
  const checked = $derived(cmd.checked?.(ctx));
  const enabled = $derived(host.registry.isEnabled(cmd, ctx));
  const badge = $derived(cmd.badge?.(ctx) ?? null);
  const sc = $derived(shortcutText(host, cmd));
</script>

<button type="button" class={text ? 'ws-btn ghost' : 'ws-icon ghost'} data-cmd={cmd.id}
        aria-label={text ? undefined : cmd.label} title={sc ? `${cmd.label} (${sc})` : cmd.label}
        aria-pressed={checked === undefined ? undefined : checked} disabled={!enabled}
        onclick={() => host.run(cmd.id)}>
  <Icon name={cmd.icon} />{#if text}<span>{cmd.label}</span>{/if}
  {#if badge}<span class="ws-badge" aria-hidden="true">{badge > 99 ? '99+' : badge}</span>{/if}
</button>
