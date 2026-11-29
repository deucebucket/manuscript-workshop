import { describe, expect, it } from 'vitest';
import { clamp, defaults, dragTo, fit, keyResize, loadSizes, PANELS, saveSizes } from './panels';

const memStore = () => { const m = new Map<string, string>(); return { m, getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) }; };

describe('panel sizes', () => {
  it('clamps to each panel\'s limits', () => {
    expect(clamp(PANELS.nav, 10)).toBe(PANELS.nav.min);
    expect(clamp(PANELS.nav, 9999)).toBe(PANELS.nav.max);
    expect(clamp(PANELS.nav, NaN)).toBe(PANELS.nav.def);
  });
  it('drags left and right panels the right way', () => {
    expect(dragTo(PANELS.nav, 272, 40, 1)).toBe(312);
    expect(dragTo(PANELS.sheet, 360, 40, -1)).toBe(320);
  });
  it('resizes from the keyboard', () => {
    expect(keyResize(PANELS.nav, 272, 'ArrowRight', false, 1)).toBe(288);
    expect(keyResize(PANELS.nav, 272, 'ArrowRight', true, 1)).toBe(336);
    expect(keyResize(PANELS.sheet, 360, 'ArrowRight', false, -1)).toBe(344);
    expect(keyResize(PANELS.nav, 300, 'Home', false, 1)).toBe(PANELS.nav.min);
    expect(keyResize(PANELS.nav, 300, 'Enter', false, 1)).toBe(PANELS.nav.def);
    expect(keyResize(PANELS.nav, 300, 'a', false, 1)).toBeNull();
  });
  it('persists per device and survives bad or blocked storage', () => {
    const s = memStore();
    saveSizes(s, { ...defaults(), nav: 300, text: 0.3 });
    expect(loadSizes(s)).toEqual({ ...defaults(), nav: 300, text: 0.3 });
    s.m.set('ws-panels-v1', '{not json');
    expect(loadSizes(s)).toEqual(defaults());
    s.m.set('ws-panels-v1', JSON.stringify({ nav: 5000, chat: 'wide' }));
    expect(loadSizes(s).nav).toBe(PANELS.nav.max);
    expect(loadSizes(s).chat).toBe(PANELS.chat.def);
    const throwing = { getItem: () => { throw new Error('blocked'); }, setItem: () => { throw new Error('blocked'); } };
    expect(loadSizes(throwing)).toEqual(defaults());
    expect(() => saveSizes(throwing, defaults())).not.toThrow();
    expect(loadSizes(null)).toEqual(defaults());
  });
  it('shrinks side panels so the page keeps its room', () => {
    const s = { ...defaults(), nav: 400, sheet: 500, chat: 600 };
    const out = fit(s, 1280, { nav: true, sheet: true, chat: false }, 360);
    expect(out.nav + out.sheet + 360).toBeLessThanOrEqual(1280);
    expect(out.chat).toBe(600);
    const tight = fit(s, 600, { nav: true, sheet: true, chat: true }, 360);
    expect(tight.chat).toBe(PANELS.chat.min);
    expect(tight.sheet).toBe(PANELS.sheet.min);
    expect(tight.nav).toBe(PANELS.nav.min);
  });
});
