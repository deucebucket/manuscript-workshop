import type { ChatJob } from './api';

export type ChatUpdate =
  | { type: 'queue'; jobs: ChatJob[] }
  | { type: 'delta'; conversation: string; job: number; text: string }
  | { type: 'done'; conversation: string; job: number; message_id: number; outcome: string };

/** Live assistant updates; reconnects with backoff. */
export function openChatStream(onUpdate: (u: ChatUpdate) => void, onStatus?: (up: boolean) => void): { close(): void } {
  let src: EventSource | null = null;
  let closed = false;
  let attempt = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const connect = () => {
    if (closed) return;
    const s = new EventSource('/api/chat/stream');
    src = s;
    for (const name of ['queue', 'delta', 'done']) {
      s.addEventListener(name, (e) => { attempt = 0; onStatus?.(true); onUpdate(JSON.parse((e as MessageEvent).data)); });
    }
    s.onerror = () => {
      if (s !== src || closed) return;
      s.close();
      onStatus?.(false);
      timer = setTimeout(connect, Math.min(15000, 500 * 2 ** Math.min(attempt++, 10)));
    };
  };
  connect();
  return { close() { closed = true; clearTimeout(timer); src?.close(); } };
}

/** 0-based place of `job` in the queue (0 = being answered), or -1. */
export function queuePosition(jobs: ChatJob[], job: number | null): number {
  return job === null ? -1 : jobs.findIndex((j) => j.job === job);
}

/** A new conversation id the server accepts (1-64 of A-Z a-z 0-9 . _ : -). */
export function newConversationId(now = Date.now(), rand = Math.random()): string {
  return `c-${now.toString(36)}-${Math.floor(rand * 36 ** 6).toString(36)}`;
}

/**
 * Keeps the docked panel and pop-out windows on the same conversation and
 * tells the pop-out which page the main window shows.
 */
export const CHAT_CHANNEL = 'workshop-chat';
export type ChatSync = { type: "page"; pageId: string | null } | { type: "conversation"; id: string };
