<script lang="ts">
  import type { TextLayer } from '../lib/api';
  import { flagLabel, glyphFlagClass, lowCount, segments } from '../lib/glyphs';
  import { captionFor } from '../lib/fontchoice';
  import { toRuns } from '../lib/coverage';
  import { alphabetName } from '../lib/alphabet';
  let { layer, highlight, fontFamily, fontLabel = null, fontCov = null, fontBorrowed = new Set<number>(), fontOptions = [], fontChoice = $bindable('default'), alphabets = [], alphabet = $bindable(''), onLine, onlyUnboxed = false }: {
    layer: TextLayer | null; highlight: string | null; fontFamily: string | null; fontLabel?: string | null; fontCov?: Set<number> | null; fontBorrowed?: Set<number>;
    fontOptions?: { id: string; label: string }[]; fontChoice?: string; alphabets?: TextLayer[]; alphabet?: string; onLine: (n: string) => void;
    onlyUnboxed?: boolean;
  } = $props();
  const lines = $derived(layer ? (onlyUnboxed ? layer.lines.filter((l) => !l.box) : layer.lines) : []);
  let host: HTMLElement | undefined = $state();
  $effect(() => {
    if (!highlight || !host) return;
    host.querySelector(`[data-n="${CSS.escape(highlight)}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  });
  const useFont = $derived(!!layer?.font && !!fontFamily);
</script>

<div class="pane" bind:this={host}>
  {#if !layer}
    <p class="muted">No transcription for this page.</p>
  {:else}
    <p class="muted head" data-test="caption">{layer.font ? captionFor(layer.label, fontLabel) : layer.label}{layer.font && !fontFamily ? ' (the manuscript font is not loaded; showing code points)' : ''}{onlyUnboxed ? ` · ${lines.length} line${lines.length === 1 ? '' : 's'} without a position on the image (the others are on the page)` : layer.lines.some((l) => l.box) ? '' : ' · no line positions: tap a line to mark it, the image is not aligned'}</p>
    {#if alphabets.length}
      <label class="alpha">Alphabet
        <select data-test="pane-alphabet" value={alphabet} onchange={(e) => (alphabet = e.currentTarget.value)}>
          <option value="">As transcribed</option>
          {#each alphabets as a (a.layer)}<option value={a.layer}>{alphabetName(a.label)}</option>{/each}
          {#if alphabet && !alphabets.some((a) => a.layer === alphabet)}<option value={alphabet} disabled>{alphabet.replace(/^alpha_/, '')} (not on this page)</option>{/if}
        </select>
      </label>
    {/if}
    {#if alphabet && layer.layer !== alphabet}<p class="muted legend" data-test="alphabet-missing">This alphabet's transliteration does not cover this page; showing the ordinary transcription.</p>{/if}
    {#if useFont && fontOptions.length > 1}
      <div class="scribes" role="radiogroup" aria-label="Read as one scribe" data-test="scribes">
        {#each fontOptions as o}<button type="button" role="radio" aria-checked={fontChoice === o.id} class:on={fontChoice === o.id} data-test={`scribe-${o.id}`} onclick={() => (fontChoice = o.id)}>{o.id === 'default' ? 'All' : o.label.replace(/^v\d+ /, '')}</button>{/each}
      </div>
    {/if}
    {#if useFont && fontBorrowed.size}<p class="muted legend">Tinted letters are borrowed: this scribe never wrote them, so their shape is from another hand.</p>{/if}
    {#if layer.note}<p class="note">{layer.note}</p>{/if}
    {#if layer.lines.some((l) => l.glyphs?.length)}<p class="muted legend">Faded, underlined units are ones the reader was unsure of (below 70% confidence); hover or tap one for its confidence.</p>{/if}
    {#if layer.lines.some((l) => l.glyphs?.some((g) => g.f?.length))}<p class="muted legend" data-test="glyph-flag-legend"><span class="g g-missed">blue</span>: possibly missed symbol (ink without a unit) · <span class="g g-noink">struck</span>: unit without its own ink · <span class="g g-disagree">orange line</span>: differs from every transcription.</p>{/if}
    <ol>
      {#each lines as l (l.n)}
        <li>
          <button type="button" data-n={l.n} class:on={highlight === l.n} class:flagged={!!l.flags?.length} onclick={() => onLine(l.n)}>
            <span class="n">{l.n}</span>
            <span class="t" style:font-family={useFont ? `'${fontFamily}'` : null} class:font={useFont}>{#each (useFont ? toRuns(segments(l), fontCov, fontBorrowed) : segments(l).map((x) => ({ ...x, kind: 'ok' as const }))) as s}{#if s.kind === 'missing'}<span class="miss" title={s.title} data-test="missing-glyph">?</span>{:else if s.kind === 'borrowed'}<span class="bor" class:low={s.low} title={s.title}>{s.t}</span>{:else if s.low || s.title || s.flags}<span class={`g ${glyphFlagClass(s.flags) ?? ''}`} class:low={s.low} title={s.title}>{s.t}</span>{:else}{s.t}{/if}{/each}</span>
            {#if l.flags?.length}<span class="flags">{#each l.flags as f}<span class="flag" title={flagLabel(f)}>{flagLabel(f)}</span>{/each}</span>{/if}
            {#if l.glyphs && lowCount(l)}<span class="lc" title="units under 70% confidence">{lowCount(l)} unsure</span>{/if}
          </button>
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .pane { height: 100%; overflow-y: auto; padding: 8px 10px 24px; box-sizing: border-box; background: #f4ecd8; color: #2a2116; overscroll-behavior: contain; }
  .muted { color: #6e604b; font-size: 0.8rem; }
  .head { margin: 0 0 6px; }
  ol { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  button { display: flex; gap: 10px; width: 100%; text-align: left; background: none; border: 0; border-radius: 6px; padding: 4px 6px; color: inherit; cursor: pointer; font: 15px/1.5 ui-monospace, 'SFMono-Regular', Menlo, monospace; min-height: 36px; align-items: baseline; }
  button.on { background: #ffe08a; box-shadow: inset 3px 0 0 #b07a00; }
  .n { flex: none; width: 3.2em; color: #8a7a62; font-size: 0.75rem; }
  .t { overflow-wrap: anywhere; }
  .t.font { font-size: 1.5rem; line-height: 1.3; letter-spacing: 0.02em; }
  .note { margin: 0 0 6px; font-size: 0.82rem; color: #4a3d2a; border-left: 3px solid #b07a00; padding-left: 8px; }
  .legend { margin: 0 0 6px; }
  .alpha { display: flex; align-items: center; gap: 8px; margin: 0 0 8px; font: 600 0.82rem system-ui, sans-serif; color: #4a3d2a; }
  .alpha select { min-height: 40px; max-width: 100%; flex: 1; border: 1px solid #b07a00; border-radius: 8px; background: #fbf1d4; color: #2a2116; font: inherit; }
  .miss { display: inline-block; min-width: 0.9em; text-align: center; font: 700 0.7em/1.3 system-ui, sans-serif; color: #7a1f1f; background: #fbe4e0; border: 1.5px solid #a33; border-radius: 3px; margin: 0 1px; vertical-align: 0.15em; }
  .bor { color: #b0620a; background: rgba(214, 140, 30, 0.18); border-radius: 3px; }
  .scribes { display: flex; gap: 6px; flex-wrap: wrap; margin: 0 0 8px; }
  .scribes button { width: auto; min-width: 44px; min-height: 40px; justify-content: center; border: 1px solid #b07a00; border-radius: 20px; background: #fbf1d4; color: #4a3d2a; font: 600 0.85rem system-ui, sans-serif; padding: 0 14px; }
  .scribes button.on { background: #b07a00; color: #fff8e6; }
  .g-missed { background: rgba(40, 140, 255, 0.25); box-shadow: inset 0 -0.12em 0 #1f7ae0; border-radius: 2px; }
  .g-noink { text-decoration: line-through 2px #8a2bb0; }
  .g-disagree { box-shadow: inset 0 -0.12em 0 #c0611a; }
  .g-flag { box-shadow: inset 0 -0.1em 0 #777; }
  .g.low { opacity: 0.45; text-decoration: underline wavy #a33; text-underline-offset: 3px; }
  button.flagged { background: rgba(176, 122, 0, 0.1); box-shadow: inset 3px 0 0 #b07a00; }
  button.flagged.on { background: #ffe08a; }
  .flags { display: flex; gap: 4px; flex-wrap: wrap; margin-left: auto; }
  .flag, .lc { font-size: 0.68rem; padding: 0 6px; border-radius: 999px; border: 1px solid #b07a00; color: #6b4a00; background: #fbf1d4; white-space: nowrap; }
  .lc { border-color: #a33; color: #7a1f1f; background: #fbe4e0; }
  button:focus-visible { outline: 3px solid #1f6fb2; }
</style>
