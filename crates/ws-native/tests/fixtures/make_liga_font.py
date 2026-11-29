#!/usr/bin/env python3
"""Make `liga-test.ttf`: a tiny generated font (CC0) for the shaping test. Glyphs: space, c, h and
the ligature c_h (wider than c + h), and a GSUB `liga` rule c h -> c_h, so a shaped "ch" is one
900-unit glyph and an unshaped one two 300-unit glyphs. Needs fontTools."""
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from pathlib import Path


def box(w: int, h: int):
    pen = TTGlyphPen(None)
    pen.moveTo((20, 0)); pen.lineTo((20, h)); pen.lineTo((w - 20, h)); pen.lineTo((w - 20, 0)); pen.closePath()
    return pen.glyph()


order = [".notdef", "space", "c", "h", "c_h"]
fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder(order)
fb.setupCharacterMap({0x20: "space", ord("c"): "c", ord("h"): "h"})
empty = TTGlyphPen(None).glyph()
fb.setupGlyf({".notdef": box(500, 700), "space": empty, "c": box(300, 400), "h": box(300, 700), "c_h": box(900, 700)})
fb.setupHorizontalMetrics({".notdef": (500, 20), "space": (250, 0), "c": (300, 20), "h": (300, 20), "c_h": (900, 20)})
fb.setupHorizontalHeader(ascent=800, descent=-200)
fb.setupNameTable({"familyName": "Liga Test", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
fb.setupPost()
addOpenTypeFeaturesFromString(fb.font, "feature liga { sub c h by c_h; } liga;")
fb.save(str(Path(__file__).with_name("liga-test.ttf")))
