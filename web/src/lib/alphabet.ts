/**
 * Alternative alphabets: the same page text as another transliteration alphabet carves it, each drawn by its own
 * font. They live beside the ordinary text layers as layers named `alpha_<id>`, with a font variant of the same
 * name, and are chosen in their own picker, never mixed with the scribe fonts.
 */
import { extras } from './extras';

export const ALPHA_PREFIX = 'alpha_';

export const isAlphabetLayer = (l: { layer: string }) => l.layer.startsWith(ALPHA_PREFIX);
export const isAlphabetVariant = (v: { variant: string }) => v.variant.startsWith(ALPHA_PREFIX);

/** The alphabet's name from the layer label ("Alphabet: Name ..." -> "Name ..."). */
export const alphabetName = (label: string) => label.replace(/^Alphabet:\s*/i, '');

/** Alphabet layers in order: the ids in `order` first (as an extra may give it), then the rest by id. */
export function sortAlphabets<T extends { layer: string }>(ls: T[], order: string[] = extras.alphabetOrder): T[] {
  const rank = (l: T) => { const i = order.indexOf(l.layer.slice(ALPHA_PREFIX.length)); return i < 0 ? order.length : i; };
  return [...ls].sort((a, b) => rank(a) - rank(b) || a.layer.localeCompare(b.layer));
}
