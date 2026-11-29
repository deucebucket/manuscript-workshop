import { describe, expect, it } from 'vitest';
import { Strokes, addPoint, cropPlacement, fitFrame, inkBBox, pathBBox, retargetSvg, workFrame, brushes, clampPan, drawStrokes, estimateWidth, isPalm, viewBoxOf, zoomAbout, type Ctx, type Stroke } from './repair';

describe('repair helpers', () => {
  it('reads the viewBox', () => {
    expect(viewBoxOf('<svg viewBox="10 20 300 400"/>')).toEqual([10, 20, 300, 400]);
    expect(viewBoxOf('<svg/>')).toEqual([0, 0, 100, 100]);
    expect(viewBoxOf('<svg viewBox="0 0 0 5"/>')).toEqual([0, 0, 100, 100]);
  });
  it('estimates the stroke width of a bar', () => {
    const w = 60, h = 40, ink = new Uint8Array(w * h);
    for (let y = 15; y < 21; y++) for (let x = 5; x < 55; x++) ink[y * w + x] = 1;   // a 6 px thick, 50 px long bar
    const est = estimateWidth(ink, w, h);
    expect(est).toBeGreaterThan(4.5);
    expect(est).toBeLessThan(7.5);
    expect(estimateWidth(new Uint8Array(100), 10, 10)).toBe(1);
  });
  it('brush presets scale with the stroke', () => {
    expect(brushes(10).map((b) => [b.id, b.width])).toEqual([['S', 5], ['M', 10], ['L', 18]]);
  });
  it('palm rejection looks at touch contact size only', () => {
    expect(isPalm({ pointerType: 'touch', width: 60, height: 70 })).toBe(true);
    expect(isPalm({ pointerType: 'touch', width: 14, height: 14 })).toBe(false);
    expect(isPalm({ pointerType: 'pen', width: 90, height: 90 })).toBe(false);
    expect(isPalm({ pointerType: 'mouse', width: 1, height: 1 })).toBe(false);
  });
  it('drops points that are too close', () => {
    const pts: [number, number][] = [];
    expect([addPoint(pts, [0, 0], 1), addPoint(pts, [0.2, 0], 1), addPoint(pts, [2, 0], 1)]).toEqual([true, false, true]);
  });
  it('undo and redo', () => {
    const h = new Strokes(), s = (n: number): Stroke => ({ mode: 'add', width: 1, points: [[n, n]] });
    h.add(s(1)); h.add(s(2)); h.undo();
    expect(h.done.length).toBe(1); expect(h.canRedo).toBe(true);
    h.redo(); expect(h.done.length).toBe(2);
    h.undo(); h.add(s(3));
    expect(h.canRedo).toBe(false);
  });
  it('draws adds as ink and erases as removal, in glyph units', () => {
    const log: string[] = [];
    const ctx = { beginPath: () => log.push('begin'), moveTo: (x: number, y: number) => log.push(`m${x},${y}`), lineTo: (x: number, y: number) => log.push(`l${x},${y}`),
      arc: (x: number, y: number, r: number) => log.push(`a${x},${y},${r}`), stroke: () => log.push(`stroke:${ctx.globalCompositeOperation}:${ctx.lineWidth}`), fill: () => log.push(`fill:${ctx.globalCompositeOperation}`),
      lineWidth: 0, lineCap: '', lineJoin: '', strokeStyle: '', fillStyle: '', globalCompositeOperation: 'source-over' } as Ctx;
    drawStrokes(ctx, [{ mode: 'add', width: 2, points: [[11, 21], [13, 21]] }, { mode: 'erase', width: 4, points: [[12, 22]] }], [10, 20, 100, 100], 5);
    expect(log).toEqual(['begin', 'm5,5', 'l15,5', 'stroke:source-over:10', 'begin', 'a10,10,10', 'fill:destination-out']);
    expect(ctx.globalCompositeOperation).toBe('source-over');
  });
  it('zoom keeps the point still and clamps', () => {
    const v = zoomAbout({ scale: 1, x: 0, y: 0 }, 2, 0, 0);
    expect(v.scale).toBe(2);
    expect(zoomAbout(v, 100, 0, 0).scale).toBe(10);
    expect(zoomAbout(v, 0.1, 0, 0)).toEqual({ scale: 1, x: 0, y: 0 });
    expect(clampPan({ scale: 2, x: 9999, y: 0 }, 100, 100).x).toBe(75);
  });

  it('measures ink even when it lies outside the viewBox', () => {
    expect(pathBBox('M10 20 C 30 5, 50 5, 70 40 L 80 60 Z')).toEqual([10, 5, 80, 60]);
    expect(pathBBox('m10 10 l5 5 h10 v-20')).toEqual([10, -5, 25, 15]);
    const svg = '<svg viewBox="0 0 1600 3550" width="160" height="355"><path d="M80 1277 C 900 1300 1500 1400 1706 2542"/></svg>';
    const b = inkBBox(svg)!;
    expect(b[2]).toBe(1706);            // the right edge is past the 1600 viewBox
    expect(inkBBox('<svg><rect x="5" y="6" width="10" height="20"/><circle cx="50" cy="50" r="10"/></svg>')).toEqual([5, 6, 60, 60]);
    expect(inkBBox('<svg viewBox="0 0 10 10"/>')).toBeNull();
  });
  it('the working frame holds all the ink with a 15% margin and keeps its aspect', () => {
    const svg = '<svg viewBox="0 0 1600 3550"><path d="M80 1277 L1706 2542"/></svg>';
    const f = workFrame(svg);
    expect(f[0]).toBeLessThan(80 - 0.14 * 1626);
    expect(f[0] + f[2]).toBeGreaterThan(1706 + 0.14 * 1626);
    expect(f[1]).toBeLessThan(1277); expect(f[1] + f[3]).toBeGreaterThan(2542);
    expect(f[2] / f[3]).toBeCloseTo((1626 * 1.3) / (1265 * 1.3), 1);
    expect(workFrame('<svg viewBox="0 0 10 20"/>')).toEqual([0, 0, 10, 20]);
  });
  it('retargets the svg and fits the frame to a box', () => {
    const t = retargetSvg('<svg xmlns="x" viewBox="0 0 1600 3550" width="160" height="355"><path/></svg>', [-5, 1, 200, 100]);
    expect(t).toBe('<svg xmlns="x" viewBox="-5 1 200 100"><path/></svg>');
    expect(fitFrame([0, 0, 200, 100], 400, 600)).toEqual({ w: 400, h: 200 });
    expect(fitFrame([0, 0, 100, 200], 800, 400)).toEqual({ w: 200, h: 400 });
  });
  it('places a crop centred on the ink at the source scale', () => {
    const p = cropPlacement([100, 100, 300, 200], [0, 0, 400, 300], 200, 120, 100, 80);   // 2x wide, 1.5x tall in the source box
    expect(p.width).toBeCloseTo((200 * 2) / 400); expect(p.height).toBeCloseTo((100 * 1.5) / 300);
    expect(p.left + p.width / 2).toBeCloseTo(0.5); expect(p.top + p.height / 2).toBeCloseTo(150 / 300);
    const fit = cropPlacement([0, 0, 100, 100], [0, 0, 100, 100], 200, 100);
    expect(fit.width).toBeCloseTo(1); expect(fit.height).toBeCloseTo(0.5);
  });
});
