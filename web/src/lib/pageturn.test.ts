import { describe, expect, it, vi } from 'vitest';
import { coalesce, stepIndex, TurnQueue } from './pageturn';

describe('page turns', () => {
  it('clamps at both ends', () => {
    expect(stepIndex(0, -1, 5)).toBeNull();
    expect(stepIndex(4, 1, 5)).toBeNull();
    expect(stepIndex(2, 1, 5)).toBe(3);
    expect(stepIndex(-1, 1, 5)).toBe(0);
    expect(stepIndex(0, 1, 0)).toBeNull();
  });
  it('counts rapid clicks from the page asked for, so none is dropped', () => {
    let t = 0;
    const q = new TurnQueue(() => t);
    const got: (number | null)[] = [];
    for (let i = 0; i < 30; i++) got.push(q.step(0, 1, 100));   // the route has not moved yet
    expect(got.at(-1)).toBe(30);
    expect(new Set(got).size).toBe(30);
    expect(q.canStep(0, 1, 100)).toBe(true);
    q.arrived(12);                // an intermediate page arriving keeps the target
    expect(q.pending).toBe(30);
    q.arrived(30);
    expect(q.pending).toBeNull();
  });
  it('forgets a turn the route never reached', () => {
    let t = 0;
    const q = new TurnQueue(() => t, 1500);
    q.step(5, 1, 10);
    t = 2000;
    expect(q.step(2, 1, 10)).toBe(3);
  });
  it('loads the first turn at once and only the last of a burst', () => {
    vi.useFakeTimers();
    const fn = vi.fn();
    const c = coalesce(fn, 180);
    c.call('p1');
    expect(fn).toHaveBeenCalledWith('p1');
    c.call('p2'); c.call('p3'); c.call('p4');
    expect(fn).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(200);
    expect(fn).toHaveBeenLastCalledWith('p4');
    expect(fn).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(400);
    c.call('p4');                 // idle again: loads at once
    expect(fn).toHaveBeenCalledTimes(3);
    c.reset();
    c.call('p4');
    expect(fn).toHaveBeenCalledTimes(4);
    vi.useRealTimers();
  });
});
