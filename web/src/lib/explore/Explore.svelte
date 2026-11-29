<script lang="ts">
  /** Explore mode: investigations, the reader's contributions, the idea notebook, concept cards. */
  import { onMount } from 'svelte';
  import { api } from '../api';
  import TaskRunner from './TaskRunner.svelte';
  import TraceRunner from './TraceRunner.svelte';
  import CheckRunner from './CheckRunner.svelte';
  import { extras } from '../extras';
  import { checkDone } from './check';
  import Contributions from './Contributions.svelte';
  import Ideas from './Ideas.svelte';
  import { flushOutbox, flushTraces, pendingCount, pendingTraces, xapi } from './api';
  import { tracedTasks, type TraceSubmission } from './trace';
  import { progress, type NoteRow } from './progress';
  import { explain, KIND_ICON, KIND_LABEL } from './explain';
  import type { Concept, Idea, Task, TaskKind, Use } from './types';

  /** `sub` is the part after `/explore/`: '', `task/<key>`, `yours`, `ideas[/<key>]`, `concepts`. */
  let { m, sub }: { m: string; sub: string | null } = $props();

  const parts = $derived((sub ?? '').split('/').filter(Boolean));
  const tab = $derived(parts[0] === 'task' ? 'investigate' : (parts[0] ?? 'investigate'));
  const subKey = $derived(parts[1] ?? null);
  const go = (s: string) => { location.hash = `#/m/${encodeURIComponent(m)}/explore${s ? `/${s.split('/').map(encodeURIComponent).join('/')}` : ''}`; };

  let me = $state('');
  let tasks = $state<Task[]>([]);
  let concepts = $state<Concept[]>([]);
  let ideas = $state<Idea[]>([]);
  let uses = $state<Use[]>([]);
  let notes = $state<NoteRow[]>([]);
  let traces = $state<TraceSubmission[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let pending = $state(0);

  async function load() {
    const mm = m;
    try {
      const [who, ts, cs, is, us, ns, trs] = await Promise.all([
        api.me().catch(() => ({ author: me })), xapi.tasks(mm), xapi.concepts(mm).catch(() => []), xapi.ideas(mm).catch(() => []),
        xapi.uses(mm).catch(() => []), xapi.notes(mm).catch(() => []), xapi.traces(mm).catch(() => []),
      ]);
      if (mm !== m) return;
      me = who.author; tasks = ts; concepts = cs; ideas = is; uses = us; notes = ns; traces = trs; error = null;
    } catch {
      error = 'Could not load the investigations. If you are offline, open this once while online so it can be kept.';
    } finally { loaded = true; pending = pendingCount() + pendingTraces(); }
  }
  async function refreshMine() {
    [notes, ideas, traces] = await Promise.all([xapi.notes(m).catch(() => notes), xapi.ideas(m).catch(() => ideas), xapi.traces(m).catch(() => traces)]);
    pending = pendingCount() + pendingTraces();
  }

  $effect(() => { m; loaded = false; load(); });
  // Task kinds an extra adds (see lib/extras.ts) keep per-manuscript state, loaded only when such tasks exist.
  let extraState = $state<Record<string, unknown>>({});
  async function refreshKind(kind: string) {
    const k = extras.taskKinds.find((x) => x.kind === kind);
    if (!k) return;
    const s = await k.state(m).catch(() => undefined);
    if (s !== undefined) extraState = { ...extraState, [kind]: s };
  }
  $effect(() => { for (const k of extras.taskKinds) if (tasks.some((t) => t.data.kind === k.kind)) refreshKind(k.kind); });
  onMount(() => {
    const back = async () => { const sent = (await flushOutbox()) + (await flushTraces()); if (sent) refreshMine(); pending = pendingCount() + pendingTraces(); };
    addEventListener('online', back);
    back();
    return () => removeEventListener('online', back);
  });

  const sorted = $derived([...tasks].sort((a, b) => (a.data.order ?? 0) - (b.data.order ?? 0) || a.key.localeCompare(b.key)));
  const myNotes = $derived(notes.filter((n) => n.author === me));
  const prog0 = $derived(progress(notes, me, ideas));
  /** Tasks done includes the tracings this reader has submitted (they are not notes). */
  const prog = $derived.by(() => {
    const done = new Set([...prog0.tasksDone, ...tracedTasks(traces, me)]);
    // A check queue is done only when every item in it has an answer, not at the first one.
    for (const t of tasks) if (t.data.kind === 'check' && !checkDone(t, myNotes)) done.delete(t.key);
    for (const k of extras.taskKinds) {
      for (const t of tasks) if (t.data.kind === k.kind) { if (k.done(t, extraState[k.kind] ?? null)) done.add(t.key); else done.delete(t.key); }
    }
    return { ...prog0, tasksDone: done };
  });
  const nextTask = $derived(sorted.find((t) => !prog.tasksDone.has(t.key)) ?? null);
  const current = $derived(parts[0] === 'task' && subKey ? tasks.find((t) => t.key === subKey) ?? null : null);
  const nextAfter = $derived.by(() => {
    if (!current) return null;
    const i = sorted.findIndex((t) => t.key === current.key);
    return [...sorted.slice(i + 1), ...sorted.slice(0, i)].find((t) => !prog.tasksDone.has(t.key)) ?? null;
  });
  const KINDS: TaskKind[] = ['spot', 'count', 'compare', 'build', 'trace', 'check', ...extras.taskKinds.map((k) => k.kind as TaskKind)];
  const extraKind = $derived(current ? extras.taskKinds.find((k) => k.kind === current.data.kind) ?? null : null);
  const byKind = $derived(KINDS.map((k) => [k, sorted.filter((t) => t.data.kind === k)] as const).filter(([, ts]) => ts.length));

  const TABS = [['', 'Investigate'], ['yours', 'Yours'], ['ideas', 'Ideas'], ['concepts', 'Concepts']] as const;
  const sortedConcepts = $derived([...concepts].sort((a, b) => (a.data.order ?? 0) - (b.data.order ?? 0) || a.data.title.localeCompare(b.data.title)));
</script>

<div class="explore">
  <nav class="tabs" aria-label="Explore sections">
    {#each TABS as [s, l]}
      <a href={`#/m/${encodeURIComponent(m)}/explore${s ? `/${s}` : ''}`} class:on={(tab === 'investigate' && s === '') || tab === s} aria-current={(tab === 'investigate' && s === '') || tab === s ? 'page' : undefined}>{l}</a>
    {/each}
  </nav>

  <div class="scroll">
    {#if pending}<p class="pending" role="status">{pending} answer{pending === 1 ? '' : 's'} waiting to be saved (offline). They go up when the connection is back.</p>{/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}

    {#if current}
      {#if current.data.kind === 'trace'}
        <TraceRunner {m} task={current} onSaved={refreshMine} onBack={() => go('')} onNext={nextAfter ? () => go(`task/${nextAfter.key}`) : null} />
      {:else if extraKind}
        {@const kind = extraKind}
        {#await kind.load() then { default: R }}
          <R {m} task={current} state={extraState[kind.kind] ?? new Map()} onSaved={() => refreshKind(kind.kind)} onBack={() => go('')} onNext={nextAfter ? () => go(`task/${nextAfter.key}`) : null} />
        {/await}
      {:else if current.data.kind === 'check'}
        <CheckRunner {m} task={current} {myNotes} onSaved={refreshMine} onBack={() => go('')} onNext={nextAfter ? () => go(`task/${nextAfter.key}`) : null} />
      {:else}
        <TaskRunner {m} task={current} {me} {myNotes} {concepts} onSaved={refreshMine} onBack={() => go('')}
                    onNext={nextAfter ? () => go(`task/${nextAfter.key}`) : null} />
      {/if}
    {:else if tab === 'investigate'}
      <section class="home">
        <p class="intro">Look first, then compare. Nothing about the answer is shown until you've given yours.</p>
        {#if loaded}
          <ul class="prog" aria-label="Your progress">
            <li><b>{prog.tasksDone.size}</b><span>of {tasks.length} done</span></li>
            <li><b>{prog.pages.size}</b><span>pages explored</span></li>
            <li><b>{prog.ideasTested}</b><span>ideas tested</span></li>
            {#if prog.streak >= 2}<li><b>{prog.streak}</b><span>days in a row</span></li>{/if}
          </ul>
        {/if}
        {#if nextTask}
          <a class="next" href={`#/m/${encodeURIComponent(m)}/explore/task/${encodeURIComponent(nextTask.key)}`}>
            <span class="kicker">{prog.tasksDone.size ? 'Next up' : 'Start here'} · {KIND_LABEL[nextTask.data.kind]}</span>
            <span class="t">{nextTask.data.title}</span>
            <span class="w">{nextTask.data.why}</span>
          </a>
        {:else if loaded && tasks.length}
          <p class="done-all">You've done every investigation here. New ones appear as the research moves; you can redo any of them.</p>
        {/if}
        {#if loaded && !tasks.length && !error}<p class="muted">No investigations for this manuscript yet.</p>{/if}
        {#each byKind as [k, ts] (k)}
          <h3><span aria-hidden="true">{KIND_ICON[k]}</span> {KIND_LABEL[k]}</h3>
          <ul class="cards">
            {#each ts as t (t.key)}
              <li>
                <a href={`#/m/${encodeURIComponent(m)}/explore/task/${encodeURIComponent(t.key)}`} class:done={prog.tasksDone.has(t.key)}>
                  <span class="t">{t.data.title}</span>
                  <span class="w">{t.data.why}</span>
                  <span class="meta">page {t.data.region.page}{#if prog.tasksDone.has(t.key)}{' '}· <b class="check">done ✓</b>{/if}</span>
                </a>
              </li>
            {/each}
          </ul>
        {/each}
      </section>
    {:else if tab === 'yours'}
      <Contributions {m} {me} {myNotes} {uses} {tasks} />
    {:else if tab === 'ideas'}
      <Ideas {m} {me} {ideas} open={subKey} onOpen={(k) => go(k ? `ideas/${k}` : 'ideas')} onChanged={refreshMine} />
    {:else if tab === 'concepts'}
      <section class="concepts">
        <p class="intro">Plain-language cards for the words this work uses. Tap a word with a dotted underline anywhere in the app to open its card.</p>
        <ul class="cgrid">
          {#each sortedConcepts as c (c.key)}
            <li><button type="button" onclick={() => explain(c.key)}><span class="t">{c.data.title}</span>{#if c.data.short}<span class="w">{c.data.short}</span>{/if}</button></li>
          {/each}
        </ul>
        {#if loaded && !concepts.length}<p class="muted">No concept cards yet.</p>{/if}
      </section>
    {:else}
      <p class="muted">Nothing here. <a href={`#/m/${encodeURIComponent(m)}/explore`}>Back to Explore</a></p>
    {/if}
  </div>
</div>

<style>
  .explore {
    --x-sunk: #050403;
    height: 100%; min-height: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); background: var(--bg); color: var(--text);
  }
  @media (prefers-color-scheme: light) {
    .explore {
      --bg: #f3eee4; --panel: #fffdf8; --panel-2: #ece4d6; --line: #cfc2ab; --text: #1d150b; --muted: #5e5140;
      --accent: #b97a12; --focus: #0b63b6; --human: #d99a00; --agent: #0e8f84; --x-sunk: #ddd4c4; color-scheme: light;
    }
  }
  .tabs { display: grid; grid-template-columns: repeat(4, 1fr); gap: 4px; padding: 6px 8px; background: var(--panel); border-bottom: 1px solid var(--line); }
  .tabs a { min-height: 44px; display: grid; place-items: center; border-radius: 10px; color: var(--muted); text-decoration: none; font-weight: 600; font-size: 0.92rem; }
  .tabs a.on { background: var(--panel-2); color: var(--text); box-shadow: inset 0 -3px 0 var(--accent); }
  .scroll { overflow-y: auto; padding: 14px 16px calc(28px + env(safe-area-inset-bottom)); overscroll-behavior: contain; }
  .home, .concepts { display: grid; gap: 12px; max-width: 980px; margin: 0 auto; }
  .intro { margin: 0; color: var(--muted); line-height: 1.5; }
  .prog { list-style: none; margin: 0; padding: 0; display: flex; gap: 8px; flex-wrap: wrap; }
  .prog li { display: flex; align-items: baseline; gap: 6px; padding: 6px 12px; border-radius: 999px; background: var(--panel); border: 1px solid var(--line); }
  .prog b { font-size: 1.05rem; }
  .prog span { color: var(--muted); font-size: 0.85rem; }
  .next { display: grid; gap: 6px; padding: 16px; border-radius: 18px; text-decoration: none; color: var(--text);
          background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 22%, var(--panel)), var(--panel)); border: 1px solid color-mix(in srgb, var(--accent) 50%, var(--line)); }
  .next .kicker { font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  .next .t { font-size: 1.2rem; font-weight: 700; }
  .next .w { color: var(--muted); line-height: 1.45; }
  h3 { margin: 10px 0 0; font-size: 1rem; color: var(--muted); font-weight: 600; }
  .cards, .cgrid { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; grid-template-columns: repeat(auto-fill, minmax(min(100%, 300px), 1fr)); }
  .cards a, .cgrid button { height: 100%; box-sizing: border-box; display: grid; gap: 4px; align-content: start; padding: 12px 14px; border-radius: 14px; background: var(--panel); border: 1px solid var(--line); color: var(--text); text-decoration: none; min-height: 72px; text-align: left; font: inherit; cursor: pointer; width: 100%; }
  .cards a.done { opacity: 0.75; }
  .t { font-weight: 650; }
  .w { color: var(--muted); font-size: 0.9rem; line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .meta { color: var(--muted); font-size: 0.8rem; }
  .check { color: var(--agent); }
  .done-all, .muted { color: var(--muted); margin: 0; }
  .pending { margin: 0 0 10px; padding: 8px 12px; border-radius: 10px; border: 1px solid var(--accent); background: var(--panel); }
  .err { color: #ffb4a8; margin: 0 0 10px; }
  a:focus-visible, button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  a { color: var(--accent); }
  .cards a, .next, .tabs a { color: var(--text); }
  .tabs a:not(.on) { color: var(--muted); }
</style>
