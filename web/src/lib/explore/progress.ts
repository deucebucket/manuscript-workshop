/** Progress from what was saved: tasks done, pages explored, ideas tested, days in a row. */

/** One saved note as `/notes/export` returns it. */
export interface NoteRow {
  id: number; page: string; author: string; kind: string; body: string; x: number | null; y: number | null;
  tags: string[]; parent: number | null; fields: Record<string, unknown> | null; created_ms: number;
}

export const EXPLORE_TAG = 'explore';
export const taskTag = (id: string) => `task:${id}`;

/** The task id a note answers, if any. */
export function taskOf(n: Pick<NoteRow, 'tags' | 'fields'>): string | null {
  const f = n.fields?.task;
  if (typeof f === 'string' && f) return f;
  const t = n.tags.find((x) => x.startsWith('task:'));
  return t ? t.slice(5) : null;
}

/** Local calendar day as YYYY-MM-DD. */
export function dayOf(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/** Days in a row with any activity, ending today or yesterday (a streak survives until a day is missed). */
export function streak(times: number[], now = Date.now()): number {
  const days = new Set(times.map(dayOf));
  const d = new Date(now);
  if (!days.has(dayOf(+d))) d.setDate(d.getDate() - 1);
  let n = 0;
  while (days.has(dayOf(+d))) { n++; d.setDate(d.getDate() - 1); }
  return n;
}

export interface Progress { tasksDone: Set<string>; pages: Set<string>; notes: number; ideasTested: number; streak: number }

export function progress(notes: NoteRow[], me: string, ideas: { author: string; ts_ms: number; data: { status?: string; checked?: unknown; prereg?: unknown } }[], now = Date.now()): Progress {
  const mine = notes.filter((n) => n.author === me);
  const explore = mine.filter((n) => n.tags.includes(EXPLORE_TAG));
  const myIdeas = ideas.filter((i) => i.author === me);
  return {
    tasksDone: new Set(explore.map(taskOf).filter((t): t is string => !!t)),
    pages: new Set(mine.map((n) => n.page)),
    notes: mine.length,
    ideasTested: myIdeas.filter((i) => i.data.checked || i.data.prereg).length,
    streak: streak([...mine.map((n) => n.created_ms), ...myIdeas.map((i) => i.ts_ms)], now),
  };
}

/** A new run id: one per attempt at a task, so attempts stay apart. */
export const runId = (now = Date.now()) => `r${now.toString(36)}`;
