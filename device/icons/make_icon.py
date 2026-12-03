# Draws the Sontara app icons from the logo: a four-point star drawn with
# one hairline, with the terminal cursor at its centre. Small sizes drop
# the cursor and use a thicker line. The star is never filled and never
# glows.
#
#   python3 device/icons/make_icon.py device/icons      (needs Pillow)
#
# Writes sontara.png (512, dark), sontara-violet.png (512) and
# sontara.ico (16 to 256, dark).
import math, sys
from PIL import Image, ImageDraw

out = sys.argv[1]
VIOLET = (154, 134, 255, 255)
INK = (18, 17, 28, 255)
RIM = (44, 41, 62, 255)
BRAND = (74, 53, 200, 255)
WHITE = (246, 244, 255, 255)
K = 3.4  # matches star_points in src/brand.rs


def star(cx, cy, r, n=720):
    pts = []
    for i in range(n + 1):
        a = math.pi / 2 - i / n * 2 * math.pi
        s, c = math.sin(a), math.cos(a)
        pts.append((cx + math.copysign(abs(c) ** K, c) * r, cy - math.copysign(abs(s) ** K, s) * r))
    return pts


def icon(size, tile, rim, line, cursor_color):
    S = 1024  # drawn large, then scaled down smoothly
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((16, 16, S - 16, S - 16), radius=220, fill=tile, outline=rim, width=10 if rim else 0)
    small = size <= 32
    # The line is about 1.5 px at the final size, and thicker when small.
    width = max(10, int(S / size * (2.4 if small else 1.5)))
    r = S * (0.33 if small else 0.31)
    d.line(star(S / 2, S / 2, r), fill=line, width=width, joint="curve")
    if not small:
        h = r * 0.32
        d.line((S / 2, S / 2 - h / 2, S / 2, S / 2 + h / 2), fill=cursor_color, width=width)
    return img.resize((size, size), Image.LANCZOS)


icon(512, INK, RIM, VIOLET, WHITE).save(f"{out}/sontara.png")
icon(512, BRAND, None, WHITE, WHITE).save(f"{out}/sontara-violet.png")
sizes = [16, 24, 32, 48, 64, 128, 256]
imgs = [icon(s, INK, RIM, VIOLET, WHITE) for s in sizes]
imgs[-1].save(f"{out}/sontara.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=imgs[:-1])
