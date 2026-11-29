#!/usr/bin/env python3
"""Find and strip metadata in image files. Python standard library only.

Supported: PNG, JPEG, GIF, WebP. Anything that can carry text about where,
when or with what an image was made is metadata here: EXIF (including GPS),
XMP, IPTC, ICC profiles, PNG text chunks, timestamps, comments, embedded
thumbnails and any bytes after the end of the image.

    python3 tools/imgmeta.py check FILE...    # exit 1 if any file has metadata
    python3 tools/imgmeta.py strip FILE...    # rewrite files in place, metadata removed

`strip` keeps only what is needed to decode the pixels the same way, so the
picture does not change. A file whose type does not match its extension is
reported by `check` and left alone by `strip`.
"""
from __future__ import annotations

import struct
import sys
import zlib
from pathlib import Path

PNG_SIG = b"\x89PNG\r\n\x1a\n"
# Chunks that affect decoding or display. Everything else (tEXt, zTXt, iTXt,
# eXIf, tIME, iCCP, private chunks, ...) is dropped.
PNG_KEEP = {b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"sBIT", b"pHYs",
            b"acTL", b"fcTL", b"fdAT"}

IMAGE_EXTS = {".png": "png", ".jpg": "jpeg", ".jpeg": "jpeg", ".gif": "gif", ".webp": "webp"}


def sniff(data: bytes) -> str | None:
    """The image type from the file's magic bytes, or None."""
    if data.startswith(PNG_SIG):
        return "png"
    if data.startswith(b"\xff\xd8\xff"):
        return "jpeg"
    if data[:6] in (b"GIF87a", b"GIF89a"):
        return "gif"
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "webp"
    return None


class ImageError(ValueError):
    pass


# ---------------------------------------------------------------- PNG

def _png_chunks(data: bytes):
    if not data.startswith(PNG_SIG):
        raise ImageError("not a PNG")
    pos = len(PNG_SIG)
    while pos + 8 <= len(data):
        (length,) = struct.unpack(">I", data[pos:pos + 4])
        ctype = data[pos + 4:pos + 8]
        end = pos + 12 + length
        if end > len(data):
            raise ImageError("truncated PNG chunk")
        yield ctype, data[pos + 8:pos + 8 + length], pos, end
        pos = end
        if ctype == b"IEND":
            break
    yield None, data[pos:], pos, len(data)  # trailer (normally empty)


def png_findings(data: bytes) -> list[str]:
    out = []
    for ctype, body, _, _ in _png_chunks(data):
        if ctype is None:
            if body:
                out.append(f"{len(body)} bytes after IEND")
            continue
        if ctype not in PNG_KEEP:
            out.append(f"PNG chunk {ctype.decode('latin-1')}")
    return out


def png_text(data: bytes) -> list[str]:
    """Decoded text of every text chunk (used by the scanner)."""
    texts = []
    for ctype, body, _, _ in _png_chunks(data):
        try:
            if ctype == b"tEXt":
                texts.append(body.decode("latin-1"))
            elif ctype == b"zTXt":
                key, _, rest = body.partition(b"\0")
                texts.append(key.decode("latin-1") + " " + zlib.decompress(rest[1:]).decode("latin-1"))
            elif ctype == b"iTXt":
                key, _, rest = body.partition(b"\0")
                flag, method = rest[0], rest[1]
                rest = rest[2:]
                _lang, _, rest = rest.partition(b"\0")
                _tkey, _, txt = rest.partition(b"\0")
                if flag:
                    txt = zlib.decompress(txt)
                texts.append(key.decode("latin-1") + " " + txt.decode("utf-8", "replace"))
            elif ctype in (b"eXIf", b"iCCP"):
                texts.append(body.decode("latin-1"))
        except (zlib.error, IndexError):
            texts.append(f"<undecodable {ctype!r} chunk>")
    return texts


def png_strip(data: bytes) -> bytes:
    out = [PNG_SIG]
    for ctype, body, start, end in _png_chunks(data):
        if ctype is not None and ctype in PNG_KEEP:
            out.append(data[start:end])
    return b"".join(out)


# ---------------------------------------------------------------- JPEG

def _jpeg_segments(data: bytes):
    """Yield (marker, start, end) for every segment up to and including EOI, then the trailer."""
    if not data.startswith(b"\xff\xd8"):
        raise ImageError("not a JPEG")
    yield 0xD8, 0, 2
    pos = 2
    while pos < len(data):
        if data[pos] != 0xFF:
            raise ImageError(f"bad JPEG marker at {pos}")
        while pos < len(data) and data[pos] == 0xFF:
            pos += 1
        marker = data[pos]
        pos += 1
        start = pos - 2
        if marker in (0xD8, 0x01) or 0xD0 <= marker <= 0xD7:
            yield marker, start, pos
            continue
        if marker == 0xD9:
            yield marker, start, pos
            yield None, pos, len(data)
            return
        (length,) = struct.unpack(">H", data[pos:pos + 2])
        end = pos + length
        if marker == 0xDA:  # start of scan: entropy-coded data runs to the next real marker
            scan = end
            while True:
                scan = data.find(b"\xff", scan)
                if scan < 0 or scan >= len(data) - 1:
                    raise ImageError("JPEG scan data without an end marker")
                nxt = data[scan + 1]
                if nxt != 0x00 and nxt != 0xFF and not (0xD0 <= nxt <= 0xD7):
                    break
                scan += 1
            end = scan
        yield marker, start, end
        pos = end
    raise ImageError("JPEG without EOI")


def _jpeg_keep(marker: int, seg: bytes) -> bool:
    if marker == 0xE0:  # APP0: keep JFIF header only (drops JFXX thumbnails)
        return seg[4:9] == b"JFIF\0"
    if marker == 0xEE:  # APP14 Adobe: colour transform flag, needed to decode some CMYK/YCC files
        return seg[4:9] == b"Adobe"
    if 0xE1 <= marker <= 0xEF or marker == 0xFE:  # APP1-15 (EXIF, XMP, ICC, IPTC, ...) and COM
        return False
    return True


def jpeg_findings(data: bytes) -> list[str]:
    out = []
    for marker, start, end in _jpeg_segments(data):
        if marker is None:
            if end > start:
                out.append(f"{end - start} bytes after EOI")
        elif not _jpeg_keep(marker, data[start:end]):
            out.append(f"JPEG segment 0x{marker:02X}")
    return out


def jpeg_text(data: bytes) -> list[str]:
    return [data[s:e].decode("latin-1") for m, s, e in _jpeg_segments(data)
            if m is not None and (0xE1 <= m <= 0xEF or m == 0xFE)]


def jpeg_strip(data: bytes) -> bytes:
    return b"".join(data[s:e] for m, s, e in _jpeg_segments(data) if m is not None and _jpeg_keep(m, data[s:e]))


# ---------------------------------------------------------------- GIF

def _gif_blocks(data: bytes):
    """Yield (kind, start, end). kind: 'head', 'ext:<label>', 'image', 'trailer', 'tail'."""
    if data[:6] not in (b"GIF87a", b"GIF89a"):
        raise ImageError("not a GIF")
    flags = data[10]
    pos = 13
    if flags & 0x80:
        pos += 3 * (2 << (flags & 7))
    yield "head", 0, pos

    def sub_blocks(p):
        while True:
            n = data[p]
            p += 1
            if n == 0:
                return p
            p += n

    while pos < len(data):
        b = data[pos]
        if b == 0x3B:
            yield "trailer", pos, pos + 1
            yield "tail", pos + 1, len(data)
            return
        if b == 0x21:
            label = data[pos + 1]
            end = sub_blocks(pos + 2)
            yield f"ext:{label:02X}", pos, end
            pos = end
        elif b == 0x2C:
            f = data[pos + 9]
            p = pos + 10
            if f & 0x80:
                p += 3 * (2 << (f & 7))
            end = sub_blocks(p + 1)
            yield "image", pos, end
            pos = end
        else:
            raise ImageError(f"bad GIF block at {pos}")
    raise ImageError("GIF without trailer")


def _gif_keep(kind: str, seg: bytes) -> bool:
    if kind in ("head", "image", "trailer", "ext:F9"):  # F9 = graphic control (delays, transparency)
        return True
    if kind == "ext:FF":  # application extension: keep only the animation loop count
        return seg[3:14] == b"NETSCAPE2.0"
    return False  # comments (FE), plain text (01), XMP and other application blocks


def gif_findings(data: bytes) -> list[str]:
    out = []
    for kind, s, e in _gif_blocks(data):
        if kind == "tail":
            if e > s:
                out.append(f"{e - s} bytes after trailer")
        elif not _gif_keep(kind, data[s:e]):
            out.append(f"GIF block {kind}")
    return out


def gif_strip(data: bytes) -> bytes:
    return b"".join(data[s:e] for k, s, e in _gif_blocks(data) if k != "tail" and _gif_keep(k, data[s:e]))


# ---------------------------------------------------------------- WebP

WEBP_DROP = {b"EXIF", b"XMP ", b"ICCP"}


def _webp_chunks(data: bytes):
    if not (data[:4] == b"RIFF" and data[8:12] == b"WEBP"):
        raise ImageError("not a WebP")
    (riff_len,) = struct.unpack("<I", data[4:8])
    end_all = 8 + riff_len
    pos = 12
    while pos + 8 <= min(end_all, len(data)):
        ctype = data[pos:pos + 4]
        (n,) = struct.unpack("<I", data[pos + 4:pos + 8])
        end = pos + 8 + n + (n & 1)
        yield ctype, pos, end
        pos = end
    yield None, end_all, len(data)


def webp_findings(data: bytes) -> list[str]:
    out = []
    for ctype, s, e in _webp_chunks(data):
        if ctype is None:
            if e > s:
                out.append(f"{e - s} bytes after RIFF")
        elif ctype in WEBP_DROP:
            out.append(f"WebP chunk {ctype.decode('latin-1').strip()}")
    return out


def webp_strip(data: bytes) -> bytes:
    body = []
    for ctype, s, e in _webp_chunks(data):
        if ctype is None or ctype in WEBP_DROP:
            continue
        chunk = bytearray(data[s:e])
        if ctype == b"VP8X":  # clear the ICC, EXIF and XMP flags
            chunk[8] &= ~(0x20 | 0x08 | 0x04) & 0xFF
        body.append(bytes(chunk))
    payload = b"WEBP" + b"".join(body)
    return b"RIFF" + struct.pack("<I", len(payload)) + payload


# ---------------------------------------------------------------- API

_FIND = {"png": png_findings, "jpeg": jpeg_findings, "gif": gif_findings, "webp": webp_findings}
_STRIP = {"png": png_strip, "jpeg": jpeg_strip, "gif": gif_strip, "webp": webp_strip}


def findings(data: bytes, expected: str | None = None) -> list[str]:
    """Metadata found in an image, plus a type mismatch if `expected` is given."""
    kind = sniff(data)
    out = []
    if expected and kind != expected:
        out.append(f"content is {kind or 'not an image'}, extension says {expected}")
    if kind is None:
        return out
    try:
        out += _FIND[kind](data)
    except (ImageError, IndexError, struct.error) as e:
        out.append(f"unparseable {kind}: {e}")
    return out


def metadata_text(data: bytes) -> list[str]:
    """Text held in metadata containers (for the privacy scanner)."""
    kind = sniff(data)
    try:
        if kind == "png":
            return png_text(data)
        if kind == "jpeg":
            return jpeg_text(data)
    except (ImageError, IndexError, struct.error):
        return []
    return []


def strip(data: bytes) -> bytes:
    """`data` with all metadata removed. Raises ImageError for unknown or broken files."""
    kind = sniff(data)
    if kind is None:
        raise ImageError("not a supported image")
    try:
        return _STRIP[kind](data)
    except (IndexError, struct.error) as e:
        raise ImageError(f"unparseable {kind}: {e}") from e


def is_image_path(path: str | Path) -> bool:
    return Path(path).suffix.lower() in IMAGE_EXTS


def expected_kind(path: str | Path) -> str | None:
    return IMAGE_EXTS.get(Path(path).suffix.lower())


def main(argv: list[str]) -> int:
    if len(argv) < 2 or argv[0] not in ("check", "strip"):
        print(__doc__.strip().splitlines()[0])
        print("usage: imgmeta.py check|strip FILE...", file=sys.stderr)
        return 2
    cmd, files = argv[0], argv[1:]
    bad = 0
    for name in files:
        p = Path(name)
        data = p.read_bytes()
        if cmd == "check":
            f = findings(data, expected_kind(p))
            if f:
                bad += 1
                print(f"{p}: " + "; ".join(f))
        else:
            if sniff(data) != expected_kind(p):
                print(f"{p}: type does not match extension; not changed", file=sys.stderr)
                bad += 1
                continue
            new = strip(data)
            if new != data:
                p.write_bytes(new)
                print(f"{p}: stripped {len(data) - len(new)} bytes")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
