// How components reach the command registry: the app root provides a host through context.
import { getContext, setContext } from 'svelte';
import { formatShortcut, type Command, type Registry } from './commands';
import type { MenuItem } from '../components/shell/Menu.svelte';

export interface CmdHost<C> {
  registry: Registry<C>;
  /** The current context (reactive when read inside a component). */
  ctx(): C;
  run(id: string): void;
  mac: boolean;
}

const KEY = Symbol('ws-commands');
export const provideCommands = <C>(h: CmdHost<C>) => setContext(KEY, h);
export const useCommands = <C>() => getContext<CmdHost<C>>(KEY);

export function shortcutText<C>(h: CmdHost<C>, c: Command<C>): string | undefined {
  const s = c.shortcuts?.[0];
  return s ? formatShortcut(s, h.mac) : undefined;
}

export function toMenuItem<C>(h: CmdHost<C>, c: Command<C>, ctx: C): MenuItem {
  return {
    kind: 'item', id: c.id, label: c.label, icon: c.icon, checked: c.checked?.(ctx),
    disabled: !h.registry.isEnabled(c, ctx), shortcut: shortcutText(h, c), run: () => h.run(c.id),
  };
}
