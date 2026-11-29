import { describe, expect, it } from 'vitest';
import { tilesBase } from './api';

describe('tilesBase', () => {
  it('prefers the versioned URL and falls back to the plain one', () => {
    expect(tilesBase({ tiles_url: '/iiif/m/p', tiles_versioned: '/tiles/m/p/abc' })).toBe('/tiles/m/p/abc');
    expect(tilesBase({ tiles_url: '/iiif/m/p' })).toBe('/iiif/m/p');
  });
});
