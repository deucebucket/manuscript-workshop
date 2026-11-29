// Saved items (cropped regions kept on a shelf) and the links between them and pages.
import { api } from '../api';
import { decodeCompareTarget, encodeCompareTarget, newLinkKey, type CompareTarget, type CropBox, type ItemLinkRec, type LinkEndpointKind, type SavedItem, type SavedItemRec } from '../items';
import type { Nav } from './nav.svelte';

export class Shelf {
  items = $state<SavedItemRec[]>([]);
  links = $state<ItemLinkRec[]>([]);
  selectedKey = $state<string | null>(null);
  private loadedFor: string | null = null;
  private nav!: Nav;

  constructor(nav: Nav) { this.nav = nav; }

  pageItems = $derived(this.items.filter((x) => x.data.page === this.nav.route.p));

  ensure(m: string) { if (m !== this.loadedFor) { this.loadedFor = m; this.refresh(m); } }
  async refresh(m = this.nav.route.m) {
    if (!m) return;
    const [its, lks] = await Promise.all([api.items(m).catch(() => [] as SavedItemRec[]), api.links(m).catch(() => [] as ItemLinkRec[])]);
    if (this.nav.route.m === m) { this.items = its; this.links = lks; }
  }

  save = async (key: string, data: SavedItem, linkTo?: { kind: LinkEndpointKind; key: string; label: string } | null) => {
    const m = this.nav.route.m;
    if (!m) return;
    const saved = await api.putItem(m, key, data);
    this.items = [saved, ...this.items.filter((x) => x.key !== saved.key)];
    if (linkTo) await this.link('item', saved.key, linkTo.kind, linkTo.key, linkTo.label);
  };
  update = async (key: string, data: SavedItem) => {
    const m = this.nav.route.m;
    if (!m) return;
    const saved = await api.putItem(m, key, data);
    this.items = this.items.map((x) => (x.key === key ? saved : x));
  };
  remove = async (key: string) => {
    const m = this.nav.route.m;
    if (!m) return;
    await api.deleteItem(m, key);
    this.items = this.items.filter((x) => x.key !== key);
    this.links = this.links.filter((l) => !((l.data.from_kind === 'item' && l.data.from_key === key) || (l.data.to_kind === 'item' && l.data.to_key === key)));
    if (this.selectedKey === key) this.selectedKey = null;
  };
  link = async (fromKind: LinkEndpointKind, fromKey: string, toKind: LinkEndpointKind, toKey: string, label: string) => {
    const m = this.nav.route.m;
    if (!m) return;
    const key = newLinkKey(fromKind, fromKey, toKind, toKey, this.links.map((x) => x.key));
    const saved = await api.putLink(m, key, { from_kind: fromKind, from_key: fromKey, to_kind: toKind, to_key: toKey, label, notes: '' });
    this.links = [saved, ...this.links.filter((x) => x.key !== saved.key)];
  };
  unlink = async (key: string) => {
    const m = this.nav.route.m;
    if (!m) return;
    await api.deleteLink(m, key);
    this.links = this.links.filter((x) => x.key !== key);
  };

  /** Side-by-side targets: from the address, else the first saved items, else two pages. */
  targetA = $derived<CompareTarget>(decodeCompareTarget(this.nav.route.a) ?? (this.items[0] ? { kind: 'item', key: this.items[0].key } : { kind: 'page', page: this.nav.route.p ?? this.nav.pages[0]?.page ?? '' }));
  targetB = $derived.by<CompareTarget>(() => {
    const fromRoute = decodeCompareTarget(this.nav.route.b);
    if (fromRoute) return fromRoute;
    if (this.items[1]) return { kind: 'item', key: this.items[1].key };
    const a = this.targetA;
    const aPage = a.kind === 'page' ? a.page : this.items.find((i) => i.key === a.key)?.data.page;
    return { kind: 'page', page: this.nav.pages.find((p) => p.page !== aPage)?.page ?? this.nav.pages[0]?.page ?? '' };
  });

  openCompare(a: CompareTarget, b: CompareTarget) {
    const m = this.nav.route.m;
    if (!m) return;
    this.selectedKey = null;
    this.nav.go({ m, view: 'compare', a: encodeCompareTarget(a), b: encodeCompareTarget(b) });
  }
}

export type GoToBox = (page: string, box?: CropBox | null) => void;
