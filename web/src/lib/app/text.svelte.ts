// Text layers over or beside the page, and the manuscript's fonts.
import { api } from '../api';
import { isAlphabetLayer, sortAlphabets } from '../alphabet';
import { codePoints, parseCmap } from '../coverage';
import { fontOptions, loadChoice, pickVariant, saveChoice, variantLabel, type FontVariant } from '../fontchoice';
import type { TextMode } from '../findings';
import type { Nav } from './nav.svelte';
import type { PageState } from './page.svelte';

const pref = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const setPref = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } };

export class TextState {
  layerId = $state(pref('ws-text-layer', ''));
  mode = $state<TextMode>(pref('ws-text-mode', 'off') as TextMode);
  opacity = $state(0.75);
  /** Alternative alphabets (alpha_* layers) have their own picker; the layer picker lists the rest. */
  alphabet = $state(pref('ws-alphabet', ''));
  highlight = $state<string | null>(null);
  summary = $state<{ page: string; layer: string; lines: number; boxed: number }[]>([]);

  private nav!: Nav;
  private page!: PageState;
  constructor(nav: Nav, page: PageState) { this.nav = nav; this.page = page; }

  baseLayers = $derived(this.page.textLayers.filter((l) => !isAlphabetLayer(l)));
  alphaLayers = $derived(sortAlphabets(this.page.textLayers.filter(isAlphabetLayer)));
  alphaLayer = $derived(this.alphabet ? this.alphaLayers.find((l) => l.layer === this.alphabet) ?? null : null);
  layer = $derived(this.alphaLayer ?? this.baseLayers.find((l) => l.layer === this.layerId) ?? this.baseLayers[0] ?? null);
  /** A layer without positions cannot be an overlay: it shows beside the page instead (the choice is kept). */
  hasBoxes = $derived(!!this.layer?.lines.some((l) => l.box));
  shownMode = $derived<TextMode>(this.mode === 'overlay' && this.layer && !this.hasBoxes ? 'side' : this.mode);
  /** Over the image, lines without a position are listed beside it. */
  unboxedOnly = $derived(this.shownMode === 'overlay' && !!this.layer?.lines.some((l) => !l.box));
  /** Pages of this manuscript whose current layer has line positions (the Aa menu lists them). */
  overlayPages = $derived.by(() => {
    const name = this.layer?.layer;
    const boxed = new Set(this.summary.filter((x) => x.layer === name && x.boxed > 0).map((x) => x.page));
    return this.nav.pages.filter((pg) => boxed.has(pg.page));
  });

  persist() { setPref('ws-text-layer', this.layerId); setPref('ws-text-mode', this.mode); setPref('ws-alphabet', this.alphabet); }

  private summaryFor: string | null = null;
  loadSummary(m: string) {
    if (m === this.summaryFor) return;
    this.summaryFor = m;
    api.textSummary(m).then((x) => { if (this.nav.route.m === m) this.summary = x; }, () => {});
  }

  // ---- Fonts: the default (current release) and named variants; the choice is kept per reader.
  variants = $state<FontVariant[]>([]);
  choice = $state('default');
  family = $state<string | null>(null);
  cov = $state<Set<number> | null>(null);
  private fontFor: string | null = null;
  private faces = new Map<string, Set<number> | null>();
  options = $derived(fontOptions(this.variants));
  /** An alphabet layer is drawn in the alphabet's own font (the variant of the same name). */
  active = $derived(this.alphaLayer ? this.variants.find((v) => v.variant === this.alphaLayer!.layer) ?? null : pickVariant(this.variants, this.choice));
  fontLabel = $derived(this.active ? variantLabel(this.active) : null);
  borrowed = $derived(codePoints(this.active?.borrowed));

  loadVariants(m: string) {
    if (m === this.fontFor) return;
    this.fontFor = m; this.variants = []; this.family = null;
    this.choice = loadChoice(m) ?? 'default';
    api.fontVariants(m).then((vs) => { if (this.fontFor === m) this.variants = vs; }).catch(() => {});
  }
  saveChoice() { const m = this.nav.route.m; if (m && m === this.fontFor && this.variants.length) saveChoice(m, this.choice); }

  /** Fetch each font once, read which characters it really has (a missing one shows as "?"), and add it under a name carrying its hash. */
  loadFace() {
    const m = this.nav.route.m, v = this.active;
    if (!m || !v) { this.family = null; this.cov = null; return; }
    const family = `ws-font-${m.replace(/[^A-Za-z0-9_-]/g, '_')}-${v.variant.replace(/[^A-Za-z0-9_-]/g, '_')}-${v.sha256.slice(0, 8)}`;
    if (this.faces.has(family)) { this.family = family; this.cov = this.faces.get(family) ?? null; return; }
    (async () => {
      const buf = await (await fetch(api.fontUrl(m, v.variant, v.sha256))).arrayBuffer();
      const cov = parseCmap(buf);
      const face = new FontFace(family, buf);
      await face.load();
      (document.fonts as unknown as { add(f: FontFace): void }).add(face);
      this.faces.set(family, cov);
      if (this.nav.route.m === m && this.active?.sha256 === v.sha256 && this.active.variant === v.variant) { this.family = family; this.cov = cov; }
    })().catch(() => {});
  }
}
