// Which panels and dialogs are open.
import type { SidePanel } from '../appcommands';

const flag = (k: string) => { try { return localStorage.getItem(k) === '1'; } catch { return false; } };
const setFlag = (k: string, v: boolean) => { try { localStorage.setItem(k, v ? '1' : '0'); } catch { /* blocked storage */ } };

export class Ui {
  /** The side panel (findings, saved items, counts); notes open in the same place. */
  panel = $state<SidePanel>(null);
  tagsOpen = $state(false);
  textToolsOpen = $state(false);
  chatOpen = $state(false);
  /** Phone: the library drawer. */
  navOpen = $state(false);
  /** Computer: the library column, hidden by hand (kept per device). */
  navHidden = $state(flag('ws-nav-hidden'));
  paletteOpen = $state(false);
  addOpen = $state(false);
  textsOpen = $state(false);
  removeOpen = $state(false);
  /** Dragging a box for the page crop that opens in a view, or for a saved item. */
  cropping = $state(false);
  itemCropping = $state(false);

  wide = () => typeof matchMedia !== 'undefined' && matchMedia('(min-width: 900px)').matches;

  toggleNav() {
    if (!this.wide()) { this.navOpen = !this.navOpen; return; }
    this.navHidden = !this.navHidden;
    setFlag('ws-nav-hidden', this.navHidden);
  }
  navShown() { return this.wide() ? !this.navHidden : this.navOpen; }
}
