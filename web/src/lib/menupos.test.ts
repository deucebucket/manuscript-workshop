import { describe, expect, it } from 'vitest';
import { menuLeft, menuWidth, placeMenu } from './menupos';

const vp = { w: 1440, h: 900 };
const btn = (left: number, top = 40) => ({ left, right: left + 36, top, bottom: top + 36 });

describe('menu placement', () => {
  it('keeps a menu that would pass the right edge inside the viewport', () => {
    const left = menuLeft(btn(1400), 280, vp.w, 'start');
    expect(left + 280).toBeLessThanOrEqual(vp.w - 8);
  });
  it('keeps a menu that would pass the left edge inside the viewport', () => {
    expect(menuLeft(btn(0), 280, vp.w, 'end')).toBe(8);
  });
  it('aligns to the button when there is room', () => {
    expect(menuLeft(btn(300), 280, vp.w, 'start')).toBe(300);
    expect(menuLeft(btn(600), 280, vp.w, 'end')).toBe(636 - 280);
  });
  it('opens below with a height cap when there is room, above when there is not', () => {
    const down = placeMenu(btn(100, 40), vp, 280, 'start');
    expect(down.top).toBe(80);
    expect(down.maxH).toBeLessThanOrEqual(900 - 76);
    const up = placeMenu(btn(100, 840), vp, 280, 'start');
    expect(up.top).toBeLessThan(840);
    expect(up.top + up.maxH).toBeLessThanOrEqual(840);
  });
  it('widens for long labels up to the viewport and never below the minimum', () => {
    expect(menuWidth(100, 1440)).toBe(220);
    expect(menuWidth(340, 1440)).toBe(340);
    expect(menuWidth(5000, 390)).toBe(374);
  });
});
