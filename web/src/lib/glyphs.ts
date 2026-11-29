/** Per-glyph confidence in a text layer: which units are marked as doubtful, and how to say so. */
import type { TextLine } from './api';

/** Units below this confidence are drawn faded and underlined. */
export const LOW_CONF = 0.7;

export interface Seg { t: string; conf: number | null; low: boolean; title: string | null; /** The unit's flags, when it has any. */ flags?: string[] }

export const isLow = (conf: number | null | undefined, cut = LOW_CONF): boolean => typeof conf === 'number' && conf < cut;

/** A line as drawable segments: its glyphs when it has them (and they spell the line), else the whole text. */
export function segments(line: Pick<TextLine, 'text' | 'glyphs'>, cut = LOW_CONF): Seg[] {
  const gs = line.glyphs;
  if (!gs?.length || gs.map((g) => g.t).join('') !== line.text) return [{ t: line.text, conf: null, low: false, title: null }];
  return gs.map((g) => {
    const conf = typeof g.conf === 'number' ? g.conf : null;
    const flags = Array.isArray(g.f) && g.f.length ? g.f : undefined;
    const parts = [conf === null || g.t.trim() === '' ? null : `confidence ${(conf * 100).toFixed(0)}%`, flags ? flags.map(glyphFlagLabel).join('; ') : null].filter(Boolean);
    const seg: Seg = { t: g.t, conf, low: isLow(conf, cut), title: parts.length ? `${g.t}: ${parts.join(' · ')}` : null };
    if (flags) seg.flags = flags;
    return seg;
  });
}

/** Number of units under the cut (spaces do not count). */
export const lowCount = (line: Pick<TextLine, 'text' | 'glyphs'>, cut = LOW_CONF): number =>
  segments(line, cut).filter((s) => s.low && s.t.trim() !== '').length;

/** Flag labels the viewer shows in words; unknown flags are shown as given. */
export const FLAG_LABEL: Record<string, string> = {
  'seen-in-training': 'seen in training: not an independent reading',
  weak: 'weak: low confidence line',
  'unmapped-row': 'row not matched to a transcription line',
  'single-source': 'position from one source only',
};
export const flagLabel = (f: string): string => FLAG_LABEL[f] ?? f;

/** Per-glyph flags (machine ink readings) in words; unknown flags are shown as given. */
export const GLYPH_FLAG_LABEL: Record<string, string> = {
  missed: 'possibly missed symbol: ink no transcription unit covers',
  strong: 'missed symbol, two detectors agree',
  excess: 'transcription unit without its own ink',
  'no-ink': 'transcription unit without its own ink',
  'disagrees-all': 'differs from every reference reading',
  low: 'low confidence',
};
export const glyphFlagLabel = (f: string): string => GLYPH_FLAG_LABEL[f] ?? f;
/** CSS class for a flagged unit: missed ink, a unit without ink, or a disagreement. */
export function glyphFlagClass(flags: string[] | undefined): string | null {
  if (!flags?.length) return null;
  if (flags.includes('missed') || flags.includes('strong')) return 'g-missed';
  if (flags.includes('excess') || flags.includes('no-ink')) return 'g-noink';
  if (flags.includes('disagrees-all')) return 'g-disagree';
  return flags.every((f) => f === 'low') ? null : 'g-flag';
}
