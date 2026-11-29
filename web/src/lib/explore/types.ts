/** Explore mode data. Everything book-specific (pages, regions, prompts, citations) is record data. */
import type { RecordView } from '../api';

/** A box on one page, as fractions 0..1 of the page image. */
export interface Crop { page: string; x: number; y: number; w: number; h: number }

export type TaskKind = 'spot' | 'count' | 'compare' | 'build' | 'trace' | 'check' | 'pick';

/** A cited statement shown after an answer. */
export interface Known { text: string; source?: string | null }

/** One thing to check in a `check` task: a crop of the page and the competing readings of it. */
export interface CheckReading { label: string; text: string }
export interface CheckItem { id: string; region: Crop; readings: CheckReading[]; context?: CheckReading[]; note?: string | null; line?: string | null; j?: number | null }
export interface CheckData { question?: string | null; options?: string[] | null; items: CheckItem[] }

/** One glyph to name in a `pick` task ("Which symbol is this?"): a crop, the machine's guess and alternatives (type keys). */
export interface PickItem { id: string; region: Crop; line?: string | null; guess?: string | null; alts?: string[] | null; readings?: CheckReading[] | null; note?: string | null }
export interface PickData { question?: string | null; items: PickItem[] }

export interface TaskReveal {
  /** A fixed reference answer, e.g. `{value: 9, label: 'leaves in the reference count'}`. */
  answer?: { value: string | number; label: string; source?: string | null } | null;
  /** Compare with a page text layer: the lines whose boxes fall in the region. */
  text?: { layer?: string; highlight?: string; highlight_label?: string; ref?: 'line_start' | null } | null;
  /** Compare with other people's notes in the region that carry this tag. */
  notes?: { tag: string; label?: string } | null;
  /** Compare with the page's count of this field. */
  count_field?: string | null;
  /** Symbols (`set:id`) to show next to a built sign. */
  symbols?: string[];
  /** Finding keys to show, cited. */
  findings?: string[];
}

export interface TaskData {
  title: string;
  kind: TaskKind;
  /** One plain sentence: what we are trying to learn and why. */
  why: string;
  prompt?: string;
  region: Crop;
  order?: number;
  tags?: string[];
  /** Concept keys this task touches (tap-to-explain chips). */
  concepts?: string[];
  spot?: { tag: string; label?: string } | null;
  count?: { unit: string; tag?: string } | null;
  compare?: { other: Crop; options?: string[]; reasons?: string[]; question?: string } | null;
  build?: { hint?: string } | null;
  /** Trace it: the crop in page pixels (`region` is the same box as fractions). */
  trace?: { set: string; id: string; page: string; box: [number, number, number, number]; hint?: string | null; owned?: { line: string; strokes: number[][] } | null } | null;
  /** Check the reading: a queue of items, each answered by choosing which reading matches the ink. */
  check?: CheckData | null;
  /** Which symbol is this: a queue of glyphs, each answered by tapping a type; answers are atlas labels. */
  pick?: PickData | null;
  reveal?: TaskReveal;
  known?: Known[];
  /** Words to look up in the knowledge base after answering. */
  kb_query?: string | null;
}
export type Task = RecordView<TaskData>;

export interface ConceptData { title: string; terms: string[]; body: string; short?: string; sources?: Known[]; related?: string[]; order?: number; case?: boolean }
export type Concept = RecordView<ConceptData>;

export interface Prereg { question: string; prediction: string; positive_control: string; negative_control: string; falsify: string }
export type IdeaStatus = 'note' | 'checked' | 'test-drafted' | 'queued' | 'run';
export interface IdeaData {
  text: string;
  title?: string;
  crop?: Crop | null;
  composition?: string | null;
  status?: IdeaStatus;
  checked?: { ts_ms: number; hits: { key: string; title: string; status: string | null; source: string | null; snippet: string; round: string | null }[] } | null;
  prereg?: Prereg | null;
}
export type Idea = RecordView<IdeaData>;

/** "This research used these annotations": written by whoever ran the round. */
export interface UseData {
  title: string; round?: string | null; summary?: string; source?: string | null;
  annotations?: number[]; pages?: string[]; tags?: string[]; tasks?: string[]; authors?: string[];
}
export type Use = RecordView<UseData>;

/** A reader's answer to a task, as the comparison needs it. */
export interface Answer {
  markers: { x: number; y: number }[]; count: number | null; choice: string | null; reasons: string[]; why: string; composition: string | null;
}
