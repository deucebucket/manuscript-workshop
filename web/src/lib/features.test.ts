import { describe, expect, it } from 'vitest';
import { allowedLayers, chatLabel, FALLBACK, loadFeatures, parseFeatures, viewEnabled } from './features';

const memStore = () => { const m = new Map<string, string>(); return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) }; };
const answer = (status: number, body: unknown = {}) => async () => ({ ok: status >= 200 && status < 300, status, json: async () => body });

describe('feature gating', () => {
  it('reads the server answer leniently', () => {
    const f = parseFeatures({ views: { lab: true, chat: true, board: true, findings: 'yes', 'Bad Key': true }, chat_label: '  Helper ', filters: ['clahe', 3], mode: 'local' });
    expect(f.views.lab).toBe(true);
    expect(f.views.findings).toBe(false);
    expect(f.views.board).toBe(true);
    expect(f.views['Bad Key']).toBeUndefined();
    expect(f.chat_label).toBe('Helper');
    expect(f.date_cutoff).toBeNull();
    expect(parseFeatures({ date_cutoff: 1300 }).date_cutoff).toBe(1300);
    expect(parseFeatures({ date_cutoff: '1300' }).date_cutoff).toBeNull();
    expect(f.filters).toEqual(['clahe']);
    expect(f.mode).toBe('local');
    expect(parseFeatures(null).views.lab).toBe(false);
  });
  it('always shows the page and side-by-side views, gates the rest', () => {
    const f = parseFeatures({ views: { findings: true, board: true } });
    expect(viewEnabled(f, 'page')).toBe(true);
    expect(viewEnabled(f, 'compare')).toBe(true);
    expect(viewEnabled(f, 'findings')).toBe(true);
    expect(viewEnabled(f, 'board', () => false)).toBe(false);
    expect(viewEnabled(f, 'board', () => true)).toBe(true);
    expect(viewEnabled(f, 'chat')).toBe(false);
  });
  it('never invents an assistant name', () => {
    expect(chatLabel(parseFeatures({ chat_label: null }))).toBe('Assistant');
    expect(chatLabel(parseFeatures({ chat_label: 'Local model' }))).toBe('Local model');
  });
  it('narrows filter layers to the configured ids', () => {
    const layers = [{ id: 'original' }, { id: 'clahe' }, { id: 'gamma2' }];
    expect(allowedLayers(parseFeatures({ views: { filters: true } }), layers)).toHaveLength(3);
    expect(allowedLayers(parseFeatures({ views: { filters: true }, filters: ['clahe'] }), layers)).toEqual([{ id: 'clahe' }]);
    expect(allowedLayers(parseFeatures({ views: { filters: false } }), layers)).toEqual([]);
  });
  it('falls back on an older server and remembers the last answer for offline use', async () => {
    const store = memStore();
    expect(await loadFeatures(answer(404), store)).toBe(FALLBACK);
    expect(FALLBACK.views.lab).toBe(false);
    expect(FALLBACK.views.chat).toBe(false);
    const live = await loadFeatures(answer(200, { views: { lab: true } }), store);
    expect(live.source).toBe('server');
    const off = await loadFeatures(async () => { throw new TypeError('offline'); }, store);
    expect(off.source).toBe('cache');
    expect(off.views.lab).toBe(true);
    expect((await loadFeatures(async () => { throw new TypeError('offline'); }, memStore())).source).toBe('fallback');
  });
});
