#!/usr/bin/env python3
"""Draws the disk image's window background, dmg/background.png.

The window is 660 x 400 points (tauri.conf.json, bundle.macOS.dmg) with the
app icon centered at (180, 195) and Applications at (480, 195). Finder shows
a 144-dpi PNG at half its pixel size, so this draws at 2x: 1320 x 800.

Points scattered loosely around the app draw together as they travel right
and enter Applications as one narrow stream: the same points the first
launch gathers into the mark. The caption sits under the icons.
Finder draws the volume name "Virtues" in the title bar, so the picture
carries no wordmark.

Run from anywhere: python3 apps/web/src-tauri/dmg/background.py
The seed is fixed, so the same script draws the same picture.
"""

import random
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
FONT = HERE.parents[1] / "static" / "fonts" / "EBGaramond-Regular-latin.woff2"
OUT = HERE / "background.png"

S = 2  # pixels per point
W, H = 660, 400
PAPER = (246, 245, 242)
INK = (28, 39, 64)
SUBTLE = (96, 104, 120)
GOLD = (150, 108, 40)

APP, FOLDER = (180, 195), (480, 195)
# Finder draws each icon 128 points square; no point is drawn under one.
ICON = 66
POINTS = 900


def main() -> None:
    rng = random.Random(7)
    img = Image.new("RGBA", (W * S, H * S), PAPER + (255,))
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)

    drawn = 0
    while drawn < POINTS:
        # u runs from the app (0) to the folder (1); points bunch toward the
        # folder, and the cloud narrows from wide to a thin stream.
        u = rng.random() ** 0.8
        px = APP[0] - 100 + u * 340
        spread = 150 * (1 - u) ** 1.5 + 4
        py = APP[1] + (rng.random() + rng.random() + rng.random() - 1.5) / 1.5 * spread
        if abs(px - APP[0]) < ICON and abs(py - APP[1]) < ICON or not 30 < py < 300:
            continue
        drawn += 1
        alpha = int(255 * (0.3 + 0.48 * u) * (0.6 + 0.4 * rng.random()))
        size = (0.8 + rng.random() * 1.0) * S
        if rng.random() < 0.07:
            color, alpha = GOLD, min(242, alpha + 50)
        else:
            color = INK
        draw.ellipse([px * S, py * S, px * S + size, py * S + size], fill=color + (alpha,))

    img = Image.alpha_composite(img, layer)

    text = ImageDraw.Draw(img)
    font = ImageFont.truetype(str(FONT), 22 * S)
    caption = "Drag Virtues to Applications"
    box = text.textbbox((0, 0), caption, font=font)
    tw = box[2] - box[0]
    text.text(((W * S - tw) / 2 - box[0], 312 * S), caption, font=font, fill=INK)
    # Finder gives no sign that the copy worked and opens nothing, so the
    # window says what comes next.
    small = ImageFont.truetype(str(FONT), 16 * S)
    then = "Then open Virtues from your Applications folder."
    box = text.textbbox((0, 0), then, font=small)
    tw = box[2] - box[0]
    text.text(((W * S - tw) / 2 - box[0], 346 * S), then, font=small, fill=SUBTLE)

    img.convert("RGB").save(OUT, dpi=(144, 144), optimize=True)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
