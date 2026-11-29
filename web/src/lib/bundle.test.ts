import { describe, expect, it, vi } from 'vitest';
import { ApiError } from './api';
import { PageLoader, parseBundle, routeMissing } from './bundle';

const detail = { manuscript: 'm', page: 'p1', label: 'p1', order: 1, image: { sha256: 'a', width: 10, height: 10 }, tiles_url: '/iiif/m/p1' };

describe('page bundle', () => {
  it('accepts nested and flat page details', () => {
    expect(parseBundle({ page: detail, annotations: [{ id: 1 }], text_layers: [{ layer: 't' }] })?.text).toHaveLength(1);
    const flat = parseBundle({ ...detail, notes: [], overlays: [], counts: { fields: [] } });
    expect(flat?.detail.page).toBe('p1');
    expect(flat?.counts).toEqual({ fields: [] });
    expect(parseBundle({ annotations: [] })).toBeNull();
    expect(parseBundle(null)).toBeNull();
  });
  it('uses one request when the server has the route', async () => {
    const separate = vi.fn();
    const l = new PageLoader({ bundle: async () => ({ detail, annotations: [] }), separate });
    const d = await l.load('m', 'p1', { counts: true, parts: [] });
    expect(d.detail.page).toBe('p1');
    expect(separate).not.toHaveBeenCalled();
    expect(l.supported).toBe(true);
  });
  it('takes extra parts from the bundle, or from their own route when it lacks them', async () => {
    const own = vi.fn(async () => ['own']);
    const l = new PageLoader({ bundle: async () => ({ detail, annotations: [], notes2: ['in bundle'] }), separate: vi.fn() });
    const d = await l.load('m', 'p1', { counts: false, parts: [{ id: 'notes2', fetch: own }, { id: 'marks', fetch: own }] });
    expect(d.parts).toEqual({ notes2: ['in bundle'], marks: ['own'] });
    expect(own).toHaveBeenCalledTimes(1);
  });
  it('falls back once on an older server and stops asking', async () => {
    const bundle = vi.fn(async () => { throw new ApiError(404, 'not_found', 'no such route'); });
    const separate = vi.fn(async () => ({ detail, annotations: [], overlays: [], text: [], counts: null, parts: {} }));
    const l = new PageLoader({ bundle, separate });
    await l.load('m', 'p1', { counts: false, parts: [] });
    await l.load('m', 'p2', { counts: false, parts: [] });
    expect(bundle).toHaveBeenCalledTimes(1);
    expect(separate).toHaveBeenCalledTimes(2);
  });
  it('passes a missing page and network failures through', async () => {
    const separate = vi.fn();
    expect(routeMissing(new ApiError(404, 'no such route', '404 Not Found'))).toBe(true);
    expect(routeMissing(new ApiError(404, 'no page "x" in manuscript "m"', 'no page "x" in manuscript "m"'))).toBe(false);
    const l = new PageLoader({ bundle: async () => { throw new ApiError(404, 'not_found', 'no such page'); }, separate });
    await expect(l.load('m', 'x', { counts: false, parts: [] })).rejects.toThrow('no such page');
    const off = new PageLoader({ bundle: async () => { throw new TypeError('Failed to fetch'); }, separate });
    await expect(off.load('m', 'x', { counts: false, parts: [] })).rejects.toThrow(TypeError);
    expect(separate).not.toHaveBeenCalled();
    expect(off.supported).toBeNull();
  });
});
