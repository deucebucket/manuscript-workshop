// The server's feature switches, shared by every component (see features.ts).
import { pageLoader } from './bundle';
import { FALLBACK, loadFeatures, type Features } from './features';

export const feat = $state<{ f: Features; loaded: boolean }>({ f: FALLBACK, loaded: false });

export async function refreshFeatures(): Promise<Features> {
  const f = await loadFeatures();
  // A server without /api/features is older than the page bundle route too: do not ask for it.
  if (f.source === 'fallback') pageLoader.supported = false;
  feat.f = f;
  feat.loaded = true;
  return f;
}
