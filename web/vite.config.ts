import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

// Dev: `npm run dev` proxies the API and tiles to a running `ws serve`.
// The server refuses writes with a foreign Origin, so the proxy rewrites it to the
// loopback listener. See README.md.
const target = 'http://127.0.0.1:8460';
const proxied = {
  target,
  changeOrigin: true,
  configure(proxy: any) {
    proxy.on('proxyReq', (req: { setHeader(k: string, v: string): void }) => {
      req.setHeader('Origin', target);
    });
  },
};

// Emits /sw.js from src/sw.template.js with the app shell list and a version derived from the
// content of the build, so every deploy gets its own cache and the old ones are deleted.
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
const appBuildHash = createHash('sha256')
  .update(readFileSync(new URL('./src/App.svelte', import.meta.url)))
  .update(readFileSync(new URL('./src/components/SymbolLab.svelte', import.meta.url)))
  .digest('hex')
  .slice(0, 8);

export default defineConfig({
  define: {
    'import.meta.env.VITE_APP_VERSION': JSON.stringify(`v${pkg.version ?? '0.1.0'} · ${appBuildHash}`),
  },
  plugins: [svelte(), serviceWorker()],
  build: { outDir: 'dist', emptyOutDir: true, sourcemap: false },
  server: { proxy: { '/api': proxied, '/iiif': proxied, '/iiif-layers': proxied, '/tiles': proxied } },
  test: { environment: 'node', include: ['src/**/*.test.ts'] },
});
