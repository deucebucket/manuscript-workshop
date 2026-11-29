/**
 * Shared state of the assistant panel that other views write to: a page crop to ask about (as the
 * reader sees it: orientation and filter included) and the symbol sets already fetched per manuscript.
 */
import type { SymbolSet } from './lab';

export interface AiCropAttachment {
  m: string;
  page: string;
  dataUrl: string;
  box: { x: number; y: number; w: number; h: number };
  rotation: number;
  mirror: boolean;
  flipV: boolean;
  invert: boolean;
  filter: string;
  contrast: number;
  /** Labels of located glyphs inside the crop (empty when the build has no glyph locations). */
  glyphs: string[];
  lines: string[];
}

export const assistantState = $state<{ aiCrop: AiCropAttachment | null; symbolCache: Map<string, SymbolSet[]> }>({
  aiCrop: null,
  symbolCache: new Map(),
});
