// A sharp single image of a manuscript page, stitched from its IIIF tiles.
// The image server only renders its two small listed sizes (about 370 px wide) plus 512 px tiles, so a
// whole page at reading resolution has to be assembled in the browser. Results are cached per page and
// scale, as object URLs, for the life of the tab.

export interface IiifTileInfo {
  width: number;
  height: number;
  tiles?: { width: number; height?: number; scaleFactors: number[] }[];
}

export interface StitchedPage { url: string; w: number; h: number; scale: number }

const cache = new Map<string, Promise<StitchedPage>>();

/** The scale factors to load in order, coarse first, ending at the finest one whose width is <= maxW. */
export function stitchPlan(info: IiifTileInfo, maxW = 3200): number[] {
  const sfs = [...(info.tiles?.[0]?.scaleFactors ?? [1])].sort((a, b) => a - b);
  const fine = sfs.find((s) => Math.ceil(info.width / s) <= maxW) ?? sfs[sfs.length - 1];
  const coarse = sfs.find((s) => s > fine && Math.ceil(info.width / s) >= 1200);
  return coarse ? [coarse, fine] : [fine];
}

/** Tile requests for one scale factor: region in full-image pixels and the output width. */
export function tileGrid(info: IiifTileInfo, scale: number): { x: number; y: number; w: number; h: number; outW: number; outH: number }[] {
  const ts = info.tiles?.[0]?.width ?? 512;
  const th = info.tiles?.[0]?.height ?? ts;
  const rw = ts * scale, rh = th * scale;
  const out = [];
  for (let y = 0; y < info.height; y += rh) {
    for (let x = 0; x < info.width; x += rw) {
      const w = Math.min(rw, info.width - x), h = Math.min(rh, info.height - y);
      out.push({ x, y, w, h, outW: Math.ceil(w / scale), outH: Math.ceil(h / scale) });
    }
  }
  return out;
}

function loadImg(src: string): Promise<HTMLImageElement> {
  return new Promise((ok, fail) => {
    const im = new Image();
    im.decoding = 'async';
    im.onload = () => ok(im);
    im.onerror = () => fail(new Error(`tile failed: ${src}`));
    im.src = src;
  });
}

/** The page at one scale factor (1 = full resolution), stitched on a canvas. */
export function stitchPage(tilesUrl: string, info: IiifTileInfo, scale: number): Promise<StitchedPage> {
  const key = `${tilesUrl}|${scale}`;
  const hit = cache.get(key);
  if (hit) return hit;
  const p = (async () => {
    const W = Math.ceil(info.width / scale), H = Math.ceil(info.height / scale);
    const canvas = document.createElement('canvas');
    canvas.width = W; canvas.height = H;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('no canvas');
    const grid = tileGrid(info, scale);
    // A few at a time: fast on a LAN, gentle on a phone.
    for (let i = 0; i < grid.length; i += 6) {
      const batch = grid.slice(i, i + 6);
      const imgs = await Promise.all(batch.map((t) => loadImg(`${tilesUrl}/${t.x},${t.y},${t.w},${t.h}/${t.outW},/0/default.jpg`)));
      batch.forEach((t, k) => ctx.drawImage(imgs[k], Math.floor(t.x / scale), Math.floor(t.y / scale), t.outW, t.outH));
    }
    const blob: Blob = await new Promise((ok, fail) => canvas.toBlob((b) => (b ? ok(b) : fail(new Error('encode'))), 'image/jpeg', 0.92));
    return { url: URL.createObjectURL(blob), w: W, h: H, scale };
  })();
  cache.set(key, p);
  p.catch(() => cache.delete(key));
  return p;
}
