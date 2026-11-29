#!/usr/bin/env python3
"""Test stub of the layer renderer contract (pure stdlib).

Writes two grayscale PNG layers of STUB_W x STUB_H, then layers.json last.
STUB_MODE: ok (default) | fail | slow | badjson | wrongsize | symlink
`--only a,b` (after --out) writes just those layers.
"""
import json, os, struct, sys, time, zlib

VERSION = os.environ.get("STUB_VERSION", "stub-v1")

def png(path, w, h, f):
    raw = b"".join(b"\x00" + bytes(f(x, y) & 255 for x in range(w)) for y in range(h))
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    with open(path, "wb") as fh:
        fh.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 0, 0, 0, 0))
                 + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))

def main():
    a = sys.argv[1:]
    if a == ["version"]:
        print(VERSION); return 0
    assert a[0] == "render" and a[1] == "--image" and a[3] == "--out", a
    image, out = a[2], a[4]
    only = set(a[6].split(",")) if a[5:6] == ["--only"] else None
    assert os.path.isabs(image) and os.path.isabs(out)
    mode = os.environ.get("STUB_MODE", "ok")
    if mode == "fail":
        print("boom", file=sys.stderr); return 3
    if mode == "slow":
        time.sleep(60)
    w, h = int(os.environ["STUB_W"]), int(os.environ["STUB_H"])
    if mode == "wrongsize":
        w += 1
    png(os.path.join(out, "gray.png"), w, h, lambda x, y: x)
    png(os.path.join(out, "inverted.png"), w, h, lambda x, y: 255 - x)
    if mode == "symlink":
        os.remove(os.path.join(out, "inverted.png"))
        os.symlink(os.path.abspath(__file__), os.path.join(out, "inverted.png"))
    layers = [
        {"id": "gray", "label": "Gray", "group": "stub", "info": "Test layer.", "file": "gray.png"},
        {"id": "inverted", "label": "Inverted", "group": "stub", "info": "Test layer.", "file": "inverted.png"},
    ]
    if only is not None:
        layers = [l for l in layers if l["id"] in only]
        for f in ("gray.png", "inverted.png"):
            if f[:-4] not in only:
                os.remove(os.path.join(out, f))
    doc = {"version": VERSION, "width": w if mode != "wrongsize" else w - 1, "height": h, "layers": layers}
    text = "{bad" if mode == "badjson" else json.dumps(doc)
    with open(os.path.join(out, "layers.json.tmp"), "w") as fh:
        fh.write(text)
    os.replace(os.path.join(out, "layers.json.tmp"), os.path.join(out, "layers.json"))
    return 0

sys.exit(main())
