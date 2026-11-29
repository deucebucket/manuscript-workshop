import type { Annotation } from './api';

export type AuthorKind = 'human' | 'agent' | 'model';

/** `<name>` is a human user, `agent:<n>` an agent, `model:<n>` a model. */
export function authorKind(author: string): AuthorKind {
  if (author.startsWith('agent:')) return 'agent';
  if (author.startsWith('model:')) return 'model';
  return 'human';
}

/** The name without its `agent:` / `model:` prefix. */
export function authorName(author: string): string {
  const i = author.indexOf(':');
  return i < 0 ? author : author.slice(i + 1);
}

export type ControlLevel = 'none' | 'self-reported';

/**
 * The control badge every finding carries. This plan has no evidence gate, so
 * a finding is `self-reported` only if its author tagged it
 * `controls:self-reported`; otherwise `none`.
 */
export function controlLevel(a: Pick<Annotation, 'tags'>): ControlLevel {
  return a.tags.includes('controls:self-reported') ? 'self-reported' : 'none';
}
