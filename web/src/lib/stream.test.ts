import { describe, expect, it, vi } from 'vitest';
import { backoffMs, openStream, type SourceLike } from './stream';

class FakeSource implements SourceLike {
  static all: FakeSource[] = [];
  listeners = new Map<string, (e: { data: string; lastEventId: string }) => void>();
  onerror: (() => void) | null = null;
  closed = false;
  constructor(public url: string) { FakeSource.all.push(this); }
  addEventListener(name: string, fn: (e: { data: string; lastEventId: string }) => void) { this.listeners.set(name, fn); }
  close() { this.closed = true; }
  emit(name: string, seq: number, payload: unknown = {}) {
    this.listeners.get(name)?.({ data: JSON.stringify({ seq, kind: name, payload }), lastEventId: String(seq) });
  }
}

describe('backoffMs', () => {
  it('grows and is capped', () => {
    expect(backoffMs(0)).toBe(500);
    expect(backoffMs(1)).toBe(1000);
    expect(backoffMs(20)).toBe(15000);
  });
});

describe('openStream', () => {
  it('delivers events, tracks the last seq, and reconnects from the log', async () => {
    FakeSource.all = [];
    vi.useFakeTimers();
    const got: number[] = [];
    const catchUp = vi.fn(async (since: number) => [{ seq: since + 1, ts_ms: 0, author: 'alice', kind: 'annotation.created', payload: {} }]);
    const s = openStream({
      kinds: ['annotation.created'],
      onEvent: (e) => got.push(e.seq),
      catchUp,
      make: (u) => new FakeSource(u),
    });
    FakeSource.all[0].emit('annotation.created', 5);
    expect(s.lastSeq()).toBe(5);
    FakeSource.all[0].onerror!();
    await vi.advanceTimersByTimeAsync(600);
    expect(FakeSource.all.length).toBe(2);
    expect(catchUp).toHaveBeenCalledWith(5);
    expect(got).toEqual([5, 6]);
    s.close();
    expect(FakeSource.all[1].closed).toBe(true);
    vi.useRealTimers();
  });

  it('drops an event it already saw', () => {
    FakeSource.all = [];
    const got: number[] = [];
    openStream({ kinds: ['focus'], onEvent: (e) => got.push(e.seq), catchUp: async () => [], make: (u) => new FakeSource(u) });
    FakeSource.all[0].emit('focus', 3);
    FakeSource.all[0].emit('focus', 3);
    expect(got).toEqual([3]);
  });
});
