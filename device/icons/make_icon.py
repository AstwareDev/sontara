# Draws the Sontara app icons from the level mark: a ring (the tank wall)
# with a fill that steps up from left to right. The tile is ultramarine
# #2b3ff0 with chalk #eeece7 on it; sontara-night.png is the graphite
# variant. Small sizes use the small mark (thicker ring, smaller fill).
#
#   python3 device/icons/make_icon.py device/icons desktop/icons   (needs Pillow)
#
# Writes to the first folder: sontara.png (512), sontara-night.png (512),
# sontara.ico (16 to 256). To the second (optional), the Tauri icon set:
# 32x32.png, 128x128.png, 128x128@2x.png, icon.png, icon.ico.
import math, sys
from PIL import Image, ImageDraw

ULTRA = (43, 63, 240, 255)
NIGHT = (15, 17, 20, 255)
CHALK = (238, 236, 231, 255)


def fill_shape(cx, cy, r, step_lo, step_hi, n=400):
    """The fill: the bottom of a circle of radius r, cut by a step. Left of
    centre it rises to step_lo, right of centre to step_hi (both are offsets
    below the centre; step_hi may be above it)."""
    yl = cy + step_lo
    yh = cy + step_hi
    xl = cx - math.sqrt(r * r - step_lo * step_lo)
    xr = cx + math.sqrt(r * r - step_hi * step_hi)
    pts = [(xl, yl), (cx, yl), (cx, yh), (xr, yh)]
    a0 = math.atan2(step_hi, xr - cx)
    a1 = math.atan2(step_lo, xl - cx)
    for i in range(n + 1):
        a = a0 + (a1 - a0) * i / n
        pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return pts


def icon(size, tile):
    S = 1024  # drawn large, then scaled down smoothly
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, S - 1, S - 1), radius=int(S * 0.225), fill=tile)
    small = size <= 32
    # The mark is 48 units across, drawn 58% of the tile wide.
    u = S * 0.58 / 48
    c = S / 2
    ring_w = (4.5 if small else 3.0) * u
    ring_r = 20.5 * u
    d.ellipse((c - ring_r - ring_w / 2, c - ring_r - ring_w / 2, c + ring_r + ring_w / 2, c + ring_r + ring_w / 2), fill=CHALK)
    d.ellipse((c - ring_r + ring_w / 2, c - ring_r + ring_w / 2, c + ring_r - ring_w / 2, c + ring_r - ring_w / 2), fill=tile)
    fr = (13.5 if small else 15.5) * u
    d.polygon(fill_shape(c, c, fr, 5 * u, -5 * u), fill=CHALK)
    return img.resize((size, size), Image.LANCZOS)


out = sys.argv[1]
icon(512, ULTRA).save(f"{out}/sontara.png")
icon(512, NIGHT).save(f"{out}/sontara-night.png")
sizes = [16, 24, 32, 48, 64, 128, 256]
imgs = [icon(s, ULTRA) for s in sizes]
imgs[-1].save(f"{out}/sontara.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=imgs[:-1])

if len(sys.argv) > 2:
    tauri = sys.argv[2]
    icon(32, ULTRA).save(f"{tauri}/32x32.png")
    icon(128, ULTRA).save(f"{tauri}/128x128.png")
    icon(256, ULTRA).save(f"{tauri}/128x128@2x.png")
    icon(512, ULTRA).save(f"{tauri}/icon.png")
    imgs[-1].save(f"{tauri}/icon.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=imgs[:-1])
