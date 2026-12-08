#!/usr/bin/env python3
"""Builds the world map Sontara draws oil stocks on.

Input: countries-50m.json from the world-atlas npm package (Natural Earth
1:50m, public domain). Output: a small text file of country outlines, read
by both the terminal app and the desktop app.

    npm pack world-atlas && tar xzf world-atlas-*.tgz
    pip install pycountry
    python3 tools/worldmap.py package/countries-50m.json > crates/core/src/oil/world.txt

Format, one record per line:
    C <ISO2> <lon> <lat> <name>     a country and where its marker goes
    A <ISO3>                        its three-letter code, when it has one
    P lon,lat lon,lat ...           one outline ring of the country above
Coordinates are degrees with two decimals. Fill rings with the even-odd rule.
"""
import json
import sys

import pycountry

TOL = 0.07  # degrees; Douglas-Peucker tolerance per shared border

# Where a marker sits when the largest outline's centre is off (overseas
# territories, odd shapes).
MARKER = {
    "FR": (2.4, 46.6), "US": (-98.5, 39.5), "NO": (9.0, 61.0), "NL": (5.6, 52.2),
    "GB": (-1.8, 52.8), "HR": (16.0, 45.6), "GR": (22.0, 39.4), "IT": (12.6, 42.8),
    "PT": (-8.0, 39.7), "ES": (-3.6, 40.2), "DK": (9.2, 56.1), "CN": (104.0, 34.5),
    "JP": (138.5, 36.4), "KR": (127.9, 36.4), "IN": (79.0, 22.5), "CA": (-106.0, 57.0),
    "RU": (60.0, 58.0), "SE": (15.5, 61.5), "FI": (26.0, 62.5), "MY": (102.0, 4.0),
    "ID": (115.0, -2.0), "CL": (-71.0, -34.0), "NZ": (172.0, -41.5), "MT": (14.4, 35.9),
    "CY": (33.2, 35.0), "LU": (6.1, 49.8), "EE": (25.5, 58.7), "IE": (-8.0, 53.2),
}
NAMES = {"GB": "United Kingdom", "US": "United States", "KR": "South Korea", "RU": "Russia",
         "CZ": "Czechia", "IR": "Iran", "VE": "Venezuela", "SY": "Syria", "TW": "Taiwan",
         "BO": "Bolivia", "TZ": "Tanzania", "VN": "Vietnam", "LA": "Laos", "MD": "Moldova",
         "KP": "North Korea", "CD": "DR Congo"}


def decode(topo):
    sx, sy = topo["transform"]["scale"]
    tx, ty = topo["transform"]["translate"]
    arcs = []
    for arc in topo["arcs"]:
        x = y = 0
        pts = []
        for dx, dy in arc:
            x += dx
            y += dy
            pts.append((x * sx + tx, y * sy + ty))
        arcs.append(simplify(pts, TOL))
    return arcs


def simplify(pts, tol):
    if len(pts) < 3:
        return pts
    keep = [False] * len(pts)
    keep[0] = keep[-1] = True
    stack = [(0, len(pts) - 1)]
    while stack:
        a, b = stack.pop()
        (x1, y1), (x2, y2) = pts[a], pts[b]
        dx, dy = x2 - x1, y2 - y1
        norm = (dx * dx + dy * dy) ** 0.5
        best, at = -1.0, -1
        for i in range(a + 1, b):
            px, py = pts[i]
            d = abs(dy * (px - x1) - dx * (py - y1)) / norm if norm else ((px - x1) ** 2 + (py - y1) ** 2) ** 0.5
            if d > best:
                best, at = d, i
        if best > tol:
            keep[at] = True
            stack += [(a, at), (at, b)]
    return [p for p, k in zip(pts, keep) if k]


def ring(arcs, idx):
    out = []
    for i in idx:
        pts = arcs[i] if i >= 0 else arcs[~i][::-1]
        out.extend(pts if not out else pts[1:])
    return out


def area(r):
    return 0.5 * sum(r[i][0] * r[i - 1][1] - r[i - 1][0] * r[i][1] for i in range(len(r)))


def centroid(r):
    a = area(r) or 1e-9
    cx = sum((r[i][0] + r[i - 1][0]) * (r[i][0] * r[i - 1][1] - r[i - 1][0] * r[i][1]) for i in range(len(r)))
    cy = sum((r[i][1] + r[i - 1][1]) * (r[i][0] * r[i - 1][1] - r[i - 1][0] * r[i][1]) for i in range(len(r)))
    return cx / (6 * a), cy / (6 * a)


def code_hint(g):
    c = pycountry.countries.get(numeric=str(g.get("id", "")).zfill(3)) if g.get("id") else None
    return c.alpha_2 if c else "--"


def main(path):
    topo = json.load(open(path))
    arcs = decode(topo)
    print("# Country outlines: Natural Earth 1:50m (public domain) via the world-atlas package,")
    print("# simplified by tools/worldmap.py. C <ISO2> <marker lon> <marker lat> <name>; A <ISO3>; P <ring>.")
    for g in topo["objects"]["countries"]["geometries"]:
        polys = g.get("arcs")
        if not polys:
            continue
        if g["type"] == "Polygon":
            polys = [polys]
        rings = [ring(arcs, r) for poly in polys for r in poly]
        # Rings that cross the date line (Russia's far east, Fiji) are moved
        # east as a whole, so no edge runs across the whole map.
        rings = [[(x + 360 if x < 0 else x, y) for x, y in r] if any(x < -150 for x, _ in r) and any(x > 150 for x, _ in r) else r for r in rings]
        if code_hint(g) == "RU":
            rings = [[(x + 360, y) for x, y in r] if max(x for x, _ in r) < -150 else r for r in rings]
        big = [r for r in rings if len(r) >= 4 and abs(area(r)) > 0.02]
        # Small countries (Malta) keep their largest island.
        rings = big or [max(rings, key=lambda r: abs(area(r)))]
        if not rings or all(max(p[1] for p in r) < -58 for r in rings):
            continue  # tiny islands and Antarctica
        c = pycountry.countries.get(numeric=str(g.get("id", "")).zfill(3)) if g.get("id") else None
        code = c.alpha_2 if c else "--"
        name = NAMES.get(code) or g["properties"]["name"]
        lon, lat = MARKER.get(code) or centroid(max(rings, key=lambda r: abs(area(r))))
        print(f"C {code} {lon:.2f} {lat:.2f} {name}")
        if c:
            print(f"A {c.alpha_3}")
        for r in rings:
            print("P " + " ".join(f"{x:.2f},{y:.2f}" for x, y in r))


if __name__ == "__main__":
    main(sys.argv[1])
