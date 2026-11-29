/** "Check the reading": one answer per item, saved as a note; the queue is done when every item has one. */
import type { NoteRow } from './progress';
import { EXPLORE_TAG, taskOf, taskTag } from './progress';
import type { CheckItem, CheckReading, Task } from './types';

/** Tag on every answer, so the answers can be collected later. */
export const CHECK_TAG = 'check-reading';
export const NONE_OPTION = 'None / unclear';

/** Answers of one reader to one task: item id -> latest answer. */
export function answers(notes: Pick<NoteRow, 'tags' | 'fields' | 'created_ms'>[], taskKey: string): Map<string, string> {
  const out = new Map<string, { a: string; t: number }>();
  for (const n of notes) {
    if (!n.tags.includes(CHECK_TAG) || taskOf(n) !== taskKey) continue;
    const id = n.fields?.item, a = n.fields?.answer;
    if (typeof id !== 'string' || typeof a !== 'string') continue;
    const prev = out.get(id);
    if (!prev || n.created_ms >= prev.t) out.set(id, { a, t: n.created_ms });
  }
  return new Map([...out].map(([k, v]) => [k, v.a]));
}

/** Every item of a check task has an answer among these notes. */
export function checkDone(task: Pick<Task, 'key' | 'data'>, notes: Pick<NoteRow, 'tags' | 'fields' | 'created_ms'>[]): boolean {
  const items = task.data.check?.items ?? [];
  if (!items.length) return false;
  const a = answers(notes, task.key);
  return items.every((i) => a.has(i.id));
}

/** The answer choices: the item's reading labels (de-duplicated), or the task's own list, then "None / unclear". */
export function optionsFor(options: string[] | null | undefined, item: CheckItem): string[] {
  const base = options?.length ? options : [...new Set(item.readings.map((r) => r.label))];
  return base.includes(NONE_OPTION) ? base : [...base, NONE_OPTION];
}

/** A stable shuffle of the readings per item, so the machine's reading is not always first. */
export function orderedReadings(item: CheckItem): CheckReading[] {
  const h = (s: string) => { let x = 2166136261; for (let i = 0; i < s.length; i++) x = Math.imul(x ^ s.charCodeAt(i), 16777619); return x >>> 0; };
  return [...item.readings].sort((a, b) => h(item.id + a.label) - h(item.id + b.label));
}

/** The note body and fields for one answer. */
export function answerNote(task: Pick<Task, 'key'>, item: CheckItem, choice: string, run: string) {
  const readings = item.readings.map((r) => `${r.label}=${r.text}`).join('; ');
  return {
    body: `Check the reading, ${item.line ?? item.id}${item.j != null ? ` unit ${item.j}` : ''}: the ink matches "${choice}". (${readings})`,
    tags: [EXPLORE_TAG, taskTag(task.key), CHECK_TAG],
    fields: { task: task.key, run, item: item.id, line: item.line ?? null, j: item.j ?? null, answer: choice, readings },
  };
}
