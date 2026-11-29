<script lang="ts">
  import { pageTiles, type Manuscript, type Page } from '../lib/api';
  import JobList from './JobList.svelte';
  import Thumb from './Thumb.svelte';
  import Icon from './ui/Icon.svelte';
  import Menu, { type MenuItem } from './shell/Menu.svelte';

  // The library: which manuscript, then its pages. Other views live in the header's menu and the
  // command palette; the "Tools" list at the foot repeats them for pointer users.
  let { manuscripts, pages, m, p, canImport = true, tools = [], onPick, onClose, onAdd, onTexts, onRemove }: {
    manuscripts: Manuscript[]; pages: Page[]; m: string | null; p: string | null; canImport?: boolean;
    tools?: { id: string; label: string; href: string; current: boolean }[];
    onPick: (m: string, p: string | null) => void; onClose: () => void;
    onAdd: () => void; onTexts: () => void; onRemove: () => void;
  } = $props();
  const actions = $derived<MenuItem[]>([
    { kind: 'item', id: 'text', label: 'Add transcription…', icon: 'file-text', run: onTexts },
    { kind: 'item', id: 'remove', label: 'Remove manuscript…', icon: 'trash', run: onRemove },
  ]);
  let toolsOpen = $state(false);
</script>

<nav class="nav" aria-label="Library">
  <header>
    <h2>Library</h2>
    {#if canImport}<button type="button" class="ws-btn primary" onclick={onAdd}><Icon name="plus" size={16} /> Add</button>{/if}
    <button type="button" class="ws-icon ghost x" aria-label="Close library" onclick={onClose}><Icon name="x" /></button>
  </header>
  <div class="pick">
    <label for="ws-ms-pick" class="sr-only">Manuscript</label>
    <select id="ws-ms-pick" value={m ?? ''} onchange={(e) => onPick(e.currentTarget.value, null)} disabled={!manuscripts.length}>
      {#if !m}<option value="" disabled>{manuscripts.length ? 'Choose a manuscript' : 'No manuscripts yet'}</option>{/if}
      {#each manuscripts as ms (ms.slug)}<option value={ms.slug}>{ms.title}</option>{/each}
    </select>
    {#if m && canImport}<Menu items={actions} label="Manuscript actions" icon="dots-three" />{/if}
  </div>
  <div class="scroll">
    <JobList onOpen={(slug) => onPick(slug, null)} />
    {#if m}
      <ul class="pages" aria-label="Pages">
        {#each pages as pg (pg.page)}
          {@const t = pageTiles(pg)}
          <li>
            <a href={`#/m/${encodeURIComponent(pg.manuscript)}/p/${encodeURIComponent(pg.page)}`}
               class:current={pg.page === p} aria-current={pg.page === p ? 'page' : undefined} onclick={onClose}>
              <Thumb src={pg.thumb ?? null} tilesUrl={t.versioned} fallbackUrl={t.plain} />
              <span>{pg.label}</span>
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
  {#if tools.length}
    <div class="tools">
      <button type="button" class="ws-btn ghost toggle" aria-expanded={toolsOpen} aria-controls="ws-nav-tools" onclick={() => (toolsOpen = !toolsOpen)}>
        <Icon name="squares-four" size={18} /><span>Tools</span><span class="caret" class:up={toolsOpen}><Icon name="caret-down" size={16} /></span>
      </button>
      {#if toolsOpen}
        <ul id="ws-nav-tools">
          {#each tools as t (t.id)}<li><a href={t.href} class:current={t.current} aria-current={t.current ? 'page' : undefined} onclick={onClose}>{t.label}</a></li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
</nav>

<style>
  .nav { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--ws-color-surface); color: var(--ws-color-text); }
  header { display: flex; align-items: center; gap: var(--ws-space-2); padding: var(--ws-space-2) var(--ws-space-2) var(--ws-space-2) var(--ws-space-4); }
  h2 { flex: 1; margin: 0; font: var(--ws-type-title-weight) var(--ws-type-title-size) / var(--ws-type-title-line) var(--font-ui); }
  .pick { display: flex; gap: var(--ws-space-1); align-items: center; padding: 0 var(--ws-space-2) var(--ws-space-2) var(--ws-space-3); border-bottom: 1px solid var(--ws-color-border); }
  select { flex: 1; min-width: 0; min-height: 36px; padding: 0 var(--ws-space-2); border-radius: var(--ws-radius-md); border: 1px solid var(--ws-color-border); background: var(--ws-color-raised); color: var(--ws-color-text); font: inherit; }
  .scroll { overflow-y: auto; flex: 1; min-height: 0; padding: var(--ws-space-2); overscroll-behavior: contain; }
  .pages { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  a { display: flex; align-items: center; gap: var(--ws-space-3); min-height: 44px; padding: var(--ws-space-1) var(--ws-space-2); border-radius: var(--ws-radius-md); color: var(--ws-color-text); text-decoration: none; }
  a:hover { background: var(--ws-color-hover); }
  a.current { background: var(--ws-color-selection); box-shadow: inset 2px 0 0 var(--ws-color-accent); font-weight: 600; }
  a:focus-visible { outline-offset: -2px; }
  .tools { border-top: 1px solid var(--ws-color-border); padding: var(--ws-space-1) var(--ws-space-2); }
  .tools ul { list-style: none; margin: 0 0 var(--ws-space-1); padding: 0; display: grid; gap: 2px; max-height: 40dvh; overflow-y: auto; }
  .tools a { min-height: 36px; padding-left: var(--ws-space-8); }
  .toggle { width: 100%; justify-content: flex-start; }
  .toggle span:nth-child(2) { flex: 1; text-align: left; }
  .caret { display: grid; transition: transform var(--ws-motion-fast) var(--ws-easing-standard); }
  .caret.up { transform: rotate(180deg); }
  @media (min-width: 900px) { .x { display: none; } }
</style>
