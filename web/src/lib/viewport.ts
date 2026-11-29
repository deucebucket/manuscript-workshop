/**
 * The app shell is exactly the screen: never taller, so the page itself never scrolls.
 *
 * CSS does most of it (`100dvh`, `interactive-widget=resizes-content` in the viewport meta, which
 * shrinks the layout when the keyboard opens). Where the browser instead shrinks only the visual
 * viewport (older Chrome, some PWA shells), the keyboard would cover the bottom of the app and the
 * browser would scroll the page to show the focused field. Then the shell takes the visible height
 * (`--app-h`, class `vv` on <html>) and any scroll the browser makes is undone.
 */
export interface VisualViewportLike { height: number; scale: number }

/** The height the shell should take, or null to leave it to CSS (100dvh). */
export function shellHeight(innerHeight: number, vv: VisualViewportLike | null): number | null {
  if (!vv || vv.scale > 1.01) return null;          // pinch-zoomed: leave the layout alone
  return vv.height < innerHeight - 1 ? Math.round(vv.height) : null;
}

export function installViewport(win: Window = window): () => void {
  const vv = win.visualViewport;
  const root = win.document.documentElement;
  const update = () => {
    const h = shellHeight(win.innerHeight, vv);
    if (h === null) { root.classList.remove('vv'); root.style.removeProperty('--app-h'); }
    else { root.classList.add('vv'); root.style.setProperty('--app-h', `${h}px`); }
    if (win.scrollY || win.scrollX) win.scrollTo(0, 0);
  };
  const unscroll = () => { if (win.scrollY || win.scrollX) win.scrollTo(0, 0); };
  vv?.addEventListener('resize', update);
  vv?.addEventListener('scroll', unscroll);
  win.addEventListener('resize', update);
  win.addEventListener('scroll', unscroll, { passive: true });
  win.addEventListener('orientationchange', update);
  update();
  return () => {
    vv?.removeEventListener('resize', update);
    vv?.removeEventListener('scroll', unscroll);
    win.removeEventListener('resize', update);
    win.removeEventListener('scroll', unscroll);
    win.removeEventListener('orientationchange', update);
  };
}
