/**
 * The manuscript font as the app has loaded it (family name, the characters it really has, the
 * "read as one scribe" choice), shared with views that draw glyphs without being handed it as props
 * (the Atlas, the "Which symbol is this?" runner). App.svelte keeps it up to date.
 */
export const msFont = $state<{
  family: string | null; cov: Set<number> | null; label: string | null;
  options: { id: string; label: string }[]; choice: string; setChoice: ((id: string) => void) | null;
}>({ family: null, cov: null, label: null, options: [], choice: 'default', setChoice: null });

/** Characters never checked against the font: spaces and ASCII punctuation (as lib/coverage). */
const SKIP = /^[\s\x00-\x2f\x3a-\x40\x5b-\x60\x7b-\x7f]$/;

/** True when every letter of `text` is in the loaded font (unknown coverage counts as yes). */
export function drawable(text: string, cov: Set<number> | null): boolean {
  if (!cov) return true;
  for (const ch of text) if (!SKIP.test(ch) && !cov.has(ch.codePointAt(0)!)) return false;
  return true;
}
