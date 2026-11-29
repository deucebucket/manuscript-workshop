import { describe, expect, it } from 'vitest';
import { applyTheme, effective, loadTheme, saveTheme, toggled } from './theme';
import { fitCount } from './overflow';

describe('theme', () => {
  it('is dark until chosen, and survives blocked storage', () => {
    const m = new Map<string, string>();
    const s = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
    expect(loadTheme(s)).toBe('dark');
    saveTheme(s, 'light');
    expect(loadTheme(s)).toBe('light');
    saveTheme(s, 'system');
    expect(loadTheme(s)).toBe('system');
    saveTheme(s, 'dark');
    expect(m.size).toBe(0);
    expect(loadTheme({ getItem: () => { throw new Error('x'); } })).toBe('dark');
  });
  it('toggles against what is shown', () => {
    expect(effective('system', true)).toBe('dark');
    expect(toggled('system', true)).toBe('light');
    expect(toggled('light', true)).toBe('dark');
    const root = { dataset: {} as DOMStringMap, style: { colorScheme: '' } };
    applyTheme(root, 'dark', false);
    expect(root.dataset.theme).toBe('dark');
    applyTheme(root, 'system', false);
    expect(root.dataset.theme).toBeUndefined();
    expect(root.style.colorScheme).toBe('light');
  });
});

describe('toolbar overflow', () => {
  it('keeps everything when it fits', () => expect(fitCount([40, 40, 40], 200, 40, 4)).toBe(3));
  it('reserves room for More when it does not', () => expect(fitCount([40, 40, 40, 40], 150, 40, 4)).toBe(2));
  it('never folds pinned items', () => expect(fitCount([40, 40, 40], 50, 40, 4, 1)).toBe(1));
});
