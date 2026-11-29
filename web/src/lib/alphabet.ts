/**
 * Alternative alphabets: the same page text as each transcription alphabet carves it, each drawn by its own font.
 * They live beside the ordinary text layers as layers named `alpha_<id>`, with a font variant of the same
 * name, and are chosen in their own picker, never mixed with the scribe fonts.
 */
export const ALPHA_PREFIX = 'alpha_';

export const isAlphabetLayer = (l: { layer: string }) => l.layer.startsWith(ALPHA_PREFIX);
export const isAlphabetVariant = (v: { variant: string }) => v.variant.startsWith(ALPHA_PREFIX);

/** The alphabet's name from the layer label ("Alphabet: Name ..." -> "Name ..."). */
export const alphabetName = (label: string) => label.replace(/^Alphabet:\s*/i, '');

/** Alphabet layers sorted by their label. */
export function sortAlphabets<T extends { layer: string; label?: string }>(ls: T[]): T[] {
  const key = (l: T) => alphabetName(l.label ?? l.layer.slice(ALPHA_PREFIX.length)).toLowerCase();
  return [...ls].sort((a, b) => key(a).localeCompare(key(b)) || a.layer.localeCompare(b.layer));
}
