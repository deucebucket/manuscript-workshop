<script lang="ts">
  import { ICONS, type IconName } from '../../lib/icons';
  // Decorative by default: the button or link around it carries the accessible name.
  let { name, size = 20, label = null }: { name: IconName; size?: number; label?: string | null } = $props();
</script>

<svg class="icon" viewBox="0 0 256 256" width={size} height={size} fill="currentColor"
     aria-hidden={label ? undefined : 'true'} role={label ? 'img' : undefined} aria-label={label ?? undefined}
     focusable="false">{@html ICONS[name]}</svg>

<style>
  .icon { display: block; flex: none; }
</style>
