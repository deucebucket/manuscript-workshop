import { describe, expect, it } from 'vitest';
import { isUrl } from './explain';
import { countMatches, countSentence, highlightParts, lineStarts, linesInCrop, matchPoints } from './reveal';
import { pickScale, tilesFor, padCrop } from './tiles';
import { progress, streak, taskOf } from './progress';
import { draftPrereg, ideaFileName, ideaMarkdown, ideaTitle } from './prereg';
import { buildMatcher, findTerms, termAt } from './concepts';
import { rankFindings, words } from './api';
import type { Concept } from './types';
import type { Finding } from '../api';

const box = (x: number, y: number) => ({ x, y, w: 0.4, h: 0.02 });
const lines = [
  { n: '1', text: 'pocheody qopchey dy', box: box(0.16, 0.13) },
  { n: '2', text: 'ychykchy otey', box: box(0.15, 0.15) },
  { n: '3', text: 'far away', box: box(0.16, 0.8) },
  { n: '4', text: 'no box', box: null },
];
const crop = { page: 'p', x: 0.1, y: 0.1, w: 0.6, h: 0.1 };

describe('reveal', () => {
  it('lines in a crop and letter counts', () => {
    const ls = linesInCrop(lines, crop);
    expect(ls.map((l) => l.n)).toEqual(['1', '2']);
    expect(countMatches(ls, '[ktpf]')).toBe(2 + 2);
    expect(countMatches(ls, '(')).toBe(0);
    // Only a class of letters is accepted: no general regex from shared data.
    expect(countMatches(ls, '(a+)+$')).toBe(0);
    expect(countMatches(ls, '[a-z]')).toBe(0);
    expect(highlightParts('aaaa', '(a+)+$')).toEqual([{ t: 'aaaa', hit: false }]);
  });
  it('highlight parts keep the whole text', () => {
    const parts = highlightParts('opchy kol', '[ktpf]');
    expect(parts.map((p) => p.t).join('')).toBe('opchy kol');
    expect(parts.filter((p) => p.hit).map((p) => p.t)).toEqual(['p', 'k']);
  });
  it('matches taps to line starts, nearest first', () => {
    const refs = lineStarts(linesInCrop(lines, crop));
    expect(refs[0].label).toBe('pocheody');
    const m = matchPoints([{ x: 0.161, y: 0.14 }, { x: 0.6, y: 0.18 }], refs, crop, 0.7);
    expect(m.matched).toEqual([[0, 0]]);
    expect(m.missed).toEqual([1]);
    expect(m.extra).toEqual([1]);
  });
  it('count sentences', () => {
    expect(countSentence(9, 9, 'hand count')).toMatch(/Same number/);
    expect(countSentence(7, 9, 'hand count')).toMatch(/2 fewer/);
  });
});

describe('links from data', () => {
  it('only http(s) becomes a link', () => {
    expect(isUrl('https://example.org/x')).toBe(true);
    for (const bad of ['javascript:alert(1)', ' https://x', 'JAVASCRIPT:x', 'data:text/html,x', 'ledger/claims/a.md', null, undefined]) expect(isUrl(bad)).toBe(false);
  });
});

describe('tiles', () => {
  it('picks a scale with enough pixels', () => {
    expect(pickScale(2000, 900)).toBe(2);
    expect(pickScale(400, 900)).toBe(1);
    expect(pickScale(100000, 10)).toBe(16);
  });
  it('lists the tiles a crop touches, with edge sizes like the server writes them', () => {
    const t = tilesFor('/iiif/m/p', 2823, 3712, { page: 'p', x: 0.7, y: 0, w: 0.3, h: 0.1 }, 2);
    expect(t.map((x) => x.url)).toEqual(['/iiif/m/p/1024,0,1024,1024/512,/0/default.jpg', '/iiif/m/p/2048,0,775,1024/388,/0/default.jpg']);
  });
  it('pads and clamps', () => {
    const c = padCrop({ page: 'p', x: 0.0, y: 0.5, w: 0.2, h: 0.2 }, 0.5);
    expect(c.x).toBe(0);
    expect(c.w).toBeCloseTo(0.3);
    expect(c.y).toBeCloseTo(0.4);
    expect(c.h).toBeCloseTo(0.4);
  });
});

describe('progress', () => {
  const day = 86400000, now = new Date(2026, 10, 22, 12).getTime();
  it('streaks survive until a day is missed', () => {
    expect(streak([now, now - day, now - 2 * day], now)).toBe(3);
    expect(streak([now - day, now - 2 * day], now)).toBe(2);
    expect(streak([now - 3 * day], now)).toBe(0);
  });
  it('counts tasks, pages and tested ideas', () => {
    const n = (id: number, author: string, tags: string[], page = 'f1r', fields: Record<string, unknown> | null = null) =>
      ({ id, page, author, kind: 'tag', body: '', x: 0, y: 0, tags, parent: null, fields, created_ms: now });
    const notes = [n(1, 'alice', ['explore', 'task:a']), n(2, 'alice', ['explore'], 'f2r', { task: 'b' }), n(3, 'agent:x', ['explore', 'task:c']), n(4, 'alice', ['wheat'], 'f76v')];
    const p = progress(notes, 'alice', [{ author: 'alice', ts_ms: now, data: { prereg: {} } }, { author: 'alice', ts_ms: now, data: {} }], now);
    expect([...p.tasksDone].sort()).toEqual(['a', 'b']);
    expect(p.pages.size).toBe(3);
    expect(p.ideasTested).toBe(1);
    expect(p.streak).toBe(1);
    expect(taskOf({ tags: ['task:z'], fields: null })).toBe('z');
  });
});

describe('prereg', () => {
  it('drafts and exports', () => {
    expect(ideaTitle('The tails cross lines. Maybe they mark something.')).toBe('The tails cross lines.');
    const p = draftPrereg('The tails cross lines on purpose.', 'f16r');
    expect(p.question).toBe('Is it true that the tails cross lines on purpose (starting from f16r)?');
    const idea = { key: 'i1', author: 'alice', ts_ms: new Date(2026, 10, 22).getTime(), data: { text: 'The tails cross lines.\nSecond line', prereg: p } };
    expect(ideaFileName(idea)).toBe('2026-11-22-the-tails-cross-lines.md');
    const md = ideaMarkdown(idea, 'sample-codex');
    expect(md).toContain('> Second line');
    expect(md).toContain('**Positive control.**');
  });
});

describe('concepts', () => {
  const c = (key: string, terms: string[], cs = false) => ({ key, page: null, version: 1, author: 'a', ts_ms: 0, data: { title: key, terms, body: 'b', case: cs } }) as Concept;
  const m = buildMatcher([c('tei', ['TEI'], true), c('ligature', ['ligature', 'double ligature']), c('ab', ['Hands A/B'])]);
  it('finds whole words, longest first, with case rules', () => {
    expect(findTerms(m, 'The double ligature in TEI, not tei.')).toEqual([[4, 19, 'ligature'], [23, 26, 'tei']]);
    expect(termAt(m, 'two Ligature letters', 6)).toBe('ligature');
    expect(termAt(m, 'ligaturey', 2)).toBe(null);
    expect(findTerms(m, 'Hands A/B split')[0][2]).toBe('ab');
  });
});

describe('kb fallback', () => {
  const f = (key: string, title: string, body: string) => ({ key, page: null, version: 1, author: 'a', ts_ms: 0, data: { title, body, source: null, tags: [], status: 'info', round: null, region: null } }) as Finding;
  it('ranks findings by shared words', () => {
    expect(words('Do the ligature strokes mean the ligature?')).toEqual(['ligature', 'strokes', 'mean']);
    const hits = rankFindings([f('r17', 'Test 17: extended ligature strokes', 'length follows type'), f('r60', 'Test 60: held pairs', 'merchant marks'), f('r33', 'Nubs on ligature legs', 'rare')], 'ligature strokes');
    expect(hits.map((h) => h.key)).toEqual(['r17', 'r33']);
  });
});

import { clampToBox, clampView, farEnough, strokePath, submissionBody, tracedTasks, zoomAbout } from './trace';

describe('trace it', () => {
  const box: [number, number, number, number] = [100, 100, 300, 180];
  it('clamps points into the crop', () => {
    expect(clampToBox([50, 400], box)).toEqual([100, 180]);
    expect(clampToBox([150.5, 120], box)).toEqual([150.5, 120]);
  });
  it('drops points that are too close, in screen pixels', () => {
    expect(farEnough(undefined, [1, 1], 0.25)).toBe(true);
    expect(farEnough([10, 10], [10.2, 10], 0.25)).toBe(false);   // 0.2 page px = 0.8 screen px
    expect(farEnough([10, 10], [10.5, 10], 0.25)).toBe(true);    // 2 screen px
  });
  it('draws a stroke path, a dot too', () => {
    expect(strokePath([[1, 2], [3.456, 4]])).toBe('M1 2L3.46 4');
    expect(strokePath([[5, 6]])).toBe('M5 6l0.01 0');
    expect(strokePath([])).toBe('');
  });
  it('builds the submission: page pixels, direction flag, skip has no strokes', () => {
    const strokes = [{ pts: [[1.234, 2], [3, 4.5678]] as [number, number][], sure: true }, { pts: [], sure: false }];
    const b = submissionBody('trace:s:t1', strokes, { note: ' hm ', skipped: false, viewport: { w: 390.6, h: 800 } });
    expect(b).toEqual({ task: 'trace:s:t1', skipped: false, strokes: [{ pts: [[1.23, 2], [3, 4.57]], direction_sure: true }], note: 'hm', viewport: { w: 391, h: 800 } });
    expect(submissionBody('k', strokes, { note: '', skipped: true, viewport: { w: 1, h: 1 } }).strokes).toEqual([]);
  });
  it('counts a reader\'s traced tasks only', () => {
    const subs = [{ user: 'alice', data: { task: 'a' } }, { user: 'other', data: { task: 'b' } }, { user: 'alice', data: { task: 'a' } }] as any;
    expect([...tracedTasks(subs, 'alice')]).toEqual(['a']);
  });
  it('keeps the zoomed view covering the stage and zooms about a point', () => {
    expect(clampView({ s: 0.5, x: 10, y: 10 }, 400, 160)).toEqual({ s: 1, x: 0, y: 0 });
    expect(clampView({ s: 2, x: 50, y: -500 }, 400, 160)).toEqual({ s: 2, x: 0, y: -160 });
    const v = zoomAbout({ s: 1, x: 0, y: 0 }, 2, 200, 80, 400, 160);
    expect(v).toEqual({ s: 2, x: -200, y: -80 });  // the point under the fingers stays put: 200*2-200 = 200
    expect(zoomAbout(v, 100, 0, 0, 400, 160).s).toBe(12);
  });
});

import { fitSize, maskPaths } from './trace';

describe('trace it: owned ink veil and fit', () => {
  it('builds mask paths at width + 6, grouping equal widths', () => {
    const m = maskPaths([[10, 10, 2, 20, 10, 2, 30, 12, 2, 40, 12, 6], [5, 5, 4]]);
    expect(m).toEqual([
      { d: 'M10 10L20 10L30 12', w: 8 },
      { d: 'M30 12L40 12', w: 10 },
      { d: 'M5 5l0.01 0', w: 10 },
    ]);
    expect(maskPaths([])).toEqual([]);
  });
  it('fits the width, or the height when the crop would be taller than 70% of the viewport', () => {
    expect(fitSize(360, 800, 200, 80)).toEqual({ w: 360, h: 144 });
    const f = fitSize(360, 800, 200, 400);       // width fit would be 720 high; cap 560
    expect(f.h).toBeCloseTo(560); expect(f.w).toBeCloseTo(280);
    expect(f.w / f.h).toBeCloseTo(200 / 400);
  });
});
