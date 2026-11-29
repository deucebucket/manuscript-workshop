import { describe, expect, it } from 'vitest';
import type { WsEvent } from './api';
import {
  attributionLine, canImportText, classifyFiles, classifyLink, editsFromForm, fileKind, formFromPlan, humanSize,
  jobLabel, licenceLine, looksLikePath, naturalCompare, naturalSort, newSlugs, percent, reduceJobs, referencesLine,
  seedJobs, startBlocker, suggestLayer, textSummary, validLayerName, visibleJobs, type JobView, type Jobs, type PlanViewDto,
  type TextPreviewDto,
} from './importer';

const ev = (seq: number, kind: string, payload: any): WsEvent => ({ seq, ts_ms: 0, author: 'importer', kind, payload });

describe('natural order', () => {
  it('puts f2 before f10 and ignores case', () => {
    expect(naturalSort(['f10r', 'f2r', 'F1v', 'f1r', 'f100r'])).toEqual(['f1r', 'F1v', 'f2r', 'f10r', 'f100r']);
    expect(naturalCompare('a2', 'a10')).toBeLessThan(0);
    expect(naturalCompare('a10', 'a2')).toBeGreaterThan(0);
    expect(naturalCompare('same', 'same')).toBe(0);
  });
  it('sorts by a key and does not touch the input', () => {
    const files = [{ name: 'p10.png' }, { name: 'p9.png' }];
    expect(naturalSort(files, (f) => f.name).map((f) => f.name)).toEqual(['p9.png', 'p10.png']);
    expect(files[0].name).toBe('p10.png');
  });
  it('handles very long digit runs and leading zeros', () => {
    expect(naturalCompare('p99999999999999999999', 'p100000000000000000000')).toBeLessThan(0);
    expect(naturalSort(['p002', 'p1', 'p010'])).toEqual(['p1', 'p002', 'p010']);
  });
});

describe('what was dropped', () => {
  const f = (name: string, size = 10) => ({ name, size });
  it('knows the file kinds', () => {
    expect(['a.ZIP', 'b.pdf', 'c.JPG', 'd.tiff', 'e.csv', 'f.tab', 'g.txt', 'noext'].map(fileKind))
      .toEqual(['zip', 'pdf', 'image', 'image', 'catalogue', 'catalogue', null, null]);
  });
  it('one zip, pdf or catalogue is the input itself', () => {
    expect(classifyFiles([f('book.zip')])).toMatchObject({ kind: 'zip' });
    expect(classifyFiles([f('scan.pdf')])).toMatchObject({ kind: 'pdf' });
    expect(classifyFiles([f('list.tsv')])).toMatchObject({ kind: 'catalogue' });
  });
  it('images are sorted naturally and stray files are skipped, by their last path part', () => {
    const r = classifyFiles([f('pages/p10.png'), f('pages/p2.png'), f('pages/Thumbs.db'), f('pages/p1.jpg')]);
    expect(r.kind).toBe('images');
    if (r.kind === 'images') {
      expect(r.files.map((x) => x.name)).toEqual(['pages/p1.jpg', 'pages/p2.png', 'pages/p10.png']);
      expect(r.skipped).toEqual(['Thumbs.db']);
    }
  });
  it('refuses mixes, several documents, unknown types and too many images', () => {
    expect(classifyFiles([f('a.zip'), f('b.png')]).kind).toBe('refused');
    expect(classifyFiles([f('a.zip'), f('b.zip')]).kind).toBe('refused');
    expect(classifyFiles([f('a.pdf'), f('b.csv')]).kind).toBe('refused');
    expect(classifyFiles([f('notes.docx')]).kind).toBe('refused');
    expect(classifyFiles([f('a.png'), f('b.png'), f('c.png')], 2).kind).toBe('refused');
    expect(classifyFiles([]).kind).toBe('none');
  });
  it('classifies pasted links', () => {
    expect(classifyLink('https://example.org/iiif/manifest.json')).toEqual({ ok: true, url: 'https://example.org/iiif/manifest.json', hint: 'manifest' });
    expect(classifyLink(' https://example.org/viewer?manifest=https://example.org/m ')).toMatchObject({ ok: true, hint: 'manifest' });
    expect(classifyLink('https://example.org/iiif/collection/top')).toMatchObject({ hint: 'collection' });
    expect(classifyLink('https://example.org/catalogue/item/42')).toMatchObject({ hint: 'page' });
    for (const bad of ['', 'not a link', 'ftp://example.org/x', 'javascript:alert(1)', 'example.org/x', 'https://a b']) {
      expect(classifyLink(bad).ok, bad).toBe(false);
    }
  });
  it('spots a pasted path, which a browser cannot import', () => {
    expect(['/srv/scans/pages', '~/pages', 'C:\\pages', './pages', '../pages'].every(looksLikePath)).toBe(true);
    expect(looksLikePath('https://example.org/x')).toBe(false);
  });
});

describe('progress from events', () => {
  it('builds a job from requested, progress and done', () => {
    let j: Jobs = {};
    j = reduceJobs(j, ev(1, 'import.requested', { job: 3, slug: 'my-book', title: 'My Book' }));
    expect(j[3]).toMatchObject({ slug: 'my-book', title: 'My Book' });
    j = reduceJobs(j, ev(2, 'import.progress', { job: 3, slug: 'my-book', done: 2, total: 10, phase: 'pages' }));
    expect(percent(j[3])).toBe(20);
    expect(jobLabel(j[3])).toBe('Copying pages 2/10');
    j = reduceJobs(j, ev(3, 'import.progress', { job: 3, slug: 'my-book', done: 10, total: 10, phase: 'tiles' }));
    expect(jobLabel(j[3])).toBe('Preparing zoom images 10/10');
    j = reduceJobs(j, ev(4, 'import.done', { job: 3, slug: 'my-book', pages: 10, failed: 0 }));
    expect(j[3]).toMatchObject({ state: 'done', done: 10, total: 10, title: 'My Book' });
    expect(percent(j[3])).toBe(100);
    expect(jobLabel(j[3])).toBe('Done: 10 pages');
  });
  it('ignores other events, keeps counts from going back and a finished job finished', () => {
    const j0: Jobs = {};
    expect(reduceJobs(j0, ev(1, 'focus', { job: 1 }))).toBe(j0);
    expect(reduceJobs(j0, ev(1, 'import.progress', { slug: 'x' }))).toBe(j0);
    let j = reduceJobs(j0, ev(2, 'import.progress', { job: 1, slug: 'x', done: 5, total: 8, phase: 'pages' }));
    j = reduceJobs(j, ev(3, 'import.progress', { job: 1, slug: 'x', done: 3, total: 8, phase: 'pages' }));
    expect(j[1].done).toBe(5);
    j = reduceJobs(j, ev(4, 'import.done', { job: 1, slug: 'x', pages: 8 }));
    const after = reduceJobs(j, ev(5, 'import.progress', { job: 1, slug: 'x', done: 6, total: 8, phase: 'pages' }));
    expect(after).toBe(j);
    expect(after[1].state).toBe('done');
  });
  it('tells a failure from a cancel', () => {
    let j = reduceJobs({}, ev(1, 'import.failed', { job: 4, slug: 's', error: 'no page could be imported' }));
    expect(j[4]).toMatchObject({ state: 'failed' });
    expect(jobLabel(j[4])).toContain('no page could be imported');
    j = reduceJobs({}, ev(2, 'import.failed', { job: 5, slug: 's', error: 'cancelled', cancelled: true }));
    expect(j[5].state).toBe('cancelled');
  });
  it('seeds from the job list and lists newest first, hiding dismissed finished jobs', () => {
    const j = seedJobs([
      { id: 1, slug: 'a', title: 'A', state: 'done', phase: 'done', done: 3, total: 3, error: null },
      { id: 2, slug: 'b', title: 'B', state: 'running', phase: 'pages', done: 1, total: 4, error: null },
      { id: 3, slug: 'c', title: 'C', state: 'failed', phase: 'failed', done: 0, total: 4, error: 'x' },
    ]);
    expect(visibleJobs(j).map((x) => x.id)).toEqual([3, 2, 1]);
    expect(visibleJobs(j, new Set([1, 2, 3])).map((x) => x.id)).toEqual([2]);
    expect(percent({ ...j[2], total: 0 } as JobView)).toBeNull();
  });
  it('finds a manuscript whose pages have started to appear but is not listed yet', () => {
    const j = seedJobs([
      { id: 1, slug: 'new-one', title: 'N', state: 'running', phase: 'pages', done: 1, total: 4, error: null },
      { id: 2, slug: 'not-yet', title: 'M', state: 'queued', phase: 'queued', done: 0, total: 4, error: null },
      { id: 3, slug: 'old-one', title: 'O', state: 'running', phase: 'pages', done: 2, total: 4, error: null },
    ]);
    expect(newSlugs(j, ['old-one'])).toEqual(['new-one']);
  });
});

const plan = (over: Partial<PlanViewDto> = {}): PlanViewDto => ({
  kind: 'iiif_manifest', importable: true, input: 'https://example.org/iiif/manifest.json',
  metadata: { title: 'A herbal', shelfmark: 'MS 1', institution: 'Example library', date: '1400', licence: 'Public domain', attribution: 'Example library' },
  page_count: 12, pages: [], warnings: [], duplicate_of: null, collection_entries: [], ...over,
});

describe('the preview form', () => {
  it('starts from the source metadata and sends only changes', () => {
    const p = plan();
    const form = formFromPlan(p);
    expect(form).toMatchObject({ title: 'A herbal', date: '1400', allowDuplicate: false });
    expect(editsFromForm(form, p)).toEqual({});
    expect(editsFromForm({ ...form, title: '  My herbal ', date: '' }, p)).toEqual({ title: 'My herbal' });
  });
  it('never sends licence or attribution, and shows them even when the source gave none', () => {
    const p = plan({ metadata: { title: 'T' } });
    const e = editsFromForm({ ...formFromPlan(p), title: 'U' }, p);
    expect(Object.keys(e)).toEqual(['title']);
    expect(licenceLine(p.metadata)).toBe('No licence stated by the source');
    expect(attributionLine(p.metadata)).toBe('No attribution stated by the source');
    expect(licenceLine(plan().metadata)).toBe('Public domain');
  });
  it('blocks a duplicate until the person says import anyway', () => {
    const p = plan({ duplicate_of: 'a-herbal' });
    const form = formFromPlan(p);
    expect(startBlocker(form, p)).toContain('a-herbal');
    expect(startBlocker({ ...form, allowDuplicate: true }, p)).toBeNull();
    expect(editsFromForm({ ...form, allowDuplicate: true }, p)).toEqual({ allow_duplicate: true });
  });
  it('blocks what cannot be imported directly', () => {
    expect(startBlocker(formFromPlan(plan()), plan())).toBeNull();
    const c = plan({ kind: 'iiif_collection', importable: false });
    expect(startBlocker(formFromPlan(c), c)).toContain('choose one');
    const empty = plan({ kind: 'folder', page_count: 0 });
    expect(startBlocker(formFromPlan(empty), empty)).toContain('no pages');
  });
});

describe('texts and removal', () => {
  const tp = (matches: number): TextPreviewDto => ({
    format: 'csv', pages: 2, lines: 3, text_id: 't', warnings: [],
    alignment: { matches: Array.from({ length: matches }, (_, i) => [i, `p${i}`] as [number, string]), method: 'label', unmatched_parsed: [], unmatched_pages: [] },
    sample: [],
  });
  it('validates layer names like the server', () => {
    for (const ok of ['draft', 'a.b_c:d-1', 'x'.repeat(128)]) expect(validLayerName(ok), ok).toBe(true);
    for (const bad of ['', 'a b', 'a@b', 'x'.repeat(129), 'é']) expect(validLayerName(bad), bad).toBe(false);
  });
  it('summarises a preview and needs a match and a good layer name', () => {
    expect(textSummary(tp(1))).toBe('csv: 2 pages, 3 lines; 1 matched to the manuscript (by label)');
    expect(canImportText(tp(1), 'draft')).toBe(true);
    expect(canImportText(tp(0), 'draft')).toBe(false);
    expect(canImportText(tp(1), 'bad name')).toBe(false);
    expect(canImportText(null, 'draft')).toBe(false);
  });
  it('suggests a layer name from a file name', () => {
    expect(suggestLayer('my notes (v2).txt')).toBe('my-notes-v2');
    expect(suggestLayer('.txt')).toBe('transcription');
    expect(validLayerName(suggestLayer('Ünïcode name.csv'))).toBe(true);
  });
  it('says what stays behind a removal', () => {
    expect(referencesLine({ annotations: 1, records: 2, measurements: 0 })).toBe('Still pointing at it, and kept in the database: 1 note, 2 records (findings, texts, symbols).');
    expect(referencesLine({ annotations: 0, records: 0, measurements: 0 })).toBe('Nothing else points at it.');
  });
  it('formats sizes', () => {
    expect([0, 1023, 1024, 1536, 10 * 1024 * 1024, 5 * 1024 ** 3].map(humanSize)).toEqual(['0 B', '1023 B', '1.0 KB', '1.5 KB', '10 MB', '5.0 GB']);
  });
});
