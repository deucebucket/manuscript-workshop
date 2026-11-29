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
    expect(newItemKey('f8v', 'Figure holding a leaf', [])).toBe('f8v-figure-holding-a-leaf');
    expect(newItemKey('f8v', 'Figure holding a leaf', ['f8v-figure-holding-a-leaf'])).toBe('f8v-figure-holding-a-leaf-2');
    const lk = newLinkKey('item', 'a', 'item', 'b', []);
    expect(lk).toBe('lk-item-a--item-b');
    expect(newLinkKey('item', 'a', 'item', 'b', [lk])).toBe('lk-item-a--item-b-2');
  });

  it('resolves bidirectional links for both endpoints', () => {
    const a = mkItem('f8v-leaf', 'f8v', 'Held leaf', ['leaf']);
    const b = mkItem('f3v-leaf', 'f3v', 'Leaf plant', ['leaf', 'plant']);
    const map = new Map([[a.key, a], [b.key, b]]);
    const links = [
      mkLink('lk1', 'item', 'f8v-leaf', 'item', 'f3v-leaf', 'leaf vs held object'),
      mkLink('lk2', 'item', 'f8v-leaf', 'page', 'f3v', 'source page'),
    ];
    const fromA = linksForItem(links, 'f8v-leaf', map);
    expect(fromA).toHaveLength(2);
    expect(fromA[0]).toMatchObject({ direction: 'out', otherKind: 'item', otherKey: 'f3v-leaf', label: 'leaf vs held object' });
    expect(fromA[0].otherItem?.data.title).toBe('Leaf plant');
    const fromB = linksForItem(links, 'f3v-leaf', map);
    expect(fromB).toHaveLength(1);
    expect(fromB[0]).toMatchObject({ direction: 'in', otherKind: 'item', otherKey: 'f8v-leaf', label: 'leaf vs held object' });
  });

  it('aggregates tags and filters items by tag and query', () => {
    const items = [
      mkItem('a', 'f8v', 'Held leaf', ['leaf', 'figure']),
      mkItem('b', 'f3v', 'Leaf plant', ['leaf', 'botanical']),
      mkItem('c', 'f20v', 'Notched root', ['root']),
    ];
    expect(allItemTags(items)).toEqual([
      { tag: 'leaf', count: 2 },
      { tag: 'botanical', count: 1 },
      { tag: 'figure', count: 1 },
      { tag: 'root', count: 1 },
    ]);
    expect(filterItems(items, 'leaf', '').map((x) => x.key)).toEqual(['a', 'b']);
    expect(filterItems(items, 'leaf', 'f3v').map((x) => x.key)).toEqual(['b']);
    expect(allPaletteTags({ groups: [{ name: 'Motifs', tags: ['leaf', 'star'] }], templates: [{ name: 'Pod', tag: 'leaf', fields: [] }] })).toEqual(['leaf', 'star']);
  });

  it('round-trips compare targets', () => {
    expect(decodeCompareTarget(encodeCompareTarget({ kind: 'page', page: 'f8v' }))).toEqual({ kind: 'page', page: 'f8v' });
    expect(decodeCompareTarget(encodeCompareTarget({ kind: 'item', key: 'f3v-leaf' }))).toEqual({ kind: 'item', key: 'f3v-leaf' });
    expect(decodeCompareTarget('invalid')).toBeNull();
  });
});
