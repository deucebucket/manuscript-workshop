// Optional extras: views and page tools that live in `src/extras/<name>/index.ts`. Each extra
// default-exports an `Extra`; this module merges what is there. A build without the folder (or
// with only some extras in it) simply offers less: the generic app never imports an extra itself.
import type { Component } from 'svelte';
import type { IconName } from './icons';
import type { View } from './route';
import type { Task } from './explore/types';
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

/** An extra kind of Explore task: its runner and when a reader has finished it. */
export interface TaskKindExtra {
  kind: string;
  label: string;
  /** Rendered with `{ m, task, state, onSaved, onBack, onNext }`. */
  load: Loader;
  /** Per-manuscript state the runner and `done` share (loaded when a task of this kind exists). */
  state: (m: string) => Promise<unknown>;
  done: (task: Pick<Task, 'data'>, state: unknown) => boolean;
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

export interface Extra {
  views?: ExtraView[];
  /** In-place repair of a symbol or crop: a modal shown while `active()` is true. */
  repair?: { open: (r: RepairRequest) => void; active: () => boolean; modal: Loader };
  pageTools?: PageTool[];
  toolsSections?: ToolsSection[];
  taskKinds?: TaskKindExtra[];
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

/** All extras merged, in folder order. */
export function merge(list: Extra[]): Required<Pick<Extra, 'views' | 'pageTools' | 'toolsSections' | 'taskKinds' | 'alphabetOrder'>> & Pick<Extra, 'repair' | 'glyphsIn' | 'pageCrop' | 'search' | 'symbolSets'> {
  const glyphFns = list.map((e) => e.glyphsIn).filter((f): f is NonNullable<Extra['glyphsIn']> => !!f);
  return {
    views: list.flatMap((e) => e.views ?? []),
    pageTools: list.flatMap((e) => e.pageTools ?? []),
    toolsSections: list.flatMap((e) => e.toolsSections ?? []),
    taskKinds: list.flatMap((e) => e.taskKinds ?? []),
    alphabetOrder: list.flatMap((e) => e.alphabetOrder ?? []),
    repair: list.find((e) => e.repair)?.repair,
    pageCrop: list.find((e) => e.pageCrop)?.pageCrop,
    search: list.find((e) => e.search)?.search,
    symbolSets: list.find((e) => e.symbolSets)?.symbolSets,
    glyphsIn: glyphFns.length ? (b) => [...new Set(glyphFns.flatMap((f) => f(b)))] : undefined,
  };
}

export const extras = merge(Object.keys(found).sort().map((k) => found[k].default));

/** The extra view for a route, if this build has it. */
export const extraView = (view: View): ExtraView | undefined => extras.views.find((v) => v.view === view);
