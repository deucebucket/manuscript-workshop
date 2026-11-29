import { describe, expect, it } from 'vitest';
import { codePoints, parseCmap, toRuns } from './coverage';

/** A tiny sfnt with one cmap subtable: format 4 (segments given as [start, end, delta]) or format 12 (groups [start, end, glyph]). */
function font(fmt: 4 | 12, segs: [number, number, number][], platform = 3, encoding = fmt === 12 ? 10 : 1): ArrayBuffer {
  const sub: number[] = [];
  const u16 = (a: number[], v: number) => a.push((v >> 8) & 255, v & 255);
  const u32 = (a: number[], v: number) => a.push((v >>> 24) & 255, (v >> 16) & 255, (v >> 8) & 255, v & 255);
  if (fmt === 4) {
    const all = [...segs, [0xffff, 0xffff, 1] as [number, number, number]];
    u16(sub, 4); u16(sub, 16 + all.length * 8); u16(sub, 0); u16(sub, all.length * 2); u16(sub, 0); u16(sub, 0); u16(sub, 0);
    all.forEach((s) => u16(sub, s[1])); u16(sub, 0);
    all.forEach((s) => u16(sub, s[0]));
    all.forEach((s) => u16(sub, (s[2] + 65536) & 0xffff));
    all.forEach(() => u16(sub, 0));
  } else {
    u16(sub, 12); u16(sub, 0); u32(sub, 16 + segs.length * 12); u32(sub, 0); u32(sub, segs.length);
    segs.forEach((s) => { u32(sub, s[0]); u32(sub, s[1]); u32(sub, s[2]); });
  }
  const cmap: number[] = [];
  u16(cmap, 0); u16(cmap, 1); u16(cmap, platform); u16(cmap, encoding); u32(cmap, 12);
  cmap.push(...sub);
  const file: number[] = [0, 1, 0, 0]; u16(file, 1); u16(file, 0); u16(file, 0); u16(file, 0);
  file.push(...'cmap'.split('').map((c) => c.charCodeAt(0)), 0, 0, 0, 0); u32(file, 28); u32(file, cmap.length);
  file.push(...cmap);
  return new Uint8Array(file).buffer;
}

/** Patch bytes of a built font (offsets are into the whole file; the cmap subtable starts at 28 + 12 = 40). */
function patched(buf: ArrayBuffer, edit: (v: DataView) => void): ArrayBuffer {
  const copy = buf.slice(0); edit(new DataView(copy)); return copy;
}

describe('font coverage', () => {
  it('reads format 4 (ASCII letters and private-use characters)', () => {
    const cm = parseCmap(font(4, [[0x61, 0x63, -0x60], [0xe000, 0xe002, -0xe000 + 10]]))!;
    expect([...cm].sort((a, b) => a - b)).toEqual([0x61, 0x62, 0x63, 0xe000, 0xe001, 0xe002]);
  });
  it('reads format 12 and ignores groups that map to nothing', () => {
    const cm = parseCmap(font(12, [[0x41, 0x43, 5], [0x1f700, 0x1f701, 9]]))!;
    expect(cm.has(0x42) && cm.has(0x1f701) && !cm.has(0x44)).toBe(true);
  });
  it('gives up on files it cannot read', () => {
    expect(parseCmap(new Uint8Array([119, 79, 70, 50, 0, 0, 0, 0]).buffer)).toBeNull();
    expect(parseCmap(new ArrayBuffer(3))).toBeNull();
  });
  it('turns missing characters into placeholders and borrowed ones into tinted runs', () => {
    const segs = [{ t: 'ab  c.d', conf: null, low: false, title: null }];
    const covered = new Set([0x61, 0x62, 0x63]);   // a b c; the private-use one and d are not in the font
    const runs = toRuns(segs, covered, codePoints('b'));
    expect(runs.map((r) => [r.t, r.kind])).toEqual([['a', 'ok'], ['b', 'borrowed'], [' ', 'ok'], ['', 'missing'], [' c.', 'ok'], ['d', 'missing']]);
    expect(runs.find((r) => r.kind === 'missing')!.title).toContain('U+E000');
    // unknown coverage: nothing is called missing
    expect(toRuns(segs, null, new Set()).every((r) => r.kind === 'ok')).toBe(true);
  });

  describe('crafted fonts are refused, not looped over', () => {
    const ok4 = () => font(4, [[0x61, 0x63, -0x60], [0xe000, 0xe002, -0xe000 + 10]]);
    const ok12 = () => font(12, [[0x41, 0x43, 5], [0x1f700, 0x1f701, 9]]);
    it('a format-12 group that spans billions of code points', () => {
      const t0 = Date.now();
      expect(parseCmap(patched(ok12(), (v) => v.setUint32(40 + 16 + 4, 0xffffffff)))).toBeNull();
      expect(parseCmap(patched(ok12(), (v) => v.setUint32(40 + 16 + 4, 0x1f6ff)))?.size).toBeLessThan(0x110000);   // legal and large, still bounded
      expect(Date.now() - t0).toBeLessThan(2000);
    });
    it('group counts and segment counts larger than the table', () => {
      expect(parseCmap(patched(ok12(), (v) => v.setUint32(40 + 12, 0x7fffffff)))).toBeNull();
      expect(parseCmap(patched(ok4(), (v) => v.setUint16(40 + 6, 0xfffe)))).toBeNull();
      expect(parseCmap(patched(ok4(), (v) => v.setUint16(40 + 6, 3)))).toBeNull();    // odd segCountX2
    });
    it('overlapping or out-of-order segments and groups', () => {
      // format 4: the second segment starts before the first one ends
      expect(parseCmap(patched(ok4(), (v) => { const startA = 40 + 14 + 3 * 2 + 2; v.setUint16(startA + 2, 0x62); }))).toBeNull();
      // format 12: the second group starts inside the first
      expect(parseCmap(patched(ok12(), (v) => v.setUint32(40 + 16 + 12, 0x42)))).toBeNull();
      // start after end
      expect(parseCmap(patched(ok12(), (v) => v.setUint32(40 + 16, 0x50)))).toBeNull();
    });
    it('offsets outside the file or the table', () => {
      expect(parseCmap(patched(ok4(), (v) => v.setUint32(12 + 8, 0xffffff)))).toBeNull();            // cmap offset
      expect(parseCmap(patched(ok4(), (v) => v.setUint32(12 + 12, 0xffffff)))).toBeNull();           // cmap length
      expect(parseCmap(patched(ok4(), (v) => v.setUint32(28 + 8, 0xfffff)))).toBeNull();             // subtable offset
      expect(parseCmap(patched(ok4(), (v) => v.setUint16(4, 0xffff)))).toBeNull();                   // table count
      // an idRangeOffset that points past the table
      expect(parseCmap(patched(ok4(), (v) => { const segs = 3, rangeA = 40 + 14 + segs * 2 + 2 + segs * 4; v.setUint16(rangeA, 0x7ffe); }))).toBeNull();
    });
    it('truncated files', () => {
      const f = ok4();
      for (const n of [0, 11, 12, 40, 60, f.byteLength - 4]) expect(parseCmap(f.slice(0, n)), String(n)).toBeNull();
    });
  });
});
