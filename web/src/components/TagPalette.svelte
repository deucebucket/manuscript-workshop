<script lang="ts">
  import type { Palette, Template } from '../lib/api';
  import { groupsToText, textToGroups } from '../lib/palette';

  let { palette, keep = $bindable(false), armed, onPick, onSave, onClose }: {
    palette: Palette; keep?: boolean; armed: string | null;
    onPick: (tag: string, template: Template | null) => void;
    onSave: (p: Palette) => Promise<void>;
    onClose: () => void;
  } = $props();

  let editing = $state(false);
  let groupsText = $state('');
  let templatesText = $state('');
  let error = $state<string | null>(null);
  let open = $state<Record<string, boolean>>({});

  function edit() {
    groupsText = groupsToText(palette);
    templatesText = JSON.stringify(palette.templates, null, 1);
    error = null; editing = true;
  }
  async function save() {
    error = null;
    let templates;
    try { templates = JSON.parse(templatesText || '[]'); } catch (e) { error = `Templates are not valid JSON: ${e}`; return; }
    try { await onSave({ groups: textToGroups(groupsText), templates }); editing = false; }
    catch (e) { error = String(e instanceof Error ? e.message : e); }
  }
  const drag = (e: DragEvent, tag: string, tpl: string | null) => {
    e.dataTransfer?.setData('application/x-ws-tag', JSON.stringify({ tag, template: tpl }));
    e.dataTransfer?.setData('text/plain', tag);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy';
  };
</script>

<section class="pal" aria-label="Tag palette">
  <header>
    <h2>Tags</h2>
    <label class="keep"><input type="checkbox" bind:checked={keep} /> Keep placing</label>
    <button type="button" class="small" onclick={() => (editing ? (editing = false) : edit())}>{editing ? 'Cancel' : 'Edit'}</button>
    <button type="button" class="x" aria-label="Close tags" onclick={onClose}>&times;</button>
  </header>
  <div class="scroll">
    {#if editing}
      <label class="ed">Tag groups <small>(group name on the first line, one tag per line, blank line between groups)</small>
        <textarea bind:value={groupsText} rows="12"></textarea></label>
      <label class="ed">Templates <small>(JSON: name, tag, fields with key, label, type choice/multi/text/number, options)</small>
        <textarea bind:value={templatesText} rows="10" class="mono"></textarea></label>
      {#if error}<p class="error">{error}</p>{/if}
      <button type="button" class="primary" onclick={save}>Save palette</button>
    {:else}
      <p class="how">Tap a tag, then tap the page. On a computer you can also drag a tag onto the page.</p>
      {#if palette.templates.length}
        <div class="group">
          <h3>Ask for details</h3>
          <div class="chips">
            {#each palette.templates as t (t.name)}
              <button type="button" class="chip tpl" class:armed={armed === t.tag} draggable="true" title={`${t.fields.length} questions when placed`}
                      ondragstart={(e) => drag(e, t.tag, t.name)} onclick={() => onPick(t.tag, t)}>{t.name} <span aria-hidden="true">✎</span></button>
            {/each}
          </div>
        </div>
      {/if}
      {#each palette.groups as g, i (g.name)}
        <div class="group">
          <button type="button" class="gh" aria-expanded={open[g.name] ?? i === 0} onclick={() => (open[g.name] = !(open[g.name] ?? i === 0))}>{g.name} <span class="n">{g.tags.length}</span></button>
          {#if open[g.name] ?? i === 0}
            <div class="chips">
              {#each g.tags as tag (tag)}
                <button type="button" class="chip" class:armed={armed === tag} draggable="true"
                        ondragstart={(e) => drag(e, tag, null)} onclick={() => onPick(tag, null)}>{tag}</button>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
      {#if palette.groups.length === 0 && palette.templates.length === 0}<p class="how">No tags yet. Press Edit to add some.</p>{/if}
    {/if}
  </div>
</section>

<style>
  .pal { display: flex; flex-direction: column; min-height: 0; max-height: 100%; background: var(--panel); color: var(--text); border: 1px solid var(--line); border-radius: 12px; box-shadow: 0 8px 24px rgba(0,0,0,.5); }
  header { display: flex; align-items: center; gap: 8px; padding: 6px 6px 6px 12px; border-bottom: 1px solid var(--line); flex-wrap: wrap; }
  h2 { margin: 0; font-size: 1rem; flex: 1; }
  .keep { display: flex; align-items: center; gap: 6px; font-size: 0.82rem; min-height: 36px; }
  .keep input { width: 18px; height: 18px; accent-color: var(--accent); }
  .small { min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; }
  .x { width: 40px; height: 40px; border: 0; background: none; color: var(--text); font-size: 1.5rem; cursor: pointer; }
  .scroll { overflow-y: auto; padding: 8px 10px 12px; display: grid; gap: 8px; min-height: 0; }
  .how { margin: 0; font-size: 0.8rem; color: var(--muted); }
  .group h3 { margin: 4px 0; font-size: 0.8rem; color: var(--accent); text-transform: uppercase; letter-spacing: .05em; }
  .gh { width: 100%; display: flex; justify-content: space-between; min-height: 36px; background: none; border: 0; color: var(--accent); font: 700 0.8rem system-ui, sans-serif; text-transform: uppercase; letter-spacing: .05em; cursor: pointer; padding: 0; }
  .gh .n { color: var(--muted); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { min-height: 38px; max-width: 100%; padding: 0 12px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: grab; font-size: 0.9rem; overflow-wrap: anywhere; text-align: left; }
  .chip.tpl { border-color: var(--agent); }
  .chip.armed { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  .ed { display: grid; gap: 4px; font-size: 0.85rem; }
  .ed small { color: var(--muted); }
  textarea { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 8px; width: 100%; box-sizing: border-box; resize: vertical; }
  .mono { font-family: ui-monospace, monospace; font-size: 0.8rem; }
  .primary { min-height: 44px; border-radius: 10px; border: 0; background: var(--accent); color: var(--on-accent); font-weight: 700; cursor: pointer; }
  .error { background: #4a1d17; color: #ffd6cf; padding: 8px; border-radius: 8px; margin: 0; overflow-wrap: anywhere; }
  button:focus-visible, textarea:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
