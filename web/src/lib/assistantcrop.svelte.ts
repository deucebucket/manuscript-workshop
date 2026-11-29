/** A page crop (as the viewer shows it: rotated, mirrored, filtered) waiting to be sent to the assistant chat. */
export interface AssistantCrop {
  m: string; page: string; dataUrl: string;
  /** The crop box as fractions of the page image. */
  box: { x: number; y: number; w: number; h: number };
  rotation: number; mirror: boolean; flipV: boolean; invert: boolean; filter: string; contrast: number;
  /** Transcription lines the box overlaps, as `n: text`. */
  lines: string[];
}

export const assistantCrop = $state<{ crop: AssistantCrop | null }>({ crop: null });
