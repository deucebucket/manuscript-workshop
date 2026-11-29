<script lang="ts">
  import type { Manuscript, Page } from '../lib/api';
  import Thumb from './Thumb.svelte';

  let { manuscripts, pages, m, p, view = 'page', onPick, onClose }: {
    manuscripts: Manuscript[]; pages: Page[]; m: string | null; p: string | null; view?: string;
    onPick: (m: string, p: string | null) => void; onClose: () => void;
  } = $props();
</script>

<nav class="nav" aria-label="Library">
  <header>
    <h2>Library</h2>
    <button type="button" class="x" aria-label="Close library" onclick={onClose}>&times;</button>
  </header>
  <div class="scroll">
    <label class="pick">Manuscript
      <select value={m ?? ''} onchange={(e) => onPick(e.currentTarget.value, null)}>
        {#if !m}<option value="" disabled>Choose a manuscript</option>{/if}
        {#each manuscripts as ms}<option value={ms.slug}>{ms.title}</option>{/each}
      </select>
    </label>
    {#if m}
      <div class="views">
        <a href={`#/m/${encodeURIComponent(m)}/compare`} class:current={view === 'compare'} onclick={onClose}>◫ Side-by-Side</a>
        <a href={`#/m/${encodeURIComponent(m)}/explore`} class:current={view === 'explore'} onclick={onClose}>Explore</a>
        <a href={`#/m/${encodeURIComponent(m)}/tests`} class:current={view === 'tests'} onclick={onClose}>Tests dashboard</a>
        <a href={`#/m/${encodeURIComponent(m)}/research`} class:current={view === 'research'} onclick={onClose}>Research findings</a>
        <a href={`#/m/${encodeURIComponent(m)}/lab`} class:current={view === 'lab'} onclick={onClose}>Symbol Lab</a>
      </div>
    {/if}
    <ul class="pages">
      {#each pages as pg (pg.page)}
        <li>
          <a href={`#/m/${encodeURIComponent(pg.manuscript)}/p/${encodeURIComponent(pg.page)}`}
             class:current={pg.page === p} aria-current={pg.page === p ? 'page' : undefined}
             onclick={onClose}>
            <Thumb tilesUrl={`/iiif/${pg.manuscript}/${pg.page}`} />
            <span>{pg.label}</span>
          </a>
        </li>
      {/each}
    </ul>
  </div>
</nav>

<style>
  .nav { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--panel); color: var(--text); }
  header { display: flex; align-items: center; padding: 4px 8px 4px 16px; border-bottom: 1px solid var(--line); }
  h2 { flex: 1; font-size: 1rem; margin: 0; }
  .x { width: 48px; height: 48px; font-size: 1.8rem; background: none; border: 0; color: var(--text); cursor: pointer; border-radius: 12px; }
  .scroll { overflow-y: auto; flex: 1; padding: 12px; overscroll-behavior: contain; }
  .pick { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); margin-bottom: 12px; }
  select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; min-height: 48px; padding: 0 10px; width: 100%; }
  .views { display: grid; gap: 4px; margin-bottom: 12px; padding-bottom: 12px; border-bottom: 1px solid var(--line); }
  .views a { min-height: 44px; font-weight: 600; }
  .pages { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  a { display: flex; align-items: center; gap: 12px; min-height: 56px; padding: 6px 8px; border-radius: 10px; color: var(--text); text-decoration: none; }
  a:hover { background: var(--panel-2); }
  a.current { background: var(--panel-2); box-shadow: inset 3px 0 0 var(--accent); font-weight: 700; }
  @media (min-width: 900px) { .x { display: none; } }
  a:focus-visible, select:focus-visible, .x:focus-visible { outline: 3px solid var(--focus); outline-offset: -2px; }
</style>
