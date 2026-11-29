import { describe, expect, it } from 'vitest';
import type { Palette } from './api';
import { addPreset, fieldRows, groupsToText, textToGroups } from './palette';

const t = { name: 'Woman', tag: 'woman', fields: [
  { key: 'hair', label: 'Hair', type: 'choice' as const, options: ['loose', 'covered'] },
  { key: 'items', label: 'Items', type: 'multi' as const, options: ['ring', 'cup'] },
  { key: 'notes', label: 'Notes', type: 'text' as const, options: [] }] };

describe('palette', () => {
  it('adds a preset once, to a new or existing group', () => {
    let p: Palette = { groups: [{ name: 'Common', tags: ['pipe'] }], templates: [] };
    p = addPreset(p, 'spout: drip');
    p = addPreset(p, 'spout: drip');
    expect(p.groups).toEqual([{ name: 'Common', tags: ['pipe'] }, { name: 'Mine', tags: ['spout: drip'] }]);
    expect(addPreset(p, 'pipe', 'Common').groups[0].tags).toEqual(['pipe']);
  });
  it('round-trips the group editor text', () => {
    const groups = [{ name: 'Common', tags: ['woman', 'pipe'] }, { name: 'Hair', tags: ['hair: loose'] }];
    expect(textToGroups(groupsToText({ groups, templates: [] }))).toEqual(groups);
    expect(textToGroups('A\nx\nx\n\n\n  \nB')).toEqual([{ name: 'A', tags: ['x'] }, { name: 'B', tags: [] }]);
  });
  it('shows fields in template order with blanks as a dash', () => {
    expect(fieldRows({ hair: 'covered', items: ['ring', 'cup'], extra: 3 }, t)).toEqual([
      ['Hair', 'covered'], ['Items', 'ring, cup'], ['Notes', '—'], ['extra', '3']]);
    expect(fieldRows(null, null)).toEqual([]);
  });
});
