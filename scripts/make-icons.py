"""Generate the icons in installer/icons (colours from docs/design.md).

    pip install pillow
    python scripts/make-icons.py FONT.ttf

FONT is a bold typeface for the letters, e.g. BIZUDPGothic-Bold.ttf.
"""

import os
import sys

from PIL import Image, ImageDraw, ImageFont

OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "installer", "icons")
SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
ACCENT = {"P": (0xC8, 0x55, 0x3D), "X": (0x2E, 0x8B, 0x6E), "D": (0x3B, 0x5B, 0xA9)}
INK = (0x22, 0x30, 0x3C)
RULE = (0xC3, 0xCB, 0xD2)


def letter(d, font, ch, cx, cy):
    bb = d.textbbox((0, 0), ch, font=font)
    d.text((cx - (bb[0] + bb[2]) / 2, cy - (bb[1] + bb[3]) / 2), ch, font=font, fill="white")


def file_icon(ch, font_path, name):
    s = 256
    im = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # sheet of paper with a folded corner
    d.rounded_rectangle([44, 10, 214, 246], radius=12, fill="white", outline=RULE + (255,), width=6)
    d.polygon([(170, 10), (214, 54), (170, 54)], fill=RULE + (255,))
    # the format: accent square with the letter
    d.rounded_rectangle([12, 96, 148, 232], radius=22, fill=ACCENT[ch] + (255,))
    letter(d, ImageFont.truetype(font_path, 104), ch, 80, 164)
    im.save(os.path.join(OUT, name), sizes=SIZES)


def app_icon(font_path):
    s = 256
    im = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([8, 8, 248, 248], radius=48, fill=INK + (255,))
    font = ImageFont.truetype(font_path, 64)
    for i, ch in enumerate("PXD"):
        x0 = 24 + i * 72
        d.rounded_rectangle([x0, 52, x0 + 64, 204], radius=14, fill=ACCENT[ch] + (255,))
        letter(d, font, ch, x0 + 32, 128)
    im.save(os.path.join(OUT, "app.ico"), sizes=SIZES)


if __name__ == "__main__":
    font = sys.argv[1]
    file_icon("P", font, "pptx.ico")
    file_icon("X", font, "xlsx.ico")
    file_icon("D", font, "docx.ico")
    app_icon(font)
    print("written to", OUT)
