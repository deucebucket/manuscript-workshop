import { describe, expect, it } from 'vitest';
import { authorKind, authorName, controlLevel } from './authors';

describe('authors', () => {
  it('classifies by prefix', () => {
    expect(authorKind('alice')).toBe('human');
    expect(authorKind('agent:smoke')).toBe('agent');
    expect(authorKind('model:gemma')).toBe('model');
    expect(authorName('agent:smoke')).toBe('smoke');
    expect(authorName('alice')).toBe('alice');
  });
  it('findings default to controls: none', () => {
    expect(controlLevel({ tags: [] })).toBe('none');
    expect(controlLevel({ tags: ['controls:self-reported'] })).toBe('self-reported');
  });
});
