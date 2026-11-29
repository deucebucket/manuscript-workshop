<script lang="ts">
  import type { NoteFields, Template } from '../lib/api';
  import { autogrow } from '../lib/autogrow';

  let { template, value = $bindable() }: { template: Template; value: NoteFields } = $props();
  const str = (k: string) => (typeof value[k] === 'string' ? (value[k] as string) : value[k] == null ? '' : String(value[k]));
  const list = (k: string) => (Array.isArray(value[k]) ? (value[k] as string[]) : []);
  const set = (k: string, v: NoteFields[string]) => { value = { ...value, [k]: v }; };
  const toggle = (k: string, o: string) => set(k, list(k).includes(o) ? list(k).filter((x) => x !== o) : [...list(k), o]);
</script>

<div class="fields">
  <p class="hint">Fill what you can see; leave the rest blank.</p>
  {#each template.fields as f (f.key)}
    <div class="field">
      <span class="label">{f.label}{f.type === 'multi' ? ' (any)' : ''}</span>
      {#if f.type === 'choice' || f.type === 'multi'}
        <div class="opts" role="group" aria-label={f.label}>
          {#each f.options as o}
            {@const on = f.type === 'choice' ? str(f.key) === o : list(f.key).includes(o)}
            <button type="button" class="opt" class:on aria-pressed={on}
                    onclick={() => (f.type === 'choice' ? set(f.key, on ? '' : o) : toggle(f.key, o))}>{o}</button>
          {/each}
        </div>
      {:else if f.type === 'number'}
        <input inputmode="numeric" aria-label={f.label} value={str(f.key)}
               oninput={(e) => { const t = e.currentTarget.value.trim(); set(f.key, t === '' ? null : Number.isFinite(Number(t)) ? Number(t) : t); }} />
      {:else}
        <textarea rows="1" aria-label={f.label} use:autogrow value={str(f.key)} oninput={(e) => set(f.key, e.currentTarget.value)}></textarea>
      {/if}
    </div>
  {/each}
</div>

<style>
  .fields { display: grid; gap: 10px; }
  .hint { margin: 0; color: var(--muted); font-size: 0.8rem; }
  .field { display: grid; gap: 4px; }
  .label { font-size: 0.85rem; color: var(--muted); }
  .opts { display: flex; flex-wrap: wrap; gap: 6px; }
  .opt { min-height: 38px; padding: 0 12px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 0.88rem; }
  .opt.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  input, textarea { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 8px 10px; min-height: 40px; width: 100%; box-sizing: border-box; overflow-wrap: anywhere; resize: none; }
  button:focus-visible, input:focus-visible, textarea:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
