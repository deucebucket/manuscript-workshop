import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// Dev: `npm run dev` proxies the API and tiles to a running `ws serve`.
// The server refuses writes with a foreign Origin and any unknown Host, so the
// proxy rewrites both to the loopback listener. See README.md.
// WS_DEV_TARGET=http://127.0.0.1:<port> points the proxy at another `ws serve` (a scratch library).
const target = process.env.WS_DEV_TARGET ?? 'http://127.0.0.1:8460';
// Against a proxy-mode server, stand in for the identity header the authenticating proxy adds:
// WS_DEV_LOGIN_HEADER=<the config's proxy_login_header> WS_DEV_LOGIN=<allowlisted login> npm run dev
const login = process.env.WS_DEV_LOGIN;
const loginHeader = process.env.WS_DEV_LOGIN_HEADER;
const proxied = {
  target,
  changeOrigin: true,
  configure(proxy: any) {
    proxy.on('proxyReq', (req: { setHeader(k: string, v: string): void }) => {
      req.setHeader('Origin', target);
      if (login && loginHeader) req.setHeader(loginHeader, login);
    });
  },
};

// Emits /sw.js from src/sw.template.js with the app shell list and a version derived from the
// content of the build, so every build gets its own cache and the old ones are deleted.
function serviceWorker() {
  return {
    name: 'workshop-sw',
    apply: 'build' as const,
    generateBundle(_: unknown, bundle: Record<string, { type: string; fileName: string; code?: string; source?: string | Uint8Array }>) {
      const files = Object.values(bundle).map((f) => f.fileName).filter((n) => !n.endsWith('.map')).sort();
      const h = createHash('sha256');
      for (const f of Object.values(bundle)) { h.update(f.fileName); h.update(f.type === 'chunk' ? f.code ?? '' : f.source ?? ''); }
      const static_ = ['/', '/manifest.webmanifest', '/icons/icon-192.png', '/icons/icon-512.png', '/icons/apple-touch-icon.png'];
      const precache = [...static_, ...files.map((n) => `/${n}`)];
      const tpl = readFileSync(new URL('./src/sw.template.js', import.meta.url), 'utf8');
      h.update(tpl);
      const src = tpl.replace('__VERSION__', h.digest('hex').slice(0, 12)).replace('__PRECACHE__', JSON.stringify(precache));
      (this as unknown as { emitFile(f: object): void }).emitFile({ type: 'asset', fileName: 'sw.js', source: src });
    },
  };
}

const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8'));
// A short hash of the app's sources, shown next to the version, so a stale cached build is easy to spot.
function sourceHash(dir: URL): string {
  const h = createHash('sha256');
  const walk = (d: string) => {
    for (const e of readdirSync(d, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (/\.(svelte|ts|css)$/.test(e.name) && !e.name.endsWith('.test.ts')) { h.update(p.slice(root.length)); h.update(readFileSync(p)); }
    }
  };
  const root = fileURLToPath(dir);
  walk(root);
  return h.digest('hex').slice(0, 8);
}
const appBuildHash = sourceHash(new URL('./src/', import.meta.url));

export default defineConfig({
  define: {
    'import.meta.env.VITE_APP_VERSION': JSON.stringify(`v${pkg.version ?? '0.1.0'} · ${appBuildHash}`),
  },
  plugins: [svelte(), serviceWorker()],
  build: { outDir: 'dist', emptyOutDir: true, sourcemap: false },
  // The toolbar spec lives in ../design (shared with the native app).
  server: { fs: { allow: ['..'] }, proxy: { '/api': proxied, '/iiif': proxied, '/iiif-layers': proxied, '/tiles': proxied } },
  test: { environment: 'node', include: ['src/**/*.test.ts'] },
});
