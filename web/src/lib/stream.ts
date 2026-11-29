import type { WsEvent } from './api';

/** The part of EventSource this wrapper uses (so tests can fake it). */
export interface SourceLike {
  addEventListener(name: string, fn: (e: { data: string; lastEventId: string }) => void): void;
  onerror: (() => void) | null;
  close(): void;
}

export interface StreamOptions {
  /** Event names to listen for (SSE delivers named events only to named listeners). */
  kinds: string[];
  onEvent: (e: WsEvent) => void;
  /** Events after `since`, oldest first (GET /api/events). */
  catchUp: (since: number) => Promise<WsEvent[]>;
  /** Called with true when the stream is connected, false when it dropped. */
  onStatus?: (connected: boolean) => void;
  make?: (url: string) => SourceLike;
  url?: string;
}

export interface Stream { lastSeq(): number; close(): void }

/** Reconnect delay: 0.5 s, doubling, capped at 15 s. */
export function backoffMs(attempt: number): number {
  return Math.min(15000, 500 * 2 ** Math.min(attempt, 10));
}

/**
 * SSE with exactly-once delivery by `seq`. A browser cannot set Last-Event-ID
 * on a new EventSource, so after a drop we open a fresh stream, read the log
 * from the last seq we saw, and hold live events until that catch-up is
 * delivered. Anything at or below the last seq is dropped.
 */
export function openStream(opts: StreamOptions): Stream {
  const make = opts.make ?? ((u: string) => new EventSource(u) as unknown as SourceLike);
  let last = -1;
  let source: SourceLike | null = null;
  let closed = false;
  let attempt = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let held: WsEvent[] | null = null;

  const deliver = (e: WsEvent) => {
    if (e.seq <= last) return;
    last = e.seq;
    opts.onEvent(e);
  };

  const connect = (resume: boolean) => {
    if (closed) return;
    const src = make(opts.url ?? '/api/stream');
    source = src;
    if (resume && last >= 0) held = [];
    for (const kind of opts.kinds) {
      src.addEventListener(kind, (m) => {
        if (src !== source) return;
        attempt = 0;
        opts.onStatus?.(true);
        const e = JSON.parse(m.data) as WsEvent;
        if (held) held.push(e);
        else deliver(e);
      });
    }
    src.onerror = () => {
      if (src !== source || closed) return;
      src.close();
      opts.onStatus?.(false);
      timer = setTimeout(() => connect(true), backoffMs(attempt++));
    };
    if (resume && last >= 0) {
      opts.catchUp(last).then(
        (events) => {
          if (closed || src !== source) return;
          events.forEach(deliver);
          const buffered = held ?? [];
          held = null;
          buffered.forEach(deliver);
          opts.onStatus?.(true);
        },
        () => src.onerror?.(),
      );
    }
  };

  connect(false);
  return {
    lastSeq: () => last,
    close() {
      closed = true;
      clearTimeout(timer);
      source?.close();
    },
  };
}
