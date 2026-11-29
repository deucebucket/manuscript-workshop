/** Install prompt and service-worker updates, as reactive state for the UI. */
interface InstallPrompt extends Event { prompt(): Promise<void>; userChoice: Promise<{ outcome: string }> }

const DISMISS_KEY = 'ws-install-dismissed';
const dismissedRecently = () => { try { return Date.now() - Number(localStorage.getItem(DISMISS_KEY) ?? 0) < 30 * 86_400_000; } catch { return false; } };

/** `pillHidden`: the reader closed the install pill (kept for 30 days); the menu still offers to install. */
export const pwa = $state({ installable: false, installed: false, updateReady: false, pillHidden: dismissedRecently() });

export function dismissInstall() {
  pwa.pillHidden = true;
  try { localStorage.setItem(DISMISS_KEY, String(Date.now())); } catch { /* blocked storage */ }
}

const standalone = () => {
  try { return matchMedia('(display-mode: standalone)').matches || (navigator as { standalone?: boolean }).standalone === true; } catch { return false; }
};

let deferred: InstallPrompt | null = null;
let waiting: ServiceWorker | null = null;

export async function install() {
  if (!deferred) return;
  const p = deferred;
  deferred = null;
  pwa.installable = false;
  await p.prompt();
  await p.userChoice.catch(() => {});
}

/** Activate the waiting worker; the page reloads once it controls it. */
export function applyUpdate() {
  if (waiting) waiting.postMessage('SKIP_WAITING');
  else location.reload();
}

export function startPwa() {
  pwa.installed = standalone();
  addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    if (standalone()) return;
    deferred = e as InstallPrompt;
    pwa.installable = true;
  });
  addEventListener('appinstalled', () => { pwa.installed = true; pwa.installable = false; deferred = null; });
  if (!('serviceWorker' in navigator) || !import.meta.env.PROD) return;
  const hadController = !!navigator.serviceWorker.controller;
  let reloading = false;
  navigator.serviceWorker.addEventListener('controllerchange', () => {
    if (!hadController || reloading) return;   // the first install just takes control: no reload
    reloading = true;
    location.reload();
  });
  navigator.serviceWorker.register('/sw.js', { scope: '/' }).then((reg) => {
    const watch = (w: ServiceWorker | null) => {
      if (!w) return;
      w.addEventListener('statechange', () => {
        if (w.state === 'installed' && navigator.serviceWorker.controller) { waiting = w; pwa.updateReady = true; }
      });
    };
    if (reg.waiting && navigator.serviceWorker.controller) { waiting = reg.waiting; pwa.updateReady = true; }
    reg.addEventListener('updatefound', () => watch(reg.installing));
    setInterval(() => reg.update().catch(() => {}), 60 * 60 * 1000);
    // Keep the library lists for offline use from the first visit on (the worker fetches them itself).
    navigator.serviceWorker.ready.then((r) => r.active?.postMessage('WARM_LISTS')).catch(() => {});
  }).catch(() => { /* no service worker: the app still works online */ });
}
