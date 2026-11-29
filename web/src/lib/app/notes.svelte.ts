// Notes on the page: placing (one tap, stamping, palette tags, templates), the bubble, the thread
// sheet, and the tag palette of the manuscript.
import { api, ApiError, type Annotation, type Kind, type NoteFields, type Palette, type Template } from '../api';
import type { Pt } from '../coords';
import { addPreset } from '../palette';
import { loadRecent, loadStamp, pushRecent, saveRecent, type Stamp } from '../stamp';
import { errText, type Nav } from './nav.svelte';
import type { PageState } from './page.svelte';
import type { Ui } from './ui.svelte';

export class Notes {
  selectedId = $state<number | null>(null);
  /** Note shown in the bubble on the image. */
  popupId = $state<number | null>(null);
  /** "+" pressed: the next tap on the page pins a note. */
  placing = $state(false);
  /** A copied note: the next tap places it (editor prefilled), or with `keep` every tap drops it. */
  stamp = $state<Stamp | null>(loadStamp());
  prefill = $state<{ kind: Kind; body: string; tags: string[]; template?: Template | null } | null>(null);
  palette = $state<Palette | null>(null);
  paletteKeep = $state(false);
  recent = $state<string[]>([]);
  me = $state<string | null>(null);
  /** A new point note being written. */
  draft = $state<Pt | null>(null);
  sheetError = $state<string | null>(null);

  sheetMode = $derived(this.draft ? 'new' as const : this.selectedId !== null ? 'view' as const : null);

  constructor(private nav: Nav, private page: PageState, private ui: Ui) {}

  private paletteFor: string | null = null;
  loadPalette(m: string) {
    if (m === this.paletteFor) return;
    this.paletteFor = m;
    api.presets(m).then((p) => { if (this.nav.route.m === m) this.palette = p; }, () => (this.palette = { groups: [], templates: [] }));
  }

  /** Per page: nothing selected, placement kept only while stamping. */
  resetForPage() {
    this.selectedId = null; this.popupId = null; this.placing = !!this.stamp; this.draft = null; this.sheetError = null;
  }

  startNew(pt: Pt | null) {
    if (!pt) return;
    this.selectedId = null; this.sheetError = null; this.ui.panel = null; this.draft = pt;
  }
  /** A marker tap shows the note in a bubble on the image; the side sheet is for replies and tags. */
  select(id: number) {
    this.placing = false;
    if (id < 0) { this.popupId = null; this.closeSheet(); this.ui.panel = 'research'; return; }
    const a = this.page.annotations.find((x) => x.id === id);
    if (a?.region) { this.popupId = this.popupId === id ? null : id; return; }
    this.openThread(id);
  }
  openThread(id: number) { this.popupId = null; this.ui.panel = null; this.draft = null; this.sheetError = null; this.selectedId = id; }
  closeSheet() { this.draft = null; this.selectedId = null; this.sheetError = null; }
  toggleAdd() { if (this.placing) this.endStamp(); else { this.placing = true; this.popupId = null; } }

  private put(a: Annotation) { this.page.annotations = [...this.page.annotations.filter((x) => x.id !== a.id), a]; }
  private swap(a: Annotation) { this.page.annotations = this.page.annotations.map((x) => (x.id === a.id ? a : x)); }

  async editNote(id: number, body: string) { this.swap(await api.update(id, { body })); }
  async deleteNote(id: number) { this.swap(await api.update(id, { status: 'deleted' })); this.popupId = null; }
  async saveFields(id: number, fields: NoteFields) { this.swap(await api.update(id, { fields })); }

  place(pt: Pt) {
    const s = this.stamp;
    if (s?.template) {            // a template asks its questions every time
      this.placing = !!s.keep;
      this.prefill = { kind: s.kind, body: s.body, tags: s.tags, template: s.template };
      this.startNew(pt);
      return;
    }
    if (s?.keep) { this.placeNote(s, pt); return; }
    if (s?.instant) { this.placeNote(s, pt).then(() => { if (this.stamp === s || this.stamp?.body === s.body) this.endStamp(); }); return; }
    this.placing = false;
    this.prefill = s ? { kind: s.kind, body: s.body, tags: s.tags } : null;
    this.startNew(pt);
  }
  /** A palette chip was tapped: the next tap on the page places it. */
  pickTag(tag: string, template: Template | null) {
    this.popupId = null; this.closeSheet();
    this.stamp = { kind: 'note', body: tag, tags: [], keep: this.paletteKeep, placed: 0, instant: !template, template };
    this.placing = true;
    if (!this.ui.wide()) this.ui.tagsOpen = false;   // phone: get the palette out of the way
  }
  /** A palette chip was dropped on the page. */
  dropTag(tag: string, templateName: string | null, pt: Pt) {
    const t = templateName ? this.palette?.templates.find((x) => x.name === templateName) ?? null : null;
    if (t) { this.prefill = { kind: 'note', body: t.tag, tags: [], template: t }; this.startNew(pt); return; }
    this.placeNote({ kind: 'note', body: tag, tags: [], keep: false, placed: 0, instant: true }, pt);
  }
  async savePalette(p: Palette) {
    if (this.nav.route.m) this.palette = await api.putPresets(this.nav.route.m, p);
  }
  async presetFrom(a: Annotation) {
    if (this.palette) await this.savePalette(addPreset(this.palette, a.body)).catch((e) => (this.sheetError = errText(e)));
  }
  copyNote(a: Annotation) {
    this.stamp = { kind: a.kind, body: a.body, tags: [...a.tags], keep: false, placed: 0 };
    this.popupId = null; this.closeSheet(); this.placing = true;
  }
  endStamp() { this.stamp = null; this.placing = false; this.prefill = null; }
  private remember(body: string) {
    const m = this.nav.route.m;
    if (!m) return;
    this.recent = pushRecent(this.recent, body);
    saveRecent(m, this.recent);
  }
  loadRecent(m: string) { this.recent = loadRecent(m); }

  /** Drop a copy of a note at `pt` without opening the editor. */
  async placeNote(s: Stamp, pt: Pt) {
    const d = this.page.detail;
    if (!d) return;
    await this.guarded(async () => {
      const made = await api.create(d.manuscript, d.page, { kind: s.kind, body: s.body, tags: s.tags, region: { image: d.image.sha256, shape: { type: 'point', x: pt.x, y: pt.y } } });
      this.put(made);
      if (this.stamp && this.stamp.body === s.body) this.stamp = { ...this.stamp, placed: this.stamp.placed + 1 };
      this.remember(s.body);
      navigator.vibrate?.(10);
    }).catch(() => {});
  }

  async guarded(fn: () => Promise<void>) {
    this.sheetError = null;
    try { await fn(); } catch (e) {
      this.sheetError = errText(e);
      if (e instanceof ApiError && e.code === 'stale_image') this.page.retry();
      throw e;
    }
  }

  async create(a: { kind: Kind; body: string; tags: string[]; keep: boolean; fields: NoteFields | null }) {
    const d = this.page.detail, pt = this.draft;
    if (!d || !pt) return;
    const { keep, fields, ...note } = a;
    const fromTemplate = this.prefill?.template ?? null;
    await this.guarded(async () => {
      const made = await api.create(d.manuscript, d.page, { ...note, ...(fields ? { fields } : {}), region: { image: d.image.sha256, shape: { type: 'point', x: pt.x, y: pt.y } } });
      this.put(made);
      this.remember(note.body);
      if (fromTemplate && this.stamp?.template && this.stamp.keep) {   // template stamping: ask again at the next tap
        this.draft = null; this.prefill = null; this.stamp = { ...this.stamp, placed: this.stamp.placed + 1 }; this.placing = true; return;
      }
      this.draft = null; this.prefill = null;
      if (keep) { this.stamp = { ...note, keep: true, placed: 1 }; this.placing = true; }
      else { this.stamp = null; this.placing = false; this.popupId = made.id; }   // show it in its bubble on the image
    }).catch(() => {});
  }
  async reply(parent: number, body: string) {
    const d = this.page.detail;
    if (!d) return;
    await this.guarded(async () => { this.put(await api.create(d.manuscript, d.page, { kind: 'note', body, parent })); }).catch(() => {});
  }
  async setTags(id: number, tags: string[]) {
    await this.guarded(async () => { this.swap(await api.update(id, { tags })); }).catch(() => {});
  }
}
