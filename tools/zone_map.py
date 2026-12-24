#!/usr/bin/env python3
"""Write the map of time zones that the guided start shows.

Usage: zone_map.py ne_50m_admin_0_countries.geojson ne_10m_time_zones.geojson

Both files are from Natural Earth 5.1.2 (https://www.naturalearthdata.com), the
places of the cities from the time zone database of the host. All of it is in
the public domain. Every point on land gets the nearest city of its country
that has the same standard time, so a country with several zones is divided
where its zones are.

Format (little endian): "ZMAP", width, height and number of cities as u16. Each
city: x and y as u16, length of the name as u8, name. Then the rows from the
top, each as runs of a u16 (0 for water, else the city counted from 1) and a u8
with the length. A row ends when it is full.
"""
import json
import math
import pathlib
import re
import struct
import sys

import numpy as np
from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / "system/compositor/settings/src/introduction/zones.map"
WIDTH = 2240
NORTH, SOUTH = 79.0, -56.5
# Drawn as parts of another country, but with their own entries
PARTS = {"FR": ("GF", "GP", "MQ", "RE", "YT"), "NL": ("BQ",), "NO": ("SJ",), "AU": ("CX", "CC"), "NZ": ("TK",)}
# Its own zone, but only a village within Switzerland
ENCLAVE = "Europe/Busingen"
# Kilometres around a city that has changed its time
REACH = 450
# Areas without an own entry in the database
SAME = {"Kosovo": "RS", "Northern Cyprus": "CY", "Somaliland": "SO", "Siachen Glacier": "IN"}


def miller(lat):
    return 1.25 * math.log(math.tan(math.pi / 4 + 0.4 * math.radians(lat)))


SCALE = WIDTH / (2 * math.pi)
TOP = miller(NORTH)
HEIGHT = round((TOP - miller(SOUTH)) * SCALE / 4) * 4


def place(lon, lat):
    return (lon + 180) / 360 * WIDTH, (TOP - miller(max(-89.0, min(89.0, lat)))) * SCALE


def shapes(geometry):
    return [geometry["coordinates"]] if geometry["type"] == "Polygon" else geometry["coordinates"]


def paint(image, polygons, value):
    """Later shapes do not fill the holes of earlier ones."""
    for outer, *holes in polygons:
        mask = Image.new("1", image.size)
        draw = ImageDraw.Draw(mask)
        draw.polygon([place(*p[:2]) for p in outer], fill=1, outline=1)
        for hole in holes:
            draw.polygon([place(*p[:2]) for p in hole], fill=0)
        image.paste(value, mask=mask)


def angle(text):
    """+DDMM, +DDDMM, +DDMMSS or +DDDMMSS"""
    digits = text[1:]
    size = len(digits) - (4 if len(digits) > 5 else 2)
    value = int(digits[:size]) + int(digits[size : size + 2]) / 60 + int(digits[size + 2 :] or 0) / 3600
    return -value if text[0] == "-" else value


def standard(rule):
    """Hours east of UTC. The notation counts to the west."""
    sign, hours, minutes = re.match(r"(?:<[^>]+>|[A-Za-z]+)([+-]?)(\d+)(?::(\d+))?", rule).groups()
    value = int(hours) + int(minutes or 0) / 60
    # Ireland names the summer as its standard time.
    return 0 if rule.startswith("IST-1GMT0") else value if sign == "-" else -value


def main(countries, zones):
    rules = dict(line.split("\t")[:2] for line in (ROOT / "sysroot/System/timezones.tsv").read_text("utf-8").splitlines())
    cities = []
    for line in pathlib.Path("/usr/share/zoneinfo/zone.tab").read_text("utf-8").splitlines():
        if line and not line.startswith("#"):
            code, where, name = line.split("\t")[:3]
            lat, lon = re.match(r"([+-]\d+)([+-]\d+)", where).groups()
            lat, lon = angle(lat), angle(lon)
            if name in rules and SOUTH < lat < NORTH:
                cities.append((name, code, lon, lat, standard(rules[name])))
    cities.sort()

    size = (WIDTH, HEIGHT)
    hours = Image.new("F", size, 99.0)
    for feature in json.load(open(zones, encoding="utf-8"))["features"]:
        paint(hours, shapes(feature["geometry"]), float(feature["properties"]["zone"]))
    hours = np.asarray(hours)

    lon = (np.arange(WIDTH) + 0.5) / WIDTH * 2 * math.pi - math.pi
    y = TOP - (np.arange(HEIGHT) + 0.5) / SCALE
    lat = 2.5 * (np.arctan(np.exp(y / 1.25)) - math.pi / 4)
    lon, lat = np.meshgrid(lon, lat)

    grid = np.zeros((HEIGHT, WIDTH), np.uint16)
    unknown = set()
    for feature in json.load(open(countries, encoding="utf-8"))["features"]:
        about = feature["properties"]
        code = SAME.get(about["ADMIN"], about["ISO_A2_EH"])
        own = [n for n, c in enumerate(cities) if c[1] in (code, *PARTS.get(code, ())) and c[0] != ENCLAVE]
        mask = Image.new("L", size)
        paint(mask, shapes(feature["geometry"]), 1)
        mask = np.asarray(mask) > 0
        if not own:
            unknown.add(about["ADMIN"])
            continue
        best = np.full(mask.sum(), 1e9)
        chosen = np.zeros(mask.sum(), np.uint16)
        here = hours[mask]
        # The zones are from 2012, when Russia was an hour ahead of today.
        if code == "RU":
            here = np.where(here < 99, here - 1, here)
        # Where a city has changed its time since, the drawn zones are old.
        moved = []
        for n in own:
            x, y = place(*cities[n][2:4])
            drawn = hours[min(int(y), HEIGHT - 1), min(int(x), WIDTH - 1)] - (code == "RU")
            moved.append(abs(drawn) < 24 and drawn != cities[n][4])
        same = np.zeros(len(here), bool)
        for n in own:
            same |= here == cities[n][4]
        for n, new in zip(own, moved):
            _, _, x, h, hour = cities[n]
            a, b = math.radians(x), math.radians(h)
            near = -(np.sin(lat[mask]) * math.sin(b) + np.cos(lat[mask]) * math.cos(b) * np.cos(lon[mask] - a))
            other = same & (here != hour)
            if new:
                other &= near > -math.cos(REACH / 6371)
            near = np.where(other, 1e6, near)
            closer = near < best
            best[closer], chosen[closer] = near[closer], n + 1
        grid[mask] = chosen

    out = bytearray(b"ZMAP" + struct.pack("<HHH", WIDTH, HEIGHT, len(cities)))
    for name, _, x, h, _ in cities:
        x, h = place(x, h)
        out += struct.pack("<HHB", min(int(x), WIDTH - 1), min(int(h), HEIGHT - 1), len(name)) + name.encode()
    for row in grid:
        ends = np.append(np.flatnonzero(np.diff(row)) + 1, WIDTH)
        begin = 0
        for end in ends:
            length = int(end) - begin
            while length:
                part = min(length, 255)
                out += struct.pack("<HB", int(row[begin]), part)
                length -= part
            begin = int(end)
    TARGET.write_bytes(out)
    print(f"{WIDTH}x{HEIGHT}, {len(cities)} cities, {len(out)} bytes, without a zone: {', '.join(sorted(unknown))}")
    return grid, cities


if __name__ == "__main__":
    main(*sys.argv[1:])
