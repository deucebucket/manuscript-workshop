<script lang="ts">
  import { tick } from 'svelte';
  import { KINDS, type Annotation, type Kind, type NoteFields, type Palette, type Template } from '../lib/api';
  import { autogrow } from '../lib/autogrow';
  import { fieldRows, templateFor } from '../lib/palette';
  import FieldsForm from './FieldsForm.svelte';
  import { controlLevel } from '../lib/authors';
  import AuthorBadge from './AuthorBadge.svelte';

  let { mode, root, replies, onClose, onCreate, onReply, onTags, error, prefill = null, recent = [], onCopy = null,
        palette = null, onFields = async () => {} }: {
    mode: 'view' | 'new';
    root: Annotation | null;
    replies: Annotation[];
    onClose: () => void;
    onCreate: (a: { kind: Kind; body: string; tags: string[]; keep: boolean; fields: NoteFields | null }) => Promise<void>;
    prefill?: { kind: Kind; body: string; tags: string[]; template?: Template | null } | null;
    palette?: Palette | null;
    onFields?: (id: number, fields: NoteFields) => Promise<void>;
    recent?: string[];
    onCopy?: ((a: Annotation) => void) | null;
    onReply: (parent: number, body: string) => Promise<void>;
    onTags: (id: number, tags: string[]) => Promise<void>;
    error: string | null;
  } = $props();

  let kind = $state<Kind>('note');
  let body = $state('');
  let tagsText = $state('');
  // A copied note fills the editor (the sheet is re-created for each new spot).
  $effect(() => {
    if (mode === 'new' && prefill) { kind = prefill.kind; body = prefill.body; tagsText = prefill.tags.join(' '); }
  });
  let keep = $state(false);
  let fields = $state<NoteFields>({});
  let editingFields = $state<NoteFields | null>(null);
  const newTemplate = $derived(mode === 'new' ? prefill?.template ?? null : null);
  const viewTemplate = $derived(root ? templateFor(palette, root.body) : null);
  let reply = $state('');
  let newTag = $state('');
  let busy = $state(false);
  let panel: HTMLElement;

  const parseTags = (s: string) => [...new Set(s.split(/[\s,]+/).map((t) => t.trim()).filter(Boolean))];

  $effect(() => { // focus the sheet when it opens or switches note
    void mode; void root?.id;
    tick().then(() => panel?.querySelector<HTMLElement>('textarea, button.close')?.focus());
  });

  async function run(fn: () => Promise<void>) {
    busy = true;
    try { await fn(); } finally { busy = false; }
  }
  const create = () => run(async () => { await onCreate({ kind, body: body.trim(), tags: parseTags(tagsText), keep, fields: newTemplate ? fields : null }); body = ''; tagsText = ''; kind = 'note'; keep = false; fields = {}; });
  const saveFields = () => run(async () => { await onFields(root!.id, editingFields!); editingFields = null; });
  const sendReply = () => run(async () => { await onReply(root!.id, reply.trim()); reply = ''; });
  const addTag = () => run(async () => { const t = parseTags(newTag); newTag = ''; if (t.length) await onTags(root!.id, [...new Set([...root!.tags, ...t])]); });
  const dropTag = (t: string) => run(() => onTags(root!.id, root!.tags.filter((x) => x !== t)));
  const when = (ms: number) => new Date(ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
  const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); };
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="sheet" bind:this={panel} aria-label={mode === 'new' ? 'New note' : 'Note thread'} onkeydown={onKey}>
  <header>
    <span class="handle" aria-hidden="true"></span>
    <h2>{mode === 'new' ? 'New note' : 'Note'}</h2>
    <button type="button" class="close" aria-label="Close notes" onclick={onClose}>&times;</button>
  </header>

  <div class="scroll">
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if mode === 'new'}
      <form onsubmit={(e) => { e.preventDefault(); create(); }}>
        <label>Kind
          <select bind:value={kind}>{#each KINDS as k}<option value={k}>{k}</option>{/each}</select>
        </label>
        {#if recent.length}
          <div class="recent" role="group" aria-label="Recent notes">
            {#each recent as r}<button type="button" class="chip" class:on={body === r} onclick={() => (body = r)}>{r}</button>{/each}
          </div>
        {/if}
        <label>Text
          <textarea bind:value={body} rows="2" required placeholder="What do you see here?" use:autogrow></textarea>
        </label>
        {#if newTemplate}<FieldsForm template={newTemplate} bind:value={fields} />{/if}
        <label>Tags <small>(space or comma separated)</small>
          <textarea bind:value={tagsText} rows="1" autocapitalize="none" autocomplete="off" use:autogrow={120}></textarea>
        </label>
        {#if kind === 'finding'}<p class="note-small">A finding is shown as <b>controls: none</b> unless tagged <code>controls:self-reported</code>.</p>{/if}
        <label class="keep"><input type="checkbox" bind:checked={keep} /> Keep placing this note: every tap on the page drops a copy (stamp)</label>
        <button class="primary" type="submit" disabled={busy || !body.trim()}>{keep ? 'Save and keep placing' : 'Save note'}</button>
      </form>
    {:else if root}
      <article class="root">
        <div class="meta">
          <AuthorBadge author={root.author} />
          <span class="kindtag k-{root.kind}">{root.kind}</span>
          {#if root.kind === 'finding'}
            <span class="controls {controlLevel(root)}" title="How this finding was checked">controls: {controlLevel(root)}</span>
          {/if}
        </div>
        <p class="text">{root.body}</p>
        {#if fieldRows(root.fields, viewTemplate).length}
          <dl class="frows">{#each fieldRows(root.fields, viewTemplate) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>
        {/if}
        {#if viewTemplate}
          {#if editingFields}
            <FieldsForm template={viewTemplate} bind:value={editingFields} />
            <div class="row2"><button type="button" class="primary" disabled={busy} onclick={saveFields}>Save details</button>
              <button type="button" class="copy" onclick={() => (editingFields = null)}>Cancel</button></div>
          {:else}
            <button type="button" class="copy" onclick={() => (editingFields = { ...(root!.fields ?? {}) })}>Edit details</button>
          {/if}
        {/if}
        {#if onCopy && root.region}<button type="button" class="copy" onclick={() => onCopy!(root!)}>Copy to another spot</button>{/if}
        <time datetime={new Date(root.created_ms).toISOString()}>{when(root.created_ms)}</time>
        <ul class="tags" aria-label="Tags">
          {#each root.tags as t}
            <li>{t} <button type="button" aria-label={`Remove tag ${t}`} disabled={busy} onclick={() => dropTag(t)}>&times;</button></li>
          {/each}
        </ul>
        <form class="inline" onsubmit={(e) => { e.preventDefault(); addTag(); }}>
          <input bind:value={newTag} placeholder="add tag" aria-label="Add a tag" autocapitalize="none" autocomplete="off" />
          <button type="submit" disabled={busy || !newTag.trim()}>Add</button>
        </form>
      </article>

      <h3>Replies ({replies.length})</h3>
      <ul class="replies">
        {#each replies as r (r.id)}
          <li><AuthorBadge author={r.author} /><p class="text">{r.body}</p><time datetime={new Date(r.created_ms).toISOString()}>{when(r.created_ms)}</time></li>
        {/each}
      </ul>
      <form onsubmit={(e) => { e.preventDefault(); sendReply(); }}>
        <label>Reply<textarea bind:value={reply} rows="2" required use:autogrow></textarea></label>
        <button class="primary" type="submit" disabled={busy || !reply.trim()}>Reply</button>
      </form>
    {/if}
  </div>
</section>

<style>
  .recent { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { min-height: 36px; max-width: 100%; padding: 0 10px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 0.85rem; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chip.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .keep { display: flex !important; align-items: center; gap: 8px; min-height: 44px; font-size: 0.85rem; }
  .keep input { width: 22px; height: 22px; accent-color: var(--accent); flex: none; }
  .frows { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 2px 10px; margin: 6px 0; font-size: 0.9rem; }
  .frows dt { color: var(--muted); }
  .frows dd { margin: 0; overflow-wrap: anywhere; }
  .row2 { display: flex; gap: 8px; flex-wrap: wrap; }
  textarea { overflow-wrap: anywhere; word-break: break-word; resize: none; }
  .copy { justify-self: start; min-height: 40px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--accent); background: none; color: var(--accent); cursor: pointer; }
  .sheet { display: flex; flex-direction: column; background: var(--panel); color: var(--text); min-height: 0; height: 100%; }
  header { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 16px; border-bottom: 1px solid var(--line); position: relative; }
  .handle { position: absolute; top: 6px; left: 50%; width: 40px; height: 4px; border-radius: 2px; background: var(--line); margin-left: -20px; }
  h2 { margin: 8px 0 0; font-size: 1rem; flex: 1; }
  h3 { font-size: 0.9rem; color: var(--muted); margin: 18px 0 6px; }
  .close { width: 48px; height: 48px; font-size: 1.8rem; background: none; border: 0; color: var(--text); cursor: pointer; border-radius: 12px; }
  .scroll { overflow-y: auto; padding: 12px 16px 24px; flex: 1; overscroll-behavior: contain; }
  form { display: grid; gap: 12px; margin-top: 12px; }
  form.inline { grid-template-columns: 1fr auto; align-items: center; }
  label { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); }
  textarea, input, select {
    font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px;
    padding: 10px 12px; min-height: 44px; width: 100%; box-sizing: border-box;
  }
  button.primary, form.inline button {
    min-height: 48px; padding: 0 18px; border-radius: 12px; border: 0; background: var(--accent); color: var(--on-accent);
    font: 700 1rem system-ui, sans-serif; cursor: pointer;
  }
  button:disabled { opacity: 0.5; cursor: default; }
  button:focus-visible, textarea:focus-visible, input:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .meta { display: flex; flex-wrap: wrap; gap: 8px 12px; align-items: center; }
  .kindtag { font-size: 0.75rem; text-transform: uppercase; letter-spacing: 0.06em; padding: 2px 8px; border: 1px solid var(--line); border-radius: 999px; color: var(--muted); }
  .controls { font-size: 0.78rem; font-weight: 700; padding: 3px 9px; border-radius: 999px; border: 1px solid; }
  .controls.none { color: #ffb4a8; border-color: #ffb4a8; }
  .controls.self-reported { color: #ffd98a; border-color: #ffd98a; }
  .text { white-space: pre-wrap; line-height: 1.5; margin: 10px 0 4px; overflow-wrap: anywhere; }
  time { font-size: 0.75rem; color: var(--muted); }
  .tags { list-style: none; display: flex; flex-wrap: wrap; gap: 6px; padding: 0; margin: 10px 0 0; }
  .tags li { display: inline-flex; align-items: center; background: var(--bg); border: 1px solid var(--line); border-radius: 999px; padding: 0 0 0 12px; min-height: 36px; font-size: 0.85rem; }
  .tags li button { min-width: 40px; min-height: 36px; background: none; border: 0; color: var(--muted); font-size: 1.2rem; cursor: pointer; }
  .replies { list-style: none; padding: 0; margin: 0 0 8px; display: grid; gap: 12px; }
  .replies li { border-left: 3px solid var(--line); padding-left: 10px; }
  .error { background: #4a1d17; color: #ffd6cf; padding: 10px 12px; border-radius: 10px; }
  .note-small { margin: 0; font-size: 0.8rem; color: var(--muted); }
</style>
