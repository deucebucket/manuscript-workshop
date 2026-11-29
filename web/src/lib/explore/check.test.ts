import { describe, expect, it } from 'vitest';
import { answerNote, answers, checkDone, optionsFor, orderedReadings, CHECK_TAG } from './check';
import type { CheckItem, Task } from './types';

const item = (id: string): CheckItem => ({ id, line: 'f2r.5', j: 3, region: { page: 'f2r', x: 0.1, y: 0.1, w: 0.1, h: 0.1 },
  readings: [{ label: 'Machine', text: 'o' }, { label: 'Reference', text: 'y' }, { label: 'Second', text: 'y' }] });
const task = { key: 't1', data: { title: 't', kind: 'check', why: 'w', region: item('a').region, check: { items: [item('a'), item('b')] } } } as unknown as Task;
const note = (id: string, a: string, t: number) => ({ tags: [CHECK_TAG], fields: { task: 't1', item: id, answer: a }, created_ms: t });

describe('check the reading', () => {
  it('is done only when every item is answered; latest answer wins', () => {
    expect(checkDone(task, [note('a', 'Reference', 1)])).toBe(false);
    expect(checkDone(task, [note('a', 'Reference', 1), note('b', 'Machine', 2)])).toBe(true);
    expect(answers([note('a', 'Reference', 1), note('a', 'Machine', 5)], 't1').get('a')).toBe('Machine');
    expect(answers([note('a', 'Reference', 1)], 'other').size).toBe(0);
  });
  it('adds a none option once', () => {
    expect(optionsFor(null, item('a'))).toEqual(['Machine', 'Reference', 'Second', 'None / unclear']);
    expect(optionsFor(['A', 'None / unclear'], item('a'))).toEqual(['A', 'None / unclear']);
  });
  it('orders readings stably and keeps them all', () => {
    const a = orderedReadings(item('x')).map((r) => r.label);
    expect(a).toEqual(orderedReadings(item('x')).map((r) => r.label));
    expect([...a].sort()).toEqual(['Machine', 'Reference', 'Second']);
  });
  it('tags the saved note so answers can be collected', () => {
    const n = answerNote(task, item('a'), 'Reference', 'r1');
    expect(n.tags).toContain('check-reading');
    expect(n.tags).toContain('task:t1');
    expect(n.fields).toMatchObject({ item: 'a', line: 'f2r.5', j: 3, answer: 'Reference' });
  });
});
