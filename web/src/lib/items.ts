import type { Palette, RecordView } from './api';

export interface CropBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ItemTransform {
  rotation: number;
  invert: boolean;
  mirror: boolean;
  flip_v: boolean;
  contrast: number;
  filter: string;
}

export const DEFAULT_TRANSFORM: ItemTransform = {
  rotation: 0,
  invert: false,
  mirror: false,
  flip_v: false,
  contrast: 1,
  filter: 'normal',
};

export interface SavedItem {
  title: string;
  page: string;
  box: CropBox;
  tags: string[];
  notes: string;
  transform: ItemTransform;
  thumbnail?: string | null;
}

export type SavedItemRec = RecordView<SavedItem>;

export type LinkEndpointKind = 'item' | 'page';

export interface ItemLink {
  from_kind: LinkEndpointKind;
  from_key: string;
  to_kind: LinkEndpointKind;
  to_key: string;
  label: string;
  notes: string;
}

export type ItemLinkRec = RecordView<ItemLink>;

export interface ResolvedLink {
  key: string;
  label: string;
  notes: string;
  direction: 'out' | 'in';
  otherKind: LinkEndpointKind;
  otherKey: string;
  otherItem: SavedItemRec | null;
  ts_ms: number;
}

export type CompareTarget =
  | { kind: 'page'; page: string }
  | { kind: 'item'; key: string };

export function normalizeRot(deg: number): number {
  if (!Number.isFinite(deg)) return 0;
  const n = ((Math.round(deg) % 360) + 360) % 360;
  return n === 360 ? 0 : n;
}

export function normalizeTransform(t?: Partial<ItemTransform> | null): ItemTransform {
  return {
    rotation: normalizeRot(t?.rotation ?? 0),
    invert: !!t?.invert,
    mirror: !!t?.mirror,
    flip_v: !!t?.flip_v,
    contrast: typeof t?.contrast === 'number' && Number.isFinite(t.contrast) ? Math.min(5, Math.max(0.25, t.contrast)) : 1,
    filter: typeof t?.filter === 'string' && t.filter ? t.filter : 'normal',
  };
}

export function itemCssTransform(t?: Partial<ItemTransform> | null): string | null {
  const n = normalizeTransform(t);
  const parts: string[] = [];
  if (n.rotation !== 0) parts.push(`rotate(${n.rotation}deg)`);
  if (n.mirror) parts.push('scaleX(-1)');
  if (n.flip_v) parts.push('scaleY(-1)');
  return parts.length ? parts.join(' ') : null;
}

export function itemCssFilter(t?: Partial<ItemTransform> | null): string | null {
  const n = normalizeTransform(t);
  const parts: string[] = [];
  let c = n.contrast;
  let inv = n.invert;
  if (n.filter === 'invert') inv = !inv;
  else if (n.filter === 'ink-boost') { c = Math.max(1.85, c * 1.75); parts.push('brightness(0.93)', 'saturate(1.35)'); }
  else if (n.filter === 'high-contrast') { c = Math.max(2.4, c * 2.2); parts.push('grayscale(1)'); }
  else if (n.filter === 'relief') { c = Math.max(1.85, c * 1.6); parts.push('sepia(0.35)', 'saturate(0.6)', 'brightness(1.04)'); }
  else if (n.filter === 'binarize') { c = Math.max(4.2, c * 3.5); parts.push('grayscale(1)', 'brightness(1.12)'); }
  if (Math.abs(c - 1) > 0.01) parts.unshift(`contrast(${c.toFixed(2)})`);
  if (inv) parts.push('invert(1)');
  return parts.length ? parts.join(' ') : null;
}

function slugify(raw: string): string {
  return raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48);
}

export function newItemKey(page: string, title: string, existingKeys: Iterable<string>): string {
  const used = new Set(existingKeys);
  const base = `${slugify(page) || 'page'}-${slugify(title) || 'crop'}`.slice(0, 90);
  if (!used.has(base)) return base;
  for (let i = 2; i < 10000; i++) {
    const k = `${base}-${i}`;
    if (!used.has(k)) return k;
  }
  return `${base}-${Date.now().toString(36)}`;
}

export function newLinkKey(
  fromKind: LinkEndpointKind,
  fromKey: string,
  toKind: LinkEndpointKind,
  toKey: string,
  existingKeys: Iterable<string>,
): string {
  const used = new Set(existingKeys);
  const base = `lk-${slugify(`${fromKind}-${fromKey}`)}--${slugify(`${toKind}-${toKey}`)}`.slice(0, 100);
  if (!used.has(base)) return base;
  for (let i = 2; i < 10000; i++) {
    const k = `${base}-${i}`;
    if (!used.has(k)) return k;
  }
  return `${base}-${Date.now().toString(36)}`;
}

/** All links touching `itemKey`, regardless of direction (from -> to OR to -> from). */
export function linksForItem(
  links: ItemLinkRec[],
  itemKey: string,
  itemsByKey: Map<string, SavedItemRec>,
): ResolvedLink[] {
  const out: ResolvedLink[] = [];
  for (const r of links) {
    const d = r.data;
    if (d.from_kind === 'item' && d.from_key === itemKey) {
      out.push({
        key: r.key,
        label: d.label,
        notes: d.notes,
        direction: 'out',
        otherKind: d.to_kind,
        otherKey: d.to_key,
        otherItem: d.to_kind === 'item' ? (itemsByKey.get(d.to_key) ?? null) : null,
        ts_ms: r.ts_ms,
      });
    } else if (d.to_kind === 'item' && d.to_key === itemKey) {
      out.push({
        key: r.key,
        label: d.label,
        notes: d.notes,
        direction: 'in',
        otherKind: d.from_kind,
        otherKey: d.from_key,
        otherItem: d.from_kind === 'item' ? (itemsByKey.get(d.from_key) ?? null) : null,
        ts_ms: r.ts_ms,
      });
    }
  }
  return out;
}

/** Palette tag suggestions (flat, deduplicated, preserving group order). */
export function allPaletteTags(palette: Palette | null): string[] {
  if (!palette) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const t of palette.templates ?? []) {
    const k = t.tag.trim();
    if (k && !seen.has(k.toLowerCase())) { seen.add(k.toLowerCase()); out.push(k); }
  }
  for (const g of palette.groups ?? []) {
    for (const raw of g.tags) {
      const k = raw.trim();
      if (k && !seen.has(k.toLowerCase())) { seen.add(k.toLowerCase()); out.push(k); }
    }
  }
  return out;
}

/** Distinct tags across saved items with counts, sorted by frequency then name. */
export function allItemTags(items: SavedItemRec[]): { tag: string; count: number }[] {
  const counts = new Map<string, { tag: string; count: number }>();
  for (const it of items) {
    for (const raw of it.data.tags ?? []) {
      const key = raw.trim().toLowerCase();
      if (!key) continue;
      const prev = counts.get(key);
      if (prev) prev.count += 1;
      else counts.set(key, { tag: raw.trim(), count: 1 });
    }
  }
  return [...counts.values()].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag));
}

export function filterItems(items: SavedItemRec[], tag: string, query: string): SavedItemRec[] {
  const t = tag.trim().toLowerCase();
  const q = query.trim().toLowerCase();
  return items.filter((it) => {
    if (t && !(it.data.tags ?? []).some((x) => x.toLowerCase() === t)) return false;
    if (q) {
      const hay = `${it.data.title} ${it.data.page} ${(it.data.tags ?? []).join(' ')} ${it.data.notes ?? ''}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
}

export function encodeCompareTarget(t: CompareTarget): string {
  return t.kind === 'page' ? `page:${t.page}` : `item:${t.key}`;
}

export function decodeCompareTarget(raw: string | null | undefined): CompareTarget | null {
  if (!raw) return null;
  if (raw.startsWith('page:') && raw.length > 5) return { kind: 'page', page: raw.slice(5) };
  if (raw.startsWith('item:') && raw.length > 5) return { kind: 'item', key: raw.slice(5) };
  return null;
}

export function transformSummary(t?: Partial<ItemTransform> | null): string {
  const n = normalizeTransform(t);
  const parts: string[] = [];
  if (n.rotation !== 0) parts.push(`${n.rotation}°`);
  if (n.invert) parts.push('inverted');
  if (n.mirror) parts.push('mirrored');
  if (n.flip_v) parts.push('flipped');
  if (n.filter !== 'normal') parts.push(n.filter);
  return parts.join(' · ');
}
