#!/usr/bin/env python3
"""render-icon.py - write packaging/pingtool.png from the geometry of packaging/pingtool.svg.

Usage: python3 -I scripts/render-icon.py [SIZE]

The machine has no SVG renderer, so this script draws the same shapes with Pillow:
an arc from 0 to 270 degrees (radius 24, width 5.5, round caps), a dot of radius 7 in
the center, and a dot of radius 5 at (49, 15). It draws at 16 times the size and scales
down, for smooth edges. Keep the shapes the same as in the SVG and in app::icon.

Exit status: 0 when the file is written, 1 when Pillow is missing.
"""

import pathlib
import sys

try:
    from PIL import Image, ImageDraw
except ImportError:
    sys.exit("render-icon.py needs Pillow (python3-pil).")

BLUE = (0x36, 0x78, 0xF5, 255)
TEAL = (0x36, 0xD6, 0xB0, 255)

size = int(sys.argv[1]) if len(sys.argv) > 1 else 256
big = size * 16
k = big / 64.0
img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
d = ImageDraw.Draw(img)


def disc(cx, cy, r, color):
    d.ellipse([(cx - r) * k, (cy - r) * k, (cx + r) * k, (cy + r) * k], fill=color)


half = 5.5 / 2
# Pillow angles go clockwise from 3 o'clock, as the SVG arc with sweep flag 1.
d.arc([(32 - 24 - half) * k, (32 - 24 - half) * k, (32 + 24 + half) * k, (32 + 24 + half) * k],
      start=0, end=270, fill=BLUE, width=round(5.5 * k))
disc(56, 32, half, BLUE)
disc(32, 8, half, BLUE)
disc(32, 32, 7, BLUE)
disc(49, 15, 5, TEAL)

out = pathlib.Path(__file__).resolve().parent.parent / "packaging" / "pingtool.png"
img.resize((size, size), Image.LANCZOS).save(out, optimize=True)
print(out)
