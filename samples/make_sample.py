#!/usr/bin/env python3
"""Regenerate the synthetic sample manuscript in samples/sample-codex/.

The pages are drawn by this script from random strokes: they are not copied
from, traced from, or modelled on any real manuscript or script, and they are
dedicated to the public domain (CC0 1.0). Needs Pillow (`pip install pillow`).

    python3 samples/make_sample.py
"""
import math
import random
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent / "sample-codex"
W, H = 900, 1200
INK = (58, 40, 28)
RED = (150, 52, 38)


def parchment(seed: int) -> Image.Image:
    rnd = random.Random(seed)
    img = Image.new("RGB", (W, H), (226, 211, 178))
    px = img.load()
    for _ in range(9000):
        x, y = rnd.randrange(W), rnd.randrange(H)
        d = rnd.randint(-14, 8)
        r, g, b = px[x, y]
        px[x, y] = (max(0, r + d), max(0, g + d), max(0, b + d))
    return img.filter(ImageFilter.GaussianBlur(1.2))


def squiggle(draw: ImageDraw.ImageDraw, rnd: random.Random, x: float, y: float, size: float, colour) -> float:
    """One made-up sign: a few joined strokes. Returns its width."""
    w = size * rnd.uniform(0.5, 1.1)
    pts = []
    for k in range(rnd.randint(3, 6)):
        t = k / 5
        pts.append((x + t * w, y - size * 0.5 * math.sin(t * math.pi * rnd.uniform(1, 3)) + rnd.uniform(-2, 2)))
    draw.line(pts, fill=colour, width=2, joint="curve")
    if rnd.random() < 0.3:
        draw.ellipse([x + w * 0.3, y - size * 0.6, x + w * 0.3 + size * 0.3, y - size * 0.3], outline=colour, width=2)
    return w


def page(n: int) -> Image.Image:
    rnd = random.Random(1000 + n)
    img = parchment(n)
    d = ImageDraw.Draw(img)
    left, right, top = 110, W - 110, 150
    if n == 1:  # a simple frame and a title band
        d.rectangle([70, 90, W - 70, H - 90], outline=RED, width=3)
        d.rectangle([80, 100, W - 80, H - 100], outline=INK, width=1)
        x = left
        while x < right - 40:
            x += squiggle(d, rnd, x, top + 20, 34, RED) + 14
        top += 80
    # A drawn initial in a box.
    d.rectangle([left, top, left + 90, top + 90], outline=RED, width=3)
    d.arc([left + 15, top + 15, left + 75, top + 75], 30, 330, fill=RED, width=5)
    y = top + 28
    for line in range(22):
        if y > H - 150:
            break
        x = left + (110 if line < 3 else 0)
        while x < right - 30:
            x += squiggle(d, rnd, x, y, 18, INK) + rnd.choice((6, 6, 6, 16))
        y += 40
        if n == 3 and line == 9:  # a figure in the middle of the last page
            cx, cy = W // 2, y + 120
            d.ellipse([cx - 110, cy - 90, cx + 110, cy + 90], outline=INK, width=3)
            for k in range(12):
                a = k * math.pi / 6
                d.line([cx, cy, cx + 100 * math.cos(a), cy + 80 * math.sin(a)], fill=RED, width=2)
            y += 260
    d.text((W // 2 - 10, H - 70), str(n), fill=INK)
    return img


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for n in (1, 2, 3):
        # Pillow writes only a minimal JFIF header: no EXIF, no comments.
        page(n).save(OUT / f"p{n}.jpg", "JPEG", quality=80, optimize=True)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
