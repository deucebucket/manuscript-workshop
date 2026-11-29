// Layout check for the workshop web app, run inside the page (e.g. Playwright
// `page.evaluate(src)`). Returns a list of problems; empty means the layout holds:
//  - the page itself must not scroll sideways;
//  - no visible element may stick out of the viewport on the right;
//  - text boxes (textarea) must wrap: no horizontal scrolling inside them.
// Used at 1366x768, 1280x720, 1440x900, 1536x864, 1280x800, 1920x1080 and 390x844.
(() => {
  const problems = [];
  const d = document.documentElement;
  if (d.scrollWidth > d.clientWidth + 1) problems.push(`page scrolls sideways by ${d.scrollWidth - d.clientWidth}px`);
  const vw = window.innerWidth;
  for (const el of document.querySelectorAll('body *')) {
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden' || cs.position === 'fixed') continue;
    if (el.closest('.openseadragon-container, .osd')) continue;   // the zoomable image may extend past its frame
    if (el.ownerSVGElement) continue;                              // drawn inside an SVG: clipped by it
    let clipped = false;                                           // inside a box that scrolls or clips sideways
    for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) {
      const ox = getComputedStyle(a).overflowX;
      if (ox !== 'visible' && a.getBoundingClientRect().right <= vw + 1) { clipped = true; break; }
    }
    if (clipped) continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    if (r.right > vw + 1) problems.push(`${el.tagName.toLowerCase()}.${String(el.className).split(' ')[0]} ends at ${Math.round(r.right)} > ${vw}`);
  }
  for (const ta of document.querySelectorAll('textarea')) {
    if (ta.scrollWidth > ta.clientWidth + 1) problems.push(`textarea ${ta.getAttribute('aria-label') ?? ''} scrolls sideways`);
  }
  return [...new Set(problems)].slice(0, 20);
})()
