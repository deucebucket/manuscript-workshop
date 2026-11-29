import { describe, expect, it } from 'vitest';
import {
  allItemTags,
  allPaletteTags,
  decodeCompareTarget,
  encodeCompareTarget,
  filterItems,
  itemCssFilter,
  itemCssTransform,
  linksForItem,
  newItemKey,
  newLinkKey,
  normalizeRot,
  transformSummary,
  type ItemLinkRec,
  type SavedItemRec,
} from './items';

const mkItem = (key: string, page: string, title: string, tags: string[]): SavedItemRec => ({
  key,
  page,
  version: 1,
  author: 'alice',
  ts_ms: 1000,
  data: {
    title,
    page,
    box: { x: 0.1, y: 0.2, w: 0.2, h: 0.2 },
    tags,
    notes: '',
    transform: { rotation: 0, invert: false, mirror: false, flip_v: false, contrast: 1, filter: 'normal' },
    thumbnail: null,
  },
});

const mkLink = (key: string, from_kind: 'item' | 'page', from_key: string, to_kind: 'item' | 'page', to_key: string, label: string): ItemLinkRec => ({
  key,
  page: null,
  version: 1,
  author: 'alice',
  ts_ms: 2000,
  data: { from_kind, from_key, to_kind, to_key, label, notes: '' },
});

describe('reading connections helpers', () => {
  it('normalizes rotation and builds CSS transforms/filters', () => {
    expect(normalizeRot(-90)).toBe(270);
    expect(normalizeRot(450)).toBe(90);
    expect(normalizeRot(360)).toBe(0);
    expect(itemCssTransform({ rotation: 90, mirror: true })).toBe('rotate(90deg) scaleX(-1)');
    expect(itemCssTransform({ rotation: 0 })).toBeNull();
    expect(itemCssFilter({ invert: true, contrast: 1.5 })).toBe('contrast(1.50) invert(1)');
    expect(transformSummary({ rotation: 90, invert: true })).toBe('90° · inverted');
  });

  it('generates collision-free item and link keys', () => {
    expect(newItemKey('p2', 'Left small motif', [])).toBe('p2-left-small-motif');
    expect(newItemKey('p2', 'Left small motif', ['p2-left-small-motif'])).toBe('p2-left-small-motif-2');
    const lk = newLinkKey('item', 'a', 'item', 'b', []);
    expect(lk).toBe('lk-item-a--item-b');
    expect(newLinkKey('item', 'a', 'item', 'b', [lk])).toBe('lk-item-a--item-b-2');
  });

  it('resolves bidirectional links for both endpoints', () => {
    const a = mkItem('p2-motif', 'p2', 'Small motif', ['motif']);
    const b = mkItem('p3-motif', 'p3', 'Motif sketch', ['motif', 'sketch']);
    const map = new Map([[a.key, a], [b.key, b]]);
    const links = [
      mkLink('lk1', 'item', 'p2-motif', 'item', 'p3-motif', 'motif vs small object'),
      mkLink('lk2', 'item', 'p2-motif', 'page', 'p3', 'source page'),
    ];
    const fromA = linksForItem(links, 'p2-motif', map);
    expect(fromA).toHaveLength(2);
    expect(fromA[0]).toMatchObject({ direction: 'out', otherKind: 'item', otherKey: 'p3-motif', label: 'motif vs small object' });
    expect(fromA[0].otherItem?.data.title).toBe('Motif sketch');
    const fromB = linksForItem(links, 'p3-motif', map);
    expect(fromB).toHaveLength(1);
    expect(fromB[0]).toMatchObject({ direction: 'in', otherKind: 'item', otherKey: 'p2-motif', label: 'motif vs small object' });
  });

  it('aggregates tags and filters items by tag and query', () => {
    const items = [
      mkItem('a', 'p2', 'Small motif', ['motif', 'figure']),
      mkItem('b', 'p3', 'Motif sketch', ['motif', 'ornament']),
      mkItem('c', 'f20v', 'Notched root', ['root']),
    ];
    expect(allItemTags(items)).toEqual([
      { tag: 'motif', count: 2 },
      { tag: 'figure', count: 1 },
      { tag: 'ornament', count: 1 },
      { tag: 'root', count: 1 },
    ]);
    expect(filterItems(items, 'motif', '').map((x) => x.key)).toEqual(['a', 'b']);
    expect(filterItems(items, 'motif', 'p3').map((x) => x.key)).toEqual(['b']);
    expect(allPaletteTags({ groups: [{ name: 'Motifs', tags: ['motif', 'star'] }], templates: [{ name: 'Motif', tag: 'motif', fields: [] }] })).toEqual(['motif', 'star']);
  });

  it('round-trips compare targets', () => {
    expect(decodeCompareTarget(encodeCompareTarget({ kind: 'page', page: 'p2' }))).toEqual({ kind: 'page', page: 'p2' });
    expect(decodeCompareTarget(encodeCompareTarget({ kind: 'item', key: 'p3-motif' }))).toEqual({ kind: 'item', key: 'p3-motif' });
    expect(decodeCompareTarget('invalid')).toBeNull();
  });
});
