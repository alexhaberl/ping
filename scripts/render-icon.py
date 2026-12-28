#!/usr/bin/env python3
"""Render the pingtool logo from the geometry of packaging/pingtool.svg.

Usage: python3 -I scripts/render-icon.py [SIZE | --ico]

Writes packaging/pingtool.png by default or packaging/pingtool.ico with --ico.

The machine has no SVG renderer, so this script draws the same shapes with Pillow:
an arc from 0 to 270 degrees (radius 24, width 5.5, round caps), a dot of radius 7 in
the center, and a dot of radius 5 at (49, 15). It draws at 16 times the size and scales
down, for smooth edges. Keep the shapes the same as in the SVG and in app::icon.

Exit status: 0 when the file is written, 1 when Pillow is missing.
"""

import argparse
import pathlib
import sys

try:
    from PIL import Image, ImageDraw
except ImportError:
    sys.exit("render-icon.py needs Pillow (python3-pil).")

BLUE = (0x36, 0x78, 0xF5, 255)
TEAL = (0x36, 0xD6, 0xB0, 255)

parser = argparse.ArgumentParser(description="Render the pingtool logo as a PNG or Windows icon.")
output = parser.add_mutually_exclusive_group()
output.add_argument("size", nargs="?", type=int, default=256, help="PNG width and height in pixels")
output.add_argument("--ico", action="store_true", help="write a multi-size Windows icon")
args = parser.parse_args()
size = args.size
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

packaging = pathlib.Path(__file__).resolve().parent.parent / "packaging"
image = img.resize((size, size), Image.LANCZOS)
if args.ico:
    out = packaging / "pingtool.ico"
    sizes = [(side, side) for side in (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)]
    image.save(out, sizes=sizes)
else:
    out = packaging / "pingtool.png"
    image.save(out, optimize=True)
print(out)
