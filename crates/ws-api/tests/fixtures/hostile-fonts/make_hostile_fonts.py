#!/usr/bin/env python3
"""Regenerate the hostile test fonts (pre-release audit 3, plus variants).

Each file is small and passes a purely structural font check; each one hurt the native app or
the checker before the font check ran isolated and budgeted. Run from any directory:

    python3 make_hostile_fonts.py [OUT_DIR]

Needs fontTools (pip install fonttools). The output is deterministic.
"""
import sys
from pathlib import Path

from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphComponent

L = [chr(c) for c in range(97, 123)]


def box(x0, y0, x1, y1):
    p = TTGlyphPen(None)
    p.moveTo((x0, y0)); p.lineTo((x0, y1)); p.lineTo((x1, y1)); p.lineTo((x1, y0)); p.closePath()
    return p.glyph()


def build(upem, over=None, extra=(), fea=None):
    order = [".notdef", "space"] + L + list(extra)
    fb = FontBuilder(upem, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap({32: "space", **{ord(c): c for c in L}})
    g = {n: box(upem // 20, 0, upem // 2, upem * 7 // 10) for n in order}
    g["space"] = TTGlyphPen(None).glyph()
    g.update(over or {})
    fb.setupGlyf(g)
    fb.setupHorizontalMetrics({n: (max(1, upem * 6 // 10), 0) for n in order})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "T", "styleName": "Regular"})
    fb.setupOS2()
    fb.setupPost()
    if fea:
        addOpenTypeFeaturesFromString(fb.font, fea)
    # fixed timestamps, so the files are the same on every run
    fb.font.recalcTimestamp = False
    fb.font["head"].created = fb.font["head"].modified = 0
    return fb.font


def chain(f, depth, fan, top):
    """x0 = fan copies of b; x(i) = fan copies of x(i-1); top = x(depth-1)."""
    f.recalcBBoxes = False

    def comp(names):
        g = Glyph(); g.numberOfContours = -1; g.components = []
        for i, n in enumerate(names):
            c = GlyphComponent(); c.glyphName = n; c.x, c.y, c.flags = i * 3, i * 2, 0x4
            g.components.append(c)
        g.xMin = g.yMin = 0; g.xMax = g.yMax = 10
        return g

    for i in range(depth):
        f["glyf"][f"x{i}"] = comp(["b" if i == 0 else f"x{i-1}"] * fan)
    f["glyf"][top] = comp([f"x{depth-1}"])


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent
    out.mkdir(parents=True, exist_ok=True)
    # audit 3, M1: a 30,000-unit wide glyph in a 16-unit em (egui atlas width assert)
    build(16, {"a": box(0, 0, 30000, 12)}).save(out / "m1_panic.ttf")
    # M1 variant: 12 wide, 30,000 tall (egui atlas index panic)
    build(16, {"a": box(0, 0, 12, 30000)}).save(out / "m1_tall.ttf")
    # M1 variant: the wide glyph reached only through GSUB
    build(16, {"wide": box(0, 0, 30000, 12)}, extra=["wide"], fea="feature liga { sub e by wide; } liga;").save(out / "m1_gsub_only.ttf")
    # M2, memory: one glyph spanning +-16,000 units in a 16-unit em (7.7 GB in egui)
    build(16, {"a": box(-16000, -16000, 16000, 16000)}).save(out / "m2_memory.ttf")
    # M2, freeze: e -> evil by GSUB, evil a composite nested 30 deep, 2 per level
    f = build(1000, extra=[f"x{i}" for i in range(30)] + ["evil"], fea="feature liga { sub e by evil; } liga;")
    chain(f, 30, 2, "evil"); f.save(out / "m2_freeze.ttf")
    # M3: composites the checker drew for 84 s / for ever
    f = build(1000, extra=[f"x{i}" for i in range(30)]); chain(f, 30, 2, "a"); f.save(out / "m3_slow_check.ttf")
    f = build(1000, extra=[f"x{i}" for i in range(8)]); chain(f, 8, 40, "a"); f.save(out / "m3_endless_check.ttf")
    f = build(1000, extra=[f"x{i}" for i in range(4)]); chain(f, 4, 200, "a"); f.save(out / "m3_wide_composite.ttf")
    # the same shapes in a 1000-unit em with ordinary vertical metrics, so only the glyph box is wrong
    build(1000, {"a": box(0, 0, 30000, 700)}).save(out / "wide_glyph.ttf")
    build(1000, {"a": box(0, 0, 500, 30000)}).save(out / "tall_glyph.ttf")
    build(1000, {"wide": box(0, 0, 30000, 700)}, extra=["wide"], fea="feature liga { sub e by wide; } liga;").save(out / "wide_gsub_only.ttf")
    # an advance of 40 em
    f = build(1000); f["hmtx"]["a"] = (40000, 0); f.save(out / "huge_advance.ttf")
    # a well-behaved control built the same way
    build(1000).save(out / "control.ttf")


if __name__ == "__main__":
    main()
