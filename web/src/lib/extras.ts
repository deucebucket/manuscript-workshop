// Optional extras: views and page tools that live in `src/extras/<name>/index.ts`. Each extra
// default-exports an `Extra`; this module merges what is there. A build without the folder (or
// with only some extras in it) simply offers less: the generic app never imports an extra itself.
import type { Component } from 'svelte';
import type { IconName } from './icons';
import type { Finding } from './api';
import type { Features } from './features';
import type { View } from './route';
import type { SymbolSet } from './lab';

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Loader = () => Promise<{ default: Component<any> }>;

/** A view of a manuscript (rendered by OtherViews with the props listed in `ViewProps`). */
export interface ExtraView {
  view: View;
  label: string;
  icon: IconName;
  keywords: string;
  /** Position among the extra views (lower first). */
  order?: number;
  load: Loader;
  /** The view's own props from the common ones. */
  props: (p: ViewProps) => Record<string, unknown>;
}

/** Props every extra view receives. Views use what they need. */
export interface ViewProps {
  m: string;
  /** The manuscript's title. */
  title: string;
  sub: string | null;
  pages: { page: string; label: string }[];
  openPage: (page: string) => void;
  openBox: (page: string, box: [number, number, number, number]) => void;
  route: (t: string | null) => void;
  askChat: (key: string | null) => void;
  askEquation: (key: string | null) => void;
}

/** What "Repair" buttons hand over: a symbol's SVG, or a crop to trace. */
export interface RepairRequest {
  m: string;
  key?: string | null;
  /** The glyph or symbol id the item stands for. */
  glyph?: string | null;
  label?: string | null;
  svg?: string | null;
  cropUrl?: string | null;
  page?: string | null;
}

/** A tool drawn over the page viewer. Rendered with `{ viewer, imageW, imageH, m, page, inset }`. */
export interface PageTool {
  id: string;
  load: Loader;
}

/** A section of the "Text and image" panel. Rendered with `{ m, page }`. */
export interface ToolsSection {
  id: string;
  /** Show it only when this feature view is on. */
  when?: View;
  load: Loader;
}

/** One result of an extra's assistant search (see `Extra.search`). */
export interface SearchHit { key: string; label: string; detail: string; crop: string | null; glyph: string; ask: string }

/** Data an extra adds to the open page, and the tab of the page's findings panel that shows it. The
 *  data comes in the page bundle under `id` when the server has that part, else from `fetch`; it is
 *  asked for only while the feature switch `id` is on. The tab is rendered with `{ m, page, label, items }`. */
export interface PagePart {
  id: string;
  /** Tab label (the count is added). */
  label: string;
  fetch: (m: string, page: string) => Promise<unknown[]>;
  load: Loader;
}

/** A tab of the assistant panel. Rendered with no props; shown while `when()` is true. */
export interface ChatMode { id: string; label: string; when: () => boolean; load: Loader }

/** A layer drawn over the whole app while the feature switch `when` is on. Rendered with `{ m }`. */
export interface Overlay { when: string; load: Loader }

/** How a finding is shown: an origin badge (dashed card when `external`). */
export interface FindingOrigin { label: string; external: boolean }

export interface Extra {
  views?: ExtraView[];
  /** Run once when the server's features are known. */
  start?: (f: Features) => void;
  /** Page data with its own tab in the page's findings panel. */
  pageParts?: PagePart[];
  /** Above the findings of the page panel. Rendered with `{ m, page, label }`. */
  pagePanelTop?: Loader;
  /** Above the list of the findings view. Rendered with `{ m }`. */
  findingsTop?: Loader;
  /** At the foot of an opened finding card. Rendered with `{ f }`. */
  findingFoot?: Loader;
  /** A badge for where a finding comes from. */
  findingOrigin?: (f: Finding) => FindingOrigin | null;
  /** Findings kept out of page views until the reader asks (may read reactive state). */
  hideFinding?: (f: Finding) => boolean;
  /** Tabs of the assistant panel besides chat and search. */
  chatModes?: ChatMode[];
  overlays?: Overlay[];
  /** A one-tap date range in the symbol filters. */
  datePreset?: import('./provenance').DatePreset;
  /** Old view names in addresses, mapped to the current ones. */
  routeAliases?: Record<string, View>;
  /** In-place repair of a symbol or crop: a modal shown while `active()` is true. */
  repair?: { open: (r: RepairRequest) => void; active: () => boolean; modal: Loader };
  pageTools?: PageTool[];
  toolsSections?: ToolsSection[];
  /** Labels of located glyphs inside a box of the page (fractions of the image), for the loupe and the assistant. */
  glyphsIn?: (box: { x: number; y: number; w: number; h: number }) => string[];
  /** How the symbol browser groups and names symbol sets (the first extra that has it wins). */
  symbolSets?: {
    /** Heading a set is listed under (null: the generic one). */
    category: (s: SymbolSet) => string | null;
    /** Headings in display order. */
    order: string[];
    /** Sets to open first when the reader has not picked one, best first. */
    preferred: (s: SymbolSet) => number;
    /** A shorter label for a set name. */
    shortName?: (name: string) => string;
  };
  /** More results for the assistant's search box, under their own heading. */
  search?: { title: string; run: (m: string, q: string) => Promise<SearchHit[]> };
  /** Order of alternative-alphabet layers (`alpha_<id>`), by id; others follow alphabetically. */
  alphabetOrder?: string[];
  /** Label of the page crop that opens in a view (the "crop to …" button), and the view it opens. */
  pageCrop?: { label: string; hint: string; view: View };
}

const found = import.meta.glob<{ default: Extra }>('../extras/*/index.ts', { eager: true });

type Lists = 'views' | 'pageTools' | 'toolsSections' | 'alphabetOrder' | 'pageParts' | 'chatModes' | 'overlays' | 'routeAliases';
type Firsts = 'repair' | 'glyphsIn' | 'pageCrop' | 'search' | 'symbolSets' | 'datePreset' | 'pagePanelTop' | 'findingsTop' | 'findingFoot' | 'findingOrigin';

/** All extras merged, in folder order. `all` keeps each extra as it is (for hooks one extra adds for another). */
export function merge(list: Extra[]): Required<Pick<Extra, Lists>> & Pick<Extra, Firsts> & { all: Extra[]; start: (f: Features) => void; hideFinding: (f: Finding) => boolean } {
  const glyphFns = list.map((e) => e.glyphsIn).filter((f): f is NonNullable<Extra['glyphsIn']> => !!f);
  const hiders = list.map((e) => e.hideFinding).filter((f): f is NonNullable<Extra['hideFinding']> => !!f);
  return {
    all: list,
    views: list.flatMap((e) => e.views ?? []),
    pageTools: list.flatMap((e) => e.pageTools ?? []),
    toolsSections: list.flatMap((e) => e.toolsSections ?? []),
    alphabetOrder: list.flatMap((e) => e.alphabetOrder ?? []),
    pageParts: list.flatMap((e) => e.pageParts ?? []),
    chatModes: list.flatMap((e) => e.chatModes ?? []),
    overlays: list.flatMap((e) => e.overlays ?? []),
    routeAliases: Object.assign({}, ...list.map((e) => e.routeAliases ?? {})),
    repair: list.find((e) => e.repair)?.repair,
    pageCrop: list.find((e) => e.pageCrop)?.pageCrop,
    search: list.find((e) => e.search)?.search,
    symbolSets: list.find((e) => e.symbolSets)?.symbolSets,
    datePreset: list.find((e) => e.datePreset)?.datePreset,
    pagePanelTop: list.find((e) => e.pagePanelTop)?.pagePanelTop,
    findingsTop: list.find((e) => e.findingsTop)?.findingsTop,
    findingFoot: list.find((e) => e.findingFoot)?.findingFoot,
    findingOrigin: list.find((e) => e.findingOrigin)?.findingOrigin,
    glyphsIn: glyphFns.length ? (b) => [...new Set(glyphFns.flatMap((f) => f(b)))] : undefined,
    start: (f) => { for (const e of list) e.start?.(f); },
    hideFinding: (f) => hiders.some((h) => h(f)),
  };
}

export const extras = merge(Object.keys(found).sort().map((k) => found[k].default));

/** The extra view for a route, if this build has it. */
export const extraView = (view: View): ExtraView | undefined => extras.views.find((v) => v.view === view);
