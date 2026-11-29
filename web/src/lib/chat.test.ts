import { describe, expect, it } from 'vitest';
import { newConversationId, queuePosition } from './chat';

describe('chat helpers', () => {
  it('finds a job in the queue', () => {
    const jobs = [{ job: 4, conversation: 'a' }, { job: 7, conversation: 'b' }];
    expect(queuePosition(jobs, 7)).toBe(1);
    expect(queuePosition(jobs, 4)).toBe(0);
    expect(queuePosition(jobs, 9)).toBe(-1);
    expect(queuePosition(jobs, null)).toBe(-1);
  });
  it('makes ids the server accepts', () => {
    const id = newConversationId(1_700_000_000_000, 0.5);
    expect(id).toMatch(/^[A-Za-z0-9._:-]{1,64}$/);
    expect(newConversationId(1, 0.1)).not.toBe(newConversationId(1, 0.2));
  });
});
