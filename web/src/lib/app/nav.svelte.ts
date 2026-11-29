// The route (hash) and the library lists: manuscripts and the pages of the open one.
import { api, ApiError, type Manuscript, type Page } from '../api';
import { extras } from '../extras';
import { formatHash, parseHash as parseRoute, pickManuscript, readLastManuscript, rememberManuscript, type Route } from '../route';

const parseHash = (h: string) => parseRoute(h, extras.routeAliases);

export const errText = (e: unknown) => (e instanceof ApiError ? (e.code === 'stale_image' ? 'This page image changed since it was loaded. Reloading it; try again.' : e.message) : e instanceof TypeError ? 'No connection to the server.' : String(e));

export class Nav {
  route = $state<Route>(parseHash(location.hash));
  manuscripts = $state<Manuscript[]>([]);
  /** False until the first manuscript list arrived (the empty state waits for it). */
  libraryLoaded = $state(false);
  pages = $state<Page[]>([]);
  pagesFor = $state<string | null>(null);
  error = $state<string | null>(null);

  idx = $derived(this.pages.findIndex((p) => p.page === this.route.p));
  current = $derived(this.manuscripts.find((x) => x.slug === this.route.m) ?? null);

  go = (r: Partial<Route> & { m: string | null }) => { location.hash = formatHash(r); };
  /** Change the address without a history entry (filter flips). */
  replace(r: Partial<Route> & { m: string | null }) { history.replaceState(null, '', formatHash(r)); this.route = parseHash(location.hash); }

  onHash = () => { this.route = parseHash(location.hash); this.fillManuscript(); };

  /** A bare route (`#/lab`, `#/findings`: install shortcuts) opens the manuscript used last. */
  fillManuscript() {
    if (this.route.m || this.route.view === 'chat' || !this.manuscripts.length) return;
    const m = pickManuscript(this.manuscripts.map((x) => x.slug), readLastManuscript());
    if (m) this.go({ m, p: null, view: this.route.view });
  }

  async loadManuscripts() {
    try {
      this.manuscripts = await api.manuscripts();
      this.error = null;
      this.fillManuscript();
    } catch (e) { if (!this.manuscripts.length) this.error = errText(e); }
    finally { this.libraryLoaded = true; }
  }

  async loadPages(m: string, force = false) {
    if (!force && this.pagesFor === m) return;
    if (this.pagesFor !== m) this.pages = [];
    this.pagesFor = m;
    try {
      const ps = await api.pages(m);
      if (this.pagesFor !== m) return;
      this.pages = [...ps].sort((a, b) => a.order - b.order);
      this.error = null;
      if (!this.route.p && this.route.view === 'page' && this.route.m === m && this.pages[0]) this.go({ m, p: this.pages[0].page });
    } catch (e) { if (this.pagesFor === m && !this.pages.length) this.error = errText(e); }
  }

  remember() { if (this.route.m) rememberManuscript(this.route.m); }
}
