import { describe, expect, it } from 'vitest';
import { collectDropped, fromInput, walkEntry, type EntryLike, type UploadItem } from './upload';

const file = (name: string) => ({ name, size: 1 }) as unknown as File;
const fileEntry = (name: string): EntryLike => ({ isFile: true, isDirectory: false, name, file: (ok) => ok(file(name)) });
/** A directory that gives its children in batches of `batch`, like the real API. */
const dirEntry = (name: string, children: EntryLike[], batch = 2): EntryLike => ({
  isFile: false, isDirectory: true, name,
  createReader: () => {
    let at = 0;
    return { readEntries: (ok) => { const out = children.slice(at, at + batch); at += batch; ok(out); } };
  },
});

describe('dropped folders', () => {
  it('walks nested folders, reading every batch, and keeps paths', async () => {
    const tree = dirEntry('book', [fileEntry('p1.png'), fileEntry('p2.png'), fileEntry('p3.png'), dirEntry('extra', [fileEntry('p4.png')])]);
    const out: UploadItem[] = [];
    await walkEntry(tree, '', out);
    expect(out.map((o) => o.path)).toEqual(['book/p1.png', 'book/p2.png', 'book/p3.png', 'book/extra/p4.png']);
  });
  it('uses entries when the browser has them, plain files otherwise', async () => {
    const withEntries = { items: [{ webkitGetAsEntry: () => dirEntry('d', [fileEntry('a.png')]) }], files: [] } as unknown as DataTransfer;
    expect((await collectDropped(withEntries)).map((o) => o.path)).toEqual(['d/a.png']);
    const plain = { items: [{}], files: [file('a.zip')] } as unknown as DataTransfer;
    expect((await collectDropped(plain)).map((o) => o.path)).toEqual(['a.zip']);
  });
  it('takes the relative path of a picked folder', () => {
    const f = Object.assign(file('p1.png'), { webkitRelativePath: 'book/p1.png' });
    expect(fromInput([f, file('x.png')]).map((i) => i.path)).toEqual(['book/p1.png', 'x.png']);
  });
});
