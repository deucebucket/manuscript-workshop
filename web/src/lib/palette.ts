import type { NoteFields, Palette, Template } from './api';

/** Add `tag` to the group `group` (created at the end if missing); no duplicates. */
export function addPreset(p: Palette, tag: string, group = 'Mine'): Palette {
  const t = tag.trim();
  if (!t) return p;
  const groups = p.groups.map((g) => ({ ...g, tags: [...g.tags] }));
  let g = groups.find((x) => x.name === group);
  if (!g) { g = { name: group, tags: [] }; groups.push(g); }
  if (!g.tags.includes(t)) g.tags.push(t);
  return { ...p, groups };
}

/** Group editor text: "Name" line, then one tag per line; groups separated by a blank line. */
export function groupsToText(p: Palette): string {
  return p.groups.map((g) => [g.name, ...g.tags].join('\n')).join('\n\n');
}

export function textToGroups(text: string): Palette['groups'] {
  return text
    .split(/\n\s*\n/)
    .map((block) => block.split('\n').map((l) => l.trim()).filter(Boolean))
    .filter((lines) => lines.length > 0)
    .map(([name, ...tags]) => ({ name, tags: [...new Set(tags)] }));
}

/** The template a note was made from (its text equals the template's tag). */
export const templateFor = (p: Palette | null, body: string): Template | null =>
  p?.templates.find((t) => t.tag === body) ?? null;

/** Rows to show for a note's fields: template order and labels first, then any other keys; blanks as "—". */
export function fieldRows(fields: NoteFields | null | undefined, t: Template | null): [string, string][] {
  if (!fields && !t) return [];
  const f = fields ?? {};
  const show = (v: unknown) => (v === null || v === undefined || v === '' || (Array.isArray(v) && v.length === 0)) ? '—'
    : Array.isArray(v) ? v.join(', ') : String(v);
  const rows: [string, string][] = (t?.fields ?? []).map((d) => [d.label, show(f[d.key])]);
  for (const [k, v] of Object.entries(f)) if (!t?.fields.some((d) => d.key === k)) rows.push([k, show(v)]);
  return rows;
}
