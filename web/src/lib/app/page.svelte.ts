// The open page: its image, notes, overlays, text, counts and findings, loaded in one request
// where the server allows it (bundle.ts), and the loading/offline state the stage shows.
import { api, type Annotation, type CountInput, type CountsExport, type Finding, type PageCounts, type PageDetail, type TextLayer } from '../api';
import { pageLoader } from '../bundle';
import { extras } from '../extras';
import { isNetworkFailure, reduce, type Load, type LoadEvent } from '../offline';
import { correctionNote, loadPref, savePref, type Correction, type OverlayMeta, type OverlayPref } from '../overlay';
import type { OverlayInfo } from '../../components/OverlayLayers.svelte';
import { coalesce } from '../pageturn';
import type { Features } from '../features';
import { errText } from './nav.svelte';

export const pageKey = (m: string, p: string) => `${m}\u0000${p}`;

export class PageState {
  detail = $state<PageDetail | null>(null);
  annotations = $state<Annotation[]>([]);
  load = $state<Load>({ s: 'idle' });
  online = $state(typeof navigator === 'undefined' ? true : navigator.onLine);
  overlayMetas = $state<OverlayMeta[]>([]);
  overlayPrefs = $state<Record<string, OverlayPref>>({});
  overlayInfo = $state<Record<string, OverlayInfo>>({});
  textLayers = $state<TextLayer[]>([]);
  pageFindings = $state<Finding[]>([]);
  /** Data extras add to the page (see `PagePart` in extras.ts), by part id. */
  parts = $state<Record<string, unknown[]>>({});
  counts = $state<PageCounts | null>(null);
  countsExport = $state<CountsExport | null>(null);
  countsError = $state<string | null>(null);
  allFindings = $state<Finding[]>([]);
  allLoading = $state(false);

  private want: () => Features;
  private at: { m: string; p: string } | null = null;
  private fetcher = coalesce((key: string) => { const [m, p] = key.split('\u0000'); this.fetch(m, p); }, 160);

  constructor(features: () => Features) { this.want = features; }

  /** The extra parts whose feature switch is on. */
  private wantedParts() { const v = this.want().views; return extras.pageParts.filter((x) => v[x.id]); }
  /** How many records the page's findings panel lists (findings and extra parts). */
  get panelCount() { return this.pageFindings.length + Object.values(this.parts).reduce((n, xs) => n + xs.length, 0); }

  private send(ev: LoadEvent) { this.load = reduce(this.load, ev); }
  private isAt(m: string, p: string) { return this.at?.m === m && this.at?.p === p; }

  /** The reader moved to page `p`: the old image goes at once; the new one loads (bursts of turns load only the last). */
  open(m: string, p: string) {
    if (this.isAt(m, p) && this.load.s !== 'idle') return;
    this.at = { m, p };
    this.detail = null; this.annotations = []; this.overlayMetas = []; this.overlayInfo = {};
    this.textLayers = []; this.pageFindings = []; this.parts = {}; this.counts = null;
    this.send({ e: 'request', key: pageKey(m, p) });
    this.fetcher.call(pageKey(m, p));
  }
  /** Nothing to show (a manuscript route before its first page is known). A no-op when already clear,
   *  so calling it from an effect never writes state the effect just read. */
  close() {
    if (this.at === null && this.detail === null && this.counts === null && this.load.s === 'idle') return;
    this.at = null; this.detail = null; this.counts = null; this.send({ e: 'clear' });
  }

  /** Load the page again (after a failure, on reconnect, or when its image changed). */
  retry() {
    if (!this.at) return;
    const { m, p } = this.at;
    this.send({ e: 'request', key: pageKey(m, p) });
    this.fetcher.reset();
    this.fetcher.call(pageKey(m, p));
  }

  private async fetch(m: string, p: string) {
    const f = this.want().views;
    try {
      const d = await pageLoader.load(m, p, { counts: f.counts, parts: this.wantedParts() });
      if (!this.isAt(m, p)) return;
      this.detail = d.detail; this.annotations = d.annotations; this.textLayers = d.text; this.counts = d.counts; this.parts = d.parts;
      for (const o of d.overlays) if (!this.overlayPrefs[o.layer]) this.overlayPrefs[o.layer] = loadPref(o.layer);
      this.overlayMetas = d.overlays;
      this.send({ e: 'loaded', key: pageKey(m, p) });
      this.refreshFindings();
    } catch (e) {
      if (!this.isAt(m, p)) return;
      this.send({ e: 'failed', key: pageKey(m, p), offline: isNetworkFailure(e, navigator.onLine), message: errText(e) });
    }
  }

  setOnline(on: boolean) {
    this.online = on;
    if (on) { const was = this.load.s; this.send({ e: 'online' }); if (was === 'offline') this.retry(); }
  }

  async refreshAnnotations() {
    if (!this.at) return;
    const { m, p } = this.at;
    const a = await api.annotations(m, p).catch(() => null);
    if (a && this.isAt(m, p)) this.annotations = a;
  }

  /** Findings, extra parts, text and overlays again (after a record changed). */
  async refreshRecords() {
    if (!this.at) return;
    const { m, p } = this.at;
    const wanted = this.wantedParts();
    const [t, x, ov] = await Promise.all([
      Promise.all(wanted.map((w) => w.fetch(m, p).catch(() => [] as unknown[]))),
      api.pageText(m, p).catch(() => [] as TextLayer[]),
      api.pageOverlays(m, p).catch(() => [] as OverlayMeta[]),
    ]);
    if (!this.isAt(m, p)) return;
    this.parts = Object.fromEntries(wanted.map((w, i) => [w.id, t[i]])); this.textLayers = x;
    for (const o of ov) if (!this.overlayPrefs[o.layer]) this.overlayPrefs[o.layer] = loadPref(o.layer);
    this.overlayMetas = ov;
    this.refreshFindings();
  }

  async refreshFindings() {
    if (!this.at || !this.want().views.findings) return;
    const { m, p } = this.at;
    const f = await api.findings(m, { page: p }).catch(() => [] as Finding[]);
    if (this.isAt(m, p)) this.pageFindings = f;
  }

  async refreshAllFindings(m: string) {
    if (!this.want().views.findings) return;
    this.allLoading = true;
    const f = await api.findings(m).catch(() => [] as Finding[]);
    this.allFindings = f; this.allLoading = false;
  }

  async refreshCounts(withExport = false) {
    if (!this.at || !this.want().views.counts) return;
    const { m, p } = this.at;
    const [c, x] = await Promise.all([api.counts(m, p).catch(() => null), withExport ? api.countsExport(m).catch(() => null) : Promise.resolve(null)]);
    if (x && this.at?.m === m) this.countsExport = x;
    if (c && this.isAt(m, p)) this.counts = c;
  }
  async saveCount(field: string, input: CountInput) {
    if (!this.at) return;
    const { m, p } = this.at;
    this.countsError = null;
    try {
      this.counts = await api.setCounts(m, p, { [field]: input });
      api.countsExport(m).then((x) => (this.countsExport = x), () => {});
    } catch (e) { this.countsError = errText(e); throw e; }
  }

  setOverlayPref(layer: string, p: OverlayPref) { this.overlayPrefs[layer] = p; savePref(layer, p); }
  /** A tapped overlay item marked wrong becomes an ordinary note at the tap point. */
  async markOverlayWrong(a: Correction) {
    const d = this.detail;
    if (!d) return;
    const made = await api.create(d.manuscript, d.page, correctionNote(a, d.image.sha256));
    this.annotations = [...this.annotations.filter((x) => x.id !== made.id), made];
  }
}
