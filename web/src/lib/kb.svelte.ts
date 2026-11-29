/** Shared knowledge-base state: whether a KB is configured, and the Fresh eyes switch. */
import { kbApi, type KbStatusInfo } from './kb';

const KEY = 'ws-fresh-eyes';
const load = () => { try { return localStorage.getItem(KEY) === '1'; } catch { return false; } };

export const kb = $state<{ enabled: boolean | null; info: KbStatusInfo | null; freshEyes: boolean }>({
  enabled: null, info: null, freshEyes: load(),
});

export function setFreshEyes(on: boolean) {
  kb.freshEyes = on;
  try { localStorage.setItem(KEY, on ? '1' : '0'); } catch { /* private mode */ }
}

let started = false;
/** Ask once whether the server has a knowledge base (404 = none: drawers stay hidden). */
/** Ask for the knowledge base's status, only when the server has one (features `kb`). */
export function startKb() {
  if (started) return;
  started = true;
  kbApi.status().then((s) => { kb.info = s; kb.enabled = true; }, () => { kb.enabled = false; });
}
