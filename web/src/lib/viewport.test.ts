import { describe, expect, it } from 'vitest';
import { shellHeight } from './viewport';

describe('shellHeight', () => {
  it('leaves the shell to CSS when the visual viewport is the whole window', () => {
    expect(shellHeight(915, { height: 915, scale: 1 })).toBeNull();
    expect(shellHeight(915, null)).toBeNull();
  });
  it('takes the visible height when the keyboard covers part of the window', () => {
    expect(shellHeight(915, { height: 512.4, scale: 1 })).toBe(512);
  });
  it('ignores a pinch-zoom', () => {
    expect(shellHeight(915, { height: 400, scale: 2 })).toBeNull();
  });
});
