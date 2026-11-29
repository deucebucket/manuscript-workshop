/** Choosing which manuscript font draws the text layer: the options, the saved choice, the caption. */
export interface FontVariant {
  variant: string; label: string | null; family: string | null; hand: string | null; borrowed?: string | null;
  sha256: string; bytes: number; media_type: string;
}
export interface FontOption { id: string; label: string }

/** Alphabet fonts (variants named alpha_*) belong to the Alphabet picker, never to the scribe fonts. */
const scribeFonts = (vs: FontVariant[]) => vs.filter((v) => !v.variant.startsWith('alpha_'));

/** The font's own name: its label, else the family, else a plain description. */
export const variantLabel = (v: FontVariant) => v.label?.trim() || v.family?.trim() || (v.variant === 'default' ? 'Manuscript font' : v.variant);

/** Options for the picker: the default first, then the rest in name order (so Hand 1..5 stay in order). */
export function fontOptions(vs: FontVariant[]): FontOption[] {
  const rank = (v: FontVariant) => (v.variant === 'default' ? 0 : 1);
  return scribeFonts(vs).sort((a, b) => rank(a) - rank(b) || variantLabel(a).localeCompare(variantLabel(b), undefined, { numeric: true }))
    .map((v) => ({ id: v.variant, label: variantLabel(v) }));
}

/** The variant to use: the saved choice if it still exists, else the default, else the first. */
export function pickVariant(all: FontVariant[], choice: string | null): FontVariant | null {
  const vs = scribeFonts(all);
  return vs.find((v) => v.variant === choice) ?? vs.find((v) => v.variant === 'default') ?? vs[0] ?? null;
}

const key = (m: string) => `ws-font-choice:${m}`;
export function loadChoice(m: string): string | null {
  try { return localStorage.getItem(key(m)); } catch { return null; }
}
export function saveChoice(m: string, id: string): void {
  try { localStorage.setItem(key(m), id); } catch { /* no storage */ }
}

/**
 * The layer's caption with the font named from the font record, not from the words the layer was
 * written with: an "in <old font name> glyphs (...)" phrase becomes "in <current font label>".
 */
export function captionFor(label: string, fontLabel: string | null): string {
  if (!fontLabel) return label;
  const re = /\bin [^,()]+? glyphs(?:\s*\([^)]*\))?/i;
  return re.test(label) ? label.replace(re, `in ${fontLabel}`) : label;
}
