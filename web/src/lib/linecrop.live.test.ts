/**
 * Audit on real pages: set LINECROP_FIXTURE to a folder of `<page>.json` files
 * ({page, width, height, items (text/cross strokes), lines: [{n, box}]}). Skipped otherwise.
 * For 200 sampled lines (and the lines named in LINECROP_NAMED, `<page>:<line>` comma-separated), at least
 * 99% of each line's owned ink must be inside its crop.
 */
import { describe, expect, it } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { growCrop, inkInside, linePitch, ownedExtent, type Box, type StrokeItem } from './linecrop';

const dir = process.env.LINECROP_FIXTURE;
const NAMED = (process.env.LINECROP_NAMED ?? '').split(',').map((s) => s.trim()).filter(Boolean);
const W = 2972, H = 3766;   // page pixels (only the 12 px padding depends on them)

describe.skipIf(!dir || !existsSync(dir))('line crops on real pages', () => {
  const pages = (dir ? readdirSync(dir).filter((f) => f.endsWith('.json')) : []).map((f) => JSON.parse(readFileSync(`${dir}/${f}`, 'utf8')) as
    { page: string; width: number; height: number; items: StrokeItem[]; lines: { n: string; box: Box }[] });
  const all = pages.flatMap((p) => p.lines.map((l) => ({ p, l, id: `${p.page}:${l.n}` })));

  function check(p: (typeof pages)[number], l: { n: string; box: Box }) {
    const pitch = linePitch(p.lines.map((x) => x.box), l.box.h);
    const ext = ownedExtent(p.items, p.width, p.height, l.n);
    const g = growCrop(l.box, ext, pitch, W, H);
    const r = inkInside(p.items, p.width, p.height, l.n, g.crop);
    const nominal = inkInside(p.items, p.width, p.height, l.n, l.box);
    return { r, nominal, g };
  }

  it('the named lines are fully inside', () => {
    for (const id of NAMED) {
      const hit = all.find((x) => x.id === id);
      if (!hit) continue;
      const { r } = check(hit.p, hit.l);
      if (r.total) expect(r.inside / r.total, id).toBeGreaterThanOrEqual(0.99);
    }
  });
  it('200 sampled lines across pages keep 99% of their owned ink', () => {
    const sample = all.filter((_, i) => i % Math.max(1, Math.floor(all.length / 200)) === 0).slice(0, 200);
    expect(sample.length).toBeGreaterThan(100);
    let withInk = 0, bad = 0, cutByNominal = 0;
    for (const { p, l } of sample) {
      const { r, nominal } = check(p, l);
      if (!r.total) continue;
      withInk++;
      if (r.inside / r.total < 0.99) bad++;
      if (nominal.inside / nominal.total < 0.99) cutByNominal++;
    }
    console.log(`lines sampled ${sample.length}, with owned ink ${withInk}, below 99% in the grown crop: ${bad}, below 99% in the nominal box: ${cutByNominal}`);
    expect(bad).toBe(0);
    expect(cutByNominal).toBeGreaterThan(0);   // the old crop really did cut ink
  });
});
