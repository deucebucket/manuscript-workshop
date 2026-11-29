// Light and dark themes. Dark is the default (manuscript images read best on a dark surround);
// `system` follows prefers-color-scheme (tokens.css does that with no attribute); `light` and
// `dark` set data-theme on <html>, which tokens.css honours.

export type ThemePref = 'system' | 'light' | 'dark';
const KEY = 'ws-theme';

export function loadTheme(store: Pick<Storage, 'getItem'> | null): ThemePref {
  try {
    const v = store?.getItem(KEY);
    return v === 'light' || v === 'dark' || v === 'system' ? v : 'dark';
  } catch { return 'dark'; }
}

export function saveTheme(store: Pick<Storage, 'setItem' | 'removeItem'> | null, t: ThemePref): void {
  try { if (t === 'dark') store?.removeItem(KEY); else store?.setItem(KEY, t); } catch { /* blocked storage */ }
}

/** The theme actually shown. */
export const effective = (t: ThemePref, systemDark: boolean): 'light' | 'dark' => (t === 'system' ? (systemDark ? 'dark' : 'light') : t);

/** The one-key switch: to the opposite of what is shown now. */
export const toggled = (t: ThemePref, systemDark: boolean): ThemePref => (effective(t, systemDark) === 'dark' ? 'light' : 'dark');

export function applyTheme(root: { dataset: DOMStringMap; style: { colorScheme: string } }, t: ThemePref, systemDark: boolean): void {
  if (t === 'system') delete root.dataset.theme; else root.dataset.theme = t;
  root.style.colorScheme = effective(t, systemDark);
}
