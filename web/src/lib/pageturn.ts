// Page turns that never drop a click and never lock the buttons.
//
// The route changes at once on every click (the title follows), each click counting from the page
// the previous click asked for, not from the page that has finished loading. Loading is coalesced:
// the first turn loads at once, turns that follow within `quietMs` load only the last page asked for.

/** The index `delta` pages on from `base`, clamped to the book; null when it would not move. */
export function stepIndex(base: number, delta: number, count: number): number | null {
  if (count <= 0) return null;
  const to = Math.max(0, Math.min(count - 1, base + delta));
  return to === base ? null : to;
}

export class TurnQueue {
  /** The page asked for and not yet shown in the route. */
  pending: number | null = null;
  private at = 0;

  /** `now` is a clock; a pending turn the route never reached is forgotten after `staleMs`. */
  constructor(private now: () => number = () => Date.now(), private staleMs = 1500) {}

  private base(current: number): number {
    if (this.pending !== null && this.now() - this.at > this.staleMs) this.pending = null;
    return this.pending ?? current;
  }

  /** One click: the index to go to, or null at either end of the book. */
  step(current: number, delta: number, count: number): number | null {
    const to = stepIndex(this.base(current), delta, count);
    if (to !== null) { this.pending = to; this.at = this.now(); }
    return to;
  }

  /** The route now shows `index`: forget the pending turn when it was this one (or nothing is pending). */
  arrived(index: number): void {
    if (this.pending === index) this.pending = null;
  }

  /** Buttons stay enabled while a turn is in flight; they reflect where the reader is heading. */
  canStep(current: number, delta: number, count: number): boolean {
    return stepIndex(this.base(current), delta, count) !== null;
  }
}

type Timer = ReturnType<typeof setTimeout>;

/** Runs `fn` at once when idle; calls during the next `quietMs` are folded into one trailing call
 *  with the latest key. A call with the key that already ran is not repeated. */
export interface Timers { set(fn: () => void, ms: number): Timer; clear(t: Timer): void }
// Wrapped: calling setTimeout as a method of another object throws "Illegal invocation" in browsers.
const realTimers: Timers = { set: (fn, ms) => setTimeout(fn, ms), clear: (t) => clearTimeout(t) };

export function coalesce<K>(fn: (key: K) => void, quietMs = 180, timers: Timers = realTimers) {
  let timer: Timer | null = null;
  let last: K | undefined;
  let queued: { key: K } | null = null;
  const arm = () => {
    timer = timers.set(() => {
      timer = null;
      if (queued) {
        const k = queued.key;
        queued = null;
        if (k !== last) { last = k; fn(k); arm(); }
      }
    }, quietMs);
  };
  return {
    call(key: K) {
      if (timer === null) { last = key; fn(key); arm(); return; }
      queued = { key };
    },
    /** Forget what ran, so the same key loads again (a retry). */
    reset() { if (timer !== null) timers.clear(timer); timer = null; queued = null; last = undefined; },
  };
}
