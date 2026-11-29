// The open page: its image, notes, overlays, text, counts and research, loaded in one request
// where the server allows it (bundle.ts), and the loading/offline state the stage shows.
import { api, type Annotation, type CountInput, type CountsExport, type Finding, type PageCounts, type PageDetail, type PageTest, type TextLayer } from '../api';
import { pageLoader } from '../bundle';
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
  pageTests = $state<PageTest[]>([]);
  counts = $state<PageCounts | null>(null);
  countsExport = $state<CountsExport | null>(null);
  countsError = $state<string | null>(null);
  allFindings = $state<Finding[]>([]);
  allLoading = $state(false);

  private want: () => Features;
  private at: { m: string; p: string } | null = null;
  private fetcher = coalesce((key: string) => { const [m, p] = key.split('\u0000'); this.fetch(m, p); }, 160);

  constructor(features: () => Features) { this.want = features; }

  private send(ev: LoadEvent) { this.load = reduce(this.load, ev); }
  private isAt(m: string, p: string) { return this.at?.m === m && this.at?.p === p; }

  /** The reader moved to page `p`: the old image goes at once; the new one loads (bursts of turns load only the last). */
  open(m: string, p: string) {
    if (this.isAt(m, p) && this.load.s !== 'idle') return;
    this.at = { m, p };
    this.detail = null; this.annotations = []; this.overlayMetas = []; this.overlayInfo = {};
    this.textLayers = []; this.pageFindings = []; this.pageTests = []; this.counts = null;
    this.send({ e: 'request', key: pageKey(m, p) });
    this.fetcher.call(pageKey(m, p));
  }
  close() { this.at = null; this.detail = null; this.counts = null; this.send({ e: 'clear' }); }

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
      const d = await pageLoader.load(m, p, { counts: f.counts, tests: f.tests });
      if (!this.isAt(m, p)) return;
      this.detail = d.detail; this.annotations = d.annotations; this.textLayers = d.text; this.counts = d.counts; this.pageTests = d.tests;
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

  /** Findings, tests, text and overlays again (after a record changed). */
  async refreshResearch() {
    if (!this.at) return;
    const { m, p } = this.at;
    const f = this.want().views;
    const [t, x, ov] = await Promise.all([
      f.tests ? api.pageTests(m, p).catch(() => [] as PageTest[]) : Promise.resolve([] as PageTest[]),
      api.pageText(m, p).catch(() => [] as TextLayer[]),
      api.pageOverlays(m, p).catch(() => [] as OverlayMeta[]),
    ]);
    if (!this.isAt(m, p)) return;
    this.pageTests = t; this.textLayers = x;
    for (const o of ov) if (!this.overlayPrefs[o.layer]) this.overlayPrefs[o.layer] = loadPref(o.layer);
    this.overlayMetas = ov;
    this.refreshFindings();
  }

  async refreshFindings() {
    if (!this.at || !this.want().views.research) return;
    const { m, p } = this.at;
    const f = await api.findings(m, { page: p }).catch(() => [] as Finding[]);
    if (this.isAt(m, p)) this.pageFindings = f;
  }

  async refreshAllFindings(m: string) {
    if (!this.want().views.research) return;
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
