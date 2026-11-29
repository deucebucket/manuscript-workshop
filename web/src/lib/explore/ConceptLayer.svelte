<script lang="ts">
  /**
   * Tap-to-explain, app-wide. Concept terms in any text on screen get a faint dotted underline
   * (CSS Custom Highlight API: no change to anyone's markup); tapping one opens its card.
   * Any component can also open a card with `explain(key)`.
   */
  import { onMount } from 'svelte';
  import ConceptCard from './ConceptCard.svelte';
  import { xapi } from './api';
  import { buildMatcher, findTerms, termAt, type Matcher } from './concepts';
  import { EXPLAIN_EVENT } from './explain';
  import type { Concept } from './types';

  let { m }: { m: string | null } = $props();

  let concepts = $state<Concept[]>([]);
  let matcher: Matcher = buildMatcher([]);
  let openKey = $state<string | null>(null);
  const current = $derived(openKey ? concepts.find((c) => c.key === openKey) ?? null : null);

  $effect(() => {
    const mm = m;
    if (!mm) { concepts = []; return; }
    xapi.concepts(mm).then((cs) => (concepts = cs), () => (concepts = []));
  });
  $effect(() => { matcher = buildMatcher(concepts); schedule(); });

  const SKIP = 'script, style, textarea, input, select, [contenteditable], svg, code, pre, .concept-sheet, .no-explain, .openseadragon-container';
  const INTERACTIVE = 'a, button, input, textarea, select, summary, [role=button], [role=radio], [role=tab], [contenteditable], .openseadragon-container, svg, .concept-sheet';

  let timer: ReturnType<typeof setTimeout> | null = null;
  function schedule() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(scan, 400);
  }

  function scan() {
    const reg = (globalThis as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights;
    const HL = (globalThis as { Highlight?: new (...r: Range[]) => unknown }).Highlight;
    if (!reg || !HL || typeof document === 'undefined') return;
    if (!matcher.rx) { reg.delete('ws-concept'); return; }
    const ranges: Range[] = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => {
        const p = n.parentElement;
        if (!p || !n.nodeValue || n.nodeValue.length < 3 || p.closest(SKIP)) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    let n: Node | null, seen = 0;
    while ((n = walker.nextNode()) && seen++ < 20000 && ranges.length < 2000) {
      for (const [a, b] of findTerms(matcher, n.nodeValue!)) {
        const r = document.createRange();
        r.setStart(n, a); r.setEnd(n, b);
        ranges.push(r);
      }
    }
    reg.set('ws-concept', new HL(...ranges));
  }

  function caretAt(x: number, y: number): { node: Node; offset: number } | null {
    const d = document as Document & {
      caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
      caretRangeFromPoint?: (x: number, y: number) => Range | null;
    };
    const p = d.caretPositionFromPoint?.(x, y);
    if (p) return { node: p.offsetNode, offset: p.offset };
    const r = d.caretRangeFromPoint?.(x, y);
    return r ? { node: r.startContainer, offset: r.startOffset } : null;
  }

  function onClick(e: MouseEvent) {
    if (e.defaultPrevented || !matcher.rx || openKey) return;
    const t = e.target as Element | null;
    if (!t || t.closest(INTERACTIVE)) return;
    const sel = getSelection();
    if (sel && !sel.isCollapsed) return;
    const c = caretAt(e.clientX, e.clientY);
    if (!c || c.node.nodeType !== Node.TEXT_NODE || c.node.parentElement?.closest(SKIP)) return;
    const key = termAt(matcher, c.node.nodeValue ?? '', c.offset);
    if (key) openKey = key;
  }

  onMount(() => {
    const style = document.createElement('style');
    style.textContent = '::highlight(ws-concept) { text-decoration: underline dotted; text-decoration-color: var(--accent); text-underline-offset: 3px; text-decoration-thickness: 1.5px; }';
    document.head.appendChild(style);
    const mo = new MutationObserver(schedule);
    mo.observe(document.body, { subtree: true, childList: true, characterData: true });
    const explainHandler = (e: Event) => { const k = (e as CustomEvent<string>).detail; if (k) openKey = k; };
    addEventListener(EXPLAIN_EVENT, explainHandler);
    document.addEventListener('click', onClick);
    return () => {
      mo.disconnect(); style.remove(); removeEventListener(EXPLAIN_EVENT, explainHandler); document.removeEventListener('click', onClick);
      if (timer) clearTimeout(timer);
    };
  });
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape' && openKey) openKey = null; }} />

{#if openKey}
  <button type="button" class="concept-scrim" aria-label="Close" onclick={() => (openKey = null)}></button>
  <div class="concept-sheet" role="dialog" aria-modal="true" aria-label={current?.data.title ?? 'Concept'}>
    <div class="bar">
      <span class="kicker">Plain words</span>
      <button type="button" class="x" aria-label="Close" onclick={() => (openKey = null)}>&times;</button>
    </div>
    <div class="body">
      {#if current}
        <ConceptCard c={current} all={concepts} onOpen={(k) => (openKey = k)} />
      {:else}
        <p class="muted">No card for “{openKey}” yet.</p>
      {/if}
    </div>
    {#if m}<a class="all" href={`#/m/${encodeURIComponent(m)}/explore/concepts`} onclick={() => (openKey = null)}>All concepts</a>{/if}
  </div>
{/if}

<style>
  .concept-scrim { position: fixed; inset: 0; z-index: 60; border: 0; background: rgba(0, 0, 0, 0.5); }
  .concept-sheet { position: fixed; z-index: 61; left: 0; right: 0; bottom: 0; max-height: 82dvh; display: flex; flex-direction: column;
    background: var(--panel); color: var(--text); border-radius: 18px 18px 0 0; border-top: 1px solid var(--line); box-shadow: 0 -10px 30px rgba(0,0,0,.5);
    padding-bottom: env(safe-area-inset-bottom); }
  @media (min-width: 840px) {
    .concept-sheet { left: 50%; right: auto; bottom: auto; top: 50%; transform: translate(-50%, -50%); width: min(560px, 90vw); border-radius: 18px; border: 1px solid var(--line); }
  }
  .bar { display: flex; align-items: center; padding: 6px 6px 0 16px; }
  .kicker { flex: 1; font-size: 0.75rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--muted); }
  .x { width: 48px; height: 48px; border: 0; background: none; color: var(--text); font-size: 1.8rem; cursor: pointer; border-radius: 12px; }
  .body { overflow-y: auto; padding: 4px 16px 12px; overscroll-behavior: contain; }
  .all { display: flex; align-items: center; justify-content: center; min-height: 48px; border-top: 1px solid var(--line); color: var(--accent); text-decoration: none; font-weight: 600; }
  .muted { color: var(--muted); }
  .x:focus-visible, .all:focus-visible { outline: 3px solid var(--focus); outline-offset: -2px; }
</style>
