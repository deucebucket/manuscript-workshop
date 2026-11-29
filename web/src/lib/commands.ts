// One command registry, the web mirror of the native app's (crates/ws-native/src/commands).
// Every command is registered once with an id, label, icon, default shortcuts and predicates;
// the toolbars, the overflow menus and the command palette are all generated from it.
import type { IconName } from './icons';

export type Place = 'top' | 'viewer' | 'views';
export type Group = 'File' | 'Page' | 'View' | 'Image' | 'Panels' | 'Tools' | 'Theme' | 'Help';

export interface Command<C> {
  /** Stable id, the same as the native app where both have the command (`page.next`, `view.fit`). */
  id: string;
  label: string;
  icon: IconName;
  group: Group;
  /** Extra words the palette matches on. */
  keywords?: string;
  /** Default shortcuts, e.g. `Mod+K`, `Shift+P`, `ArrowRight`. `Mod` is Ctrl, or Cmd on a Mac. */
  shortcuts?: string[];
  /** Context predicate: false hides the command everywhere (wrong view, feature off, no data). */
  when?: (c: C) => boolean;
  /** Shown but not runnable now (first page, nothing open). */
  enabled?: (c: C) => boolean;
  /** For toggles: on or off. Undefined for plain actions. */
  checked?: (c: C) => boolean;
  /** Toolbars that show it. Every command is in the palette unless `palette` is false. */
  places?: Place[];
  palette?: boolean;
  /** Shown as a badge on the toolbar button (a count). */
  badge?: (c: C) => number | null;
  origin?: 'core' | `addon:${string}`;
  run: (c: C) => void;
}

export interface Shortcut { key: string; mod: boolean; shift: boolean; alt: boolean }

export function parseShortcut(s: string): Shortcut {
  const parts = s.split('+');
  // A lone '+' key is written "Plus".
  const key = parts.pop() ?? '';
  const mods = new Set(parts.map((p) => p.toLowerCase()));
  return { key: key === 'Plus' ? '+' : key, mod: mods.has('mod') || mods.has('ctrl'), shift: mods.has('shift'), alt: mods.has('alt') };
}

interface KeyLike { key: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }

/** True when the event is this shortcut. Letters compare case-insensitively; for punctuation
 *  (`?`, `+`) Shift is part of the character and is not checked. */
export function matchShortcut(sc: Shortcut, e: KeyLike): boolean {
  const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  const want = sc.key.length === 1 ? sc.key.toLowerCase() : sc.key;
  if (k !== want) return false;
  if (sc.mod !== (e.ctrlKey || e.metaKey) || sc.alt !== e.altKey) return false;
  const letterish = /^[a-z0-9]$/i.test(want) || want.length > 1;
  return letterish ? sc.shift === e.shiftKey : true;
}

const KEY_NAMES: Record<string, string> = { ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', Escape: 'Esc', PageUp: 'PgUp', PageDown: 'PgDn', ' ': 'Space' };
export function formatShortcut(s: string, mac = false): string {
  const sc = parseShortcut(s);
  const key = KEY_NAMES[sc.key] ?? (sc.key.length === 1 ? sc.key.toUpperCase() : sc.key);
  const mods = [sc.mod ? (mac ? '⌘' : 'Ctrl') : '', sc.alt ? (mac ? '⌥' : 'Alt') : '', sc.shift ? (mac ? '⇧' : 'Shift') : ''].filter(Boolean);
  return mac ? mods.join('') + key : [...mods, key].join('+');
}

/** True when a key press belongs to a text field (plain keys must not run commands there). */
export function typingTarget(t: EventTarget | null): boolean {
  const el = t as { closest?: (s: string) => unknown } | null;
  return !!el?.closest?.('input, textarea, select, [contenteditable=""], [contenteditable="true"]');
}

export class Registry<C> {
  private cmds: Command<C>[] = [];

  register(list: Command<C>[]): void {
    for (const c of list) {
      const i = this.cmds.findIndex((x) => x.id === c.id);
      if (i >= 0) this.cmds[i] = c; else this.cmds.push(c);
    }
  }
  unregister(id: string): void { this.cmds = this.cmds.filter((c) => c.id !== id); }
  get(id: string): Command<C> | undefined { return this.cmds.find((c) => c.id === id); }
  all(): Command<C>[] { return [...this.cmds]; }

  /** Commands whose context predicate holds, in registry order; with `place`, only those placed there. */
  visible(ctx: C, place?: Place): Command<C>[] {
    return this.cmds.filter((c) => (!place || c.places?.includes(place)) && (c.when?.(ctx) ?? true));
  }
  isEnabled(c: Command<C>, ctx: C): boolean { return (c.when?.(ctx) ?? true) && (c.enabled?.(ctx) ?? true); }

  /** Run a command by id when it applies; false when it does not. */
  run(id: string, ctx: C): boolean {
    const c = this.get(id);
    if (!c || !this.isEnabled(c, ctx)) return false;
    c.run(ctx);
    return true;
  }

  /** The command a key press triggers, if any. Plain keys never fire while typing in a field. */
  forKey(e: KeyLike & { target?: EventTarget | null }, ctx: C): Command<C> | null {
    const typing = typingTarget(e.target ?? null);
    for (const c of this.cmds) {
      for (const s of c.shortcuts ?? []) {
        const sc = parseShortcut(s);
        if (typing && !sc.mod && !sc.alt) continue;
        if (matchShortcut(sc, e) && this.isEnabled(c, ctx)) return c;
      }
    }
    return null;
  }
}

// ---- Palette ranking: a port of the native fuzzy matcher (commands/palette.rs), same scores.

const BOUNDARY = new Set([' ', '.', '_', '-', ':', '/', '(']);

function walk(q: string[], t: string[], preferWords: boolean, from: number): number | null {
  if (!q.length) return 0;
  const boundary = (i: number) => i === 0 || BOUNDARY.has(t[i - 1]);
  let score = 0, ti = from;
  let last: number | null = null;
  for (const qc of q) {
    let next = -1;
    for (let i = ti; i < t.length; i++) if (t[i] === qc) { next = i; break; }
    if (next < 0) return null;
    const consecutive = last !== null && next === last + 1;
    const jump = preferWords && !consecutive && last !== null;
    let i = next;
    if (jump) for (let j = next; j < t.length; j++) if (t[j] === qc && boundary(j)) { i = j; break; }
    score += 1;
    if (boundary(i)) score += 10;
    if (last !== null && i === last + 1) score += 5;
    if (last !== null) score -= Math.trunc(Math.min(i - last - 1, 10) / 2);
    last = i;
    ti = i + 1;
  }
  const ql = q.join(''), tl = t.join('');
  if (tl.startsWith(ql)) score += 20; else if (tl.includes(ql)) score += 6;
  return score;
}

/** Score of `query` against `text`, null when the query's characters are not all in it in order. */
export function fuzzy(query: string, text: string): number | null {
  const q = [...query.toLowerCase()].filter((c) => !/\s/.test(c));
  if (!q.length) return 0;
  const t = [...text.toLowerCase()];
  let best: number | null = null;
  t.forEach((c, s) => {
    if (c !== q[0]) return;
    for (const pw of [true, false]) {
      const v = walk(q, t, pw, s);
      if (v !== null && (best === null || v > best)) best = v;
    }
  });
  return best;
}

export interface Candidate { id: string; label: string; keywords: string; enabled: boolean }

/** Indices of the matching candidates, best first. An empty query lists recently used first, then
 *  the rest in registry order. Disabled entries sink below every enabled one. */
export function rank(cands: Candidate[], query: string, recent: string[]): number[] {
  const rec = (id: string) => { const i = recent.indexOf(id); return i < 0 ? null : i; };
  const scored: [number, number][] = [];
  cands.forEach((c, i) => {
    let s: number | null;
    if (!query.trim()) {
      const r = rec(c.id);
      s = r === null ? 0 : 1000 - r;
    } else {
      const label = fuzzy(query, c.label);
      const words = c.keywords.split(/\s+/).filter(Boolean).map((w) => fuzzy(query, w)).filter((x): x is number => x !== null);
      const id = fuzzy(query, c.id);
      const all = [label === null ? null : label * 3, words.length ? Math.max(...words) * 2 : null, id].filter((x): x is number => x !== null);
      const r = rec(c.id);
      s = all.length ? Math.max(...all) + (r === null ? 0 : 24 - 2 * Math.min(r, 10)) : null;
    }
    if (s !== null) scored.push([i, c.enabled ? s : s - 10_000]);
  });
  // Array.prototype.sort is stable: ties keep registry order.
  scored.sort((a, b) => b[1] - a[1]);
  return scored.map(([i]) => i);
}

/** Remember `id` as just used: most recent first, at most `keep`. */
export function remember(recent: string[], id: string, keep = 12): string[] {
  return [id, ...recent.filter((r) => r !== id)].slice(0, keep);
}
