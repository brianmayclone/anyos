#!/usr/bin/env python3
"""Build resources/world.bin for anySonar's route map.

Usage: gen_world.py ne_50m_admin_0_countries.geojson ne_110m_land.geojson FLAG_PNG_DIR out.bin

Sources (all public domain or MIT):
  Natural Earth 1:50m admin-0 countries (public domain): German names,
      label points, country shapes for the land raster.
  Natural Earth 1:110m land (public domain): coastlines.
  flag-icons by Panayiotis Lipiridis (MIT): 4x3 flags, rasterized to PNG
      beforehand (e.g. inkscape --export-type=png --export-width=80 *.svg).

Format (little endian):
  magic "WLD1", ncountry:u16, grid_w:u16, grid_h:u16, flag_w:u16, flag_h:u16, nlines:u16
  countries (sorted by code), each:
      code: 2 bytes ASCII, lon:i16, lat:i16 (degrees * 100; 0x7FFF/0x7FFF =
      no position), has_flag:u8, name_len:u8, name (UTF-8),
      flag: flag_w*flag_h*3 bytes RGB if has_flag
  grid: grid_h rows from 90N southwards, each nruns:u16 then nruns *
      (len:u16, country:u8); country is the 1-based index into the
      country list (0 = water); cells are (360/grid_w) degrees wide
  lines: nlines * (npts:u16, npts * (lon:i16, lat:i16)) in degrees * 100
"""
import json
import os
import struct
import sys

from PIL import Image, ImageDraw

GRID_W, GRID_H = 720, 360
FLAG_W, FLAG_H = 20, 15
NO_POS = 0x7FFF

# Codes the IP registries use that Natural Earth has no own country for.
EXTRA = {
    "BQ": ("Karibische Niederlande", -68.27, 12.18),
    "BV": ("Bouvetinsel", 3.41, -54.42),
    "CC": ("Kokosinseln", 96.87, -12.16),
    "CX": ("Weihnachtsinsel", 105.69, -10.48),
    "GF": ("Französisch-Guayana", -53.13, 3.93),
    "GI": ("Gibraltar", -5.35, 36.14),
    "GP": ("Guadeloupe", -61.55, 16.25),
    "MQ": ("Martinique", -61.02, 14.64),
    "RE": ("Réunion", 55.54, -21.12),
    "SJ": ("Svalbard und Jan Mayen", 16.0, 78.3),
    "TK": ("Tokelau", -171.85, -9.2),
    "TW": ("Taiwan", 120.96, 23.70),
    "UM": ("Amerikanische Überseeinseln", -160.0, 0.0),
    "YT": ("Mayotte", 45.17, -12.83),
    "EU": ("Europäische Union", None, None),
    "AP": ("Asien-Pazifik", None, None),
}
# Natural Earth codes that differ from ISO 3166 / registry usage.
RENAME = {"CN-TW": "TW"}


def code_of(p):
    for key in ("ISO_A2", "ISO_A2_EH"):
        c = RENAME.get(p.get(key) or "", p.get(key) or "")
        if len(c) == 2 and c != "-9":
            return c.upper()
    return None


def rings(geom):
    if geom["type"] == "Polygon":
        return [geom["coordinates"]]
    if geom["type"] == "MultiPolygon":
        return geom["coordinates"]
    return []


def flag_rgb(path):
    img = Image.open(path).convert("RGBA")
    bg = Image.new("RGBA", img.size, (255, 255, 255, 255))
    img = Image.alpha_composite(bg, img).convert("RGB").resize((FLAG_W, FLAG_H), Image.LANCZOS)
    return img.tobytes()


def main(ne_countries, ne_land, flag_dir, dst):
    feats = json.load(open(ne_countries, encoding="utf-8"))["features"]
    countries = {}  # code -> dict(name, lon, lat, shapes, homepart)
    for f in feats:
        p = f["properties"]
        code = code_of(p)
        if not code:
            continue
        home = p.get("HOMEPART") == 1
        c = countries.setdefault(code, {"name": None, "lon": None, "lat": None, "shapes": [], "home": False})
        c["shapes"] += rings(f["geometry"])
        if c["name"] is None or (home and not c["home"]):
            c["name"] = p.get("NAME_DE") or p.get("NAME")
            c["lon"], c["lat"] = p["LABEL_X"], p["LABEL_Y"]
            c["home"] = home
    for code, (name, lon, lat) in EXTRA.items():
        if code not in countries:
            countries[code] = {"name": name, "lon": lon, "lat": lat, "shapes": [], "home": False}
    codes = sorted(countries)
    if len(codes) > 255:
        sys.exit("too many countries for u8 grid index")

    # Land raster: each cell holds the country index painted last.
    img = Image.new("L", (GRID_W, GRID_H), 0)
    draw = ImageDraw.Draw(img)
    sx, sy = GRID_W / 360.0, GRID_H / 180.0
    for i, code in enumerate(codes):
        for poly in countries[code]["shapes"]:
            ext = poly[0]
            pts = [((lon + 180.0) * sx, (90.0 - lat) * sy) for lon, lat in ext]
            if len(pts) >= 3:
                draw.polygon(pts, fill=i + 1)
    grid = img.load()

    out = bytearray(b"WLD1")
    land = json.load(open(ne_land, encoding="utf-8"))["features"]
    lines = []
    for f in land:
        for poly in rings(f["geometry"]):
            for ring in poly:
                pts = [(round(lon * 100), round(lat * 100)) for lon, lat in ring]
                for k in range(0, len(pts), 65000):
                    lines.append(pts[k:k + 65001])
    out += struct.pack("<HHHHHH", len(codes), GRID_W, GRID_H, FLAG_W, FLAG_H, len(lines))
    flags = 0
    for code in codes:
        c = countries[code]
        lon = NO_POS if c["lon"] is None else round(c["lon"] * 100)
        lat = NO_POS if c["lat"] is None else round(c["lat"] * 100)
        png = os.path.join(flag_dir, code.lower() + ".png")
        name = c["name"].encode("utf-8")[:255]
        out += code.encode("ascii") + struct.pack("<hhBB", lon, lat, 1 if os.path.exists(png) else 0, len(name)) + name
        if os.path.exists(png):
            out += flag_rgb(png)
            flags += 1
    for y in range(GRID_H):
        runs = []
        for x in range(GRID_W):
            v = grid[x, y]
            if runs and runs[-1][1] == v:
                runs[-1][0] += 1
            else:
                runs.append([1, v])
        out += struct.pack("<H", len(runs))
        for n, v in runs:
            out += struct.pack("<HB", n, v)
    for pts in lines:
        out += struct.pack("<H", len(pts))
        for lon, lat in pts:
            out += struct.pack("<hh", lon, lat)
    with open(dst, "wb") as f:
        f.write(out)
    print(f"{len(codes)} countries ({flags} flags), {len(lines)} coast lines, {len(out)} bytes")


if __name__ == "__main__":
    main(*sys.argv[1:5])
