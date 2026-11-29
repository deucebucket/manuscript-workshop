import { describe, expect, it } from 'vitest';
import { preview, pushRecent } from './stamp';

describe('recent notes', () => {
  it('puts the newest first without duplicates and caps the list', () => {
    let l: string[] = [];
    for (const b of ['items: ring', 'hair: covered', 'items: ring', '  ', 'water: pool']) l = pushRecent(l, b);
    expect(l).toEqual(['water: pool', 'items: ring', 'hair: covered']);
    for (let i = 0; i < 20; i++) l = pushRecent(l, `n${i}`);
    expect(l.length).toBe(8);
    expect(l[0]).toBe('n19');
  });
  it('shortens long text for the banner', () => {
    expect(preview('short')).toBe('short');
    expect(preview('x'.repeat(50)).length).toBe(40);
  });
});
