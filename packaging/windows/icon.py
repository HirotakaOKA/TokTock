"""Regenerate toktock.ico from the first T in the terminal wordmark."""

import math
from pathlib import Path
import struct
import zlib

ROOT = Path(__file__).resolve().parents[2]
FACE = ["#######", "#######", "  ###  ", "  ###  ",
        "  ###  ", "  ###  ", "  ###  ", "  ###  "]


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(size):
    # Sample the same violet/blue/cyan ramp as Palette::logo_at.
    scale = size / 10
    left, top = (size - 8 * scale) / 2, (size - 9 * scale) / 2
    data = bytearray()
    for y in range(size):
        data.append(0)
        for x in range(size):
            samples = []
            for sy in range(4):
                for sx in range(4):
                    u = (x + (sx + 0.5) / 4 - left) / scale
                    v = (y + (sy + 0.5) / 4 - top) / scale
                    # Expanded pulse at its positive peak uses a scale of 1.08.
                    ix = math.floor((u + 3.5 * 0.08) / 1.08)
                    iy = math.floor((v + 4 * 0.08) / 1.08)
                    shadow_x = math.floor((u - 1 + 3.5 * 0.056) / 1.056)
                    shadow_y = math.floor((v - 1 + 4 * 0.056) / 1.056)
                    if 0 <= ix < 7 and 0 <= iy < 8 and FACE[iy][ix] == "#":
                        hue = math.cos((ix / 60 * 0.75 * math.tau) - 0.16)
                        end = (193, 145, 255) if hue > 0 else (91, 225, 253)
                        shade = 1 - iy // 2 + 1
                        samples.append(tuple(max(0, min(255, round(
                            base + (e - base) * abs(hue) + 7 * shade
                        ))) for base, e in zip((119, 165, 255), end)))
                    elif (0 <= shadow_x < 7 and 0 <= shadow_y < 8 and
                          FACE[shadow_y][shadow_x] == "#"):
                        samples.append((66, 60, 120))
            n = len(samples)
            data.extend((*[round(sum(c[i] for c in samples) / n) if n else 0
                           for i in range(3)], round(n * 255 / 16)))
    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(data, 9)) + chunk(b"IEND", b""))


def main():
    sizes = [32, 16, 48, 64, 128, 256]
    images = [png(size) for size in sizes]
    offset = 6 + 16 * len(sizes)
    entries = bytearray()
    for size, image in zip(sizes, images):
        entries.extend(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32,
                                   len(image), offset))
        offset += len(image)
    (ROOT / "packaging/windows/toktock.ico").write_bytes(
        struct.pack("<HHH", 0, 1, len(sizes)) + entries + b"".join(images))


if __name__ == "__main__":
    main()
