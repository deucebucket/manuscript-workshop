<script lang="ts">
  /** Everything the reader tagged or built, and which research used it. */
  import { api, type Finding, type RecordView } from '../api';
  import type { Composition } from '../lab';
  import { taskOf, type NoteRow } from './progress';
  import { ago, isUrl } from './explain';
  import type { Task, Use } from './types';

  let { m, me, myNotes, uses, tasks }: { m: string; me: string; myNotes: NoteRow[]; uses: Use[]; tasks: Task[] } = $props();

  let comps = $state<RecordView<Composition>[]>([]);
  let findings = $state<Finding[]>([]);
  $effect(() => {
    api.compositions(m).then((cs) => (comps = cs.filter((c) => c.author === me).sort((a, b) => b.ts_ms - a.ts_ms)), () => {});
    api.findings(m).then((fs) => (findings = fs), () => {});
  });

  const lc = (s: string) => s.toLowerCase().replace(/[.,;:!?]+$/, '');

  /** A use claims a note when it names its id, or its page plus one of its tags or its task. */
  function claims(u: Use, n: NoteRow): boolean {
    const d = u.data;
    if (d.annotations?.includes(n.id)) return true;
    if (d.authors?.length && !d.authors.includes(n.author)) return false;
    const onPage = !d.pages?.length || d.pages.includes(n.page);
    if (!onPage) return false;
    const t = taskOf(n);
    if (t && d.tasks?.includes(t)) return true;
    const tags = new Set(n.tags.map(lc));
    return !!d.tags?.some((x) => tags.has(lc(x)));
  }

  const used = $derived(uses
    .map((u) => ({ u, notes: myNotes.filter((n) => claims(u, n)) }))
    .filter((x) => x.notes.length)
    .sort((a, b) => b.u.ts_ms - a.u.ts_ms));
  const usedIds = $derived(new Set(used.flatMap((x) => x.notes.map((n) => n.id))));

  const byPage = $derived.by(() => {
    const g = new Map<string, NoteRow[]>();
    for (const n of [...myNotes].sort((a, b) => b.created_ms - a.created_ms)) g.set(n.page, [...(g.get(n.page) ?? []), n]);
    return [...g.entries()];
  });

  /** Findings on the same page that mention one of the reader's tags there (a lead, not a claim of use). */
  function related(page: string, notes: NoteRow[]): Finding[] {
    const tags = [...new Set(notes.flatMap((n) => n.tags).filter((t) => t !== 'explore' && !t.startsWith('task:')).map(lc))].filter((t) => t.length > 2);
    if (!tags.length) return [];
    return findings.filter((f) => f.page === page && tags.some((t) => `${f.data.title} ${f.data.tags.join(' ')} ${f.data.body}`.toLowerCase().includes(t))).slice(0, 3);
  }

  const taskTitle = (k: string | null) => (k ? tasks.find((t) => t.key === k)?.data.title ?? k : null);
  const label = (n: NoteRow) => {
    const tags = n.tags.filter((t) => t !== 'explore' && !t.startsWith('task:'));
    return `${tags.length ? tags.join(' + ') : n.kind}${n.body ? ` · ${n.body.slice(0, 80)}` : ''}`;
  };
  const pageHref = (p: string) => `#/m/${encodeURIComponent(m)}/p/${encodeURIComponent(p)}`;
  const short = (notes: NoteRow[]) => {
    const pages = [...new Set(notes.map((n) => n.page))];
    const tags = [...new Set(notes.flatMap((n) => n.tags).filter((t) => t !== 'explore' && !t.startsWith('task:')))];
    return `${pages.join(', ')}${tags.length ? ` ${tags.slice(0, 4).join(' + ')}` : ''}`;
  };
</script>

<section class="contrib">
  <p class="summary">
    You have <b>{myNotes.length}</b> notes on <b>{byPage.length}</b> pages{comps.length ? `, ${comps.length} Lab builds` : ''}.
    {#if usedIds.size}<b>{usedIds.size}</b> of your notes went into research.{:else}None is linked to a test yet; links appear here when a round uses them.{/if}
  </p>

  {#if used.length}
    <h3>Used in research</h3>
    <ul class="uses">
      {#each used as { u, notes } (u.key)}
        <li>
          <p class="line">Your <b>{short(notes)}</b> → {u.data.round ? `round ${u.data.round}` : 'research'}: <b>{u.data.title}</b></p>
          {#if u.data.summary}<p class="sum">{u.data.summary}</p>{/if}
          <p class="meta">{notes.length} of your notes{#if isUrl(u.data.source)}{' '}· <a href={u.data.source} target="_blank" rel="noopener">report</a>{/if}</p>
        </li>
      {/each}
    </ul>
  {/if}

  <h3>Everything you tagged</h3>
  {#if !byPage.length}<p class="muted">Nothing yet. Every investigation you finish lands here.</p>{/if}
  <div class="pages">
    {#each byPage as [page, notes] (page)}
      {@const rel = related(page, notes)}
      <details>
        <summary><span class="pg">{page}</span><span class="n">{notes.length} {notes.length === 1 ? 'note' : 'notes'}</span>{#if notes.some((n) => usedIds.has(n.id))}<span class="used">used</span>{/if}</summary>
        <ul class="notes">
          {#each notes as n (n.id)}
            <li class:is-used={usedIds.has(n.id)}>
              <span class="what">{label(n)}</span>
              <span class="meta">{ago(n.created_ms)}{#if taskOf(n)}{' '}· from “{taskTitle(taskOf(n))}”{/if}</span>
            </li>
          {/each}
        </ul>
        {#if rel.length}
          <p class="meta">Findings on this page that mention your tags:</p>
          <ul class="rel">{#each rel as f (f.key)}<li>{f.data.round ? `Round ${f.data.round}: ` : ''}{f.data.title}{#if isUrl(f.data.source)}{' '}<a href={f.data.source} target="_blank" rel="noopener">source</a>{/if}</li>{/each}</ul>
        {/if}
        <a class="open" href={pageHref(page)}>Open page {page}</a>
      </details>
    {/each}
  </div>

  {#if comps.length}
    <h3>Your Symbol Lab builds</h3>
    <ul class="builds">
      {#each comps as c (c.key)}<li><a href={`#/m/${encodeURIComponent(m)}/lab/${encodeURIComponent(c.key)}`}>{c.data.name}</a> <span class="meta">{c.data.layers.length} parts{c.data.crop ? ` · vs ${c.data.crop.page}` : ''} · {ago(c.ts_ms)}</span></li>{/each}
    </ul>
  {/if}
</section>

<style>
  .contrib { display: grid; gap: 12px; max-width: 760px; margin: 0 auto; }
  .summary { margin: 0; line-height: 1.5; }
  h3 { margin: 8px 0 0; font-size: 1.05rem; }
  .muted, .meta { color: var(--muted); font-size: 0.85rem; margin: 0; }
  ul { margin: 0; padding: 0; list-style: none; display: grid; gap: 8px; }
  .uses li { background: var(--panel); border: 1px solid var(--line); border-left: 4px solid var(--agent); border-radius: 12px; padding: 10px 12px; display: grid; gap: 4px; }
  .uses p { margin: 0; }
  .sum { color: var(--text); font-size: 0.92rem; line-height: 1.45; }
  .pages { display: grid; gap: 6px; }
  details { background: var(--panel); border: 1px solid var(--line); border-radius: 12px; padding: 0 12px; }
  details[open] { padding-bottom: 12px; }
  summary { min-height: 52px; display: flex; align-items: center; gap: 10px; cursor: pointer; }
  .pg { font-weight: 700; }
  .n { color: var(--muted); flex: 1; }
  .used { font-size: 0.75rem; font-weight: 700; color: #111; background: var(--agent); border-radius: 999px; padding: 2px 8px; }
  .notes li { display: grid; gap: 2px; padding: 6px 0; border-top: 1px solid var(--line); }
  .notes li.is-used .what::before { content: '● '; color: var(--agent); }
  .what { overflow-wrap: anywhere; }
  .rel { gap: 4px; font-size: 0.88rem; margin-top: 4px; }
  .open { display: inline-flex; align-items: center; min-height: 44px; color: var(--accent); }
  a { color: var(--accent); }
  .builds li { min-height: 44px; display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
</style>
