#!/usr/bin/env python3
"""Build an IP-to-country table for anySonar (resources/geo_*.bin).

Usage:
  gen_geo.py rir   out.bin delegated-*-extended-latest...
  gen_geo.py dbip  out.bin dbip-country-lite-YYYY-MM.csv[.gz]

Sources:
  rir   The five Regional Internet Registries publish their delegations as
        public "delegated-extended" statistics (RIPE NCC, ARIN, APNIC,
        LACNIC, AFRINIC). This is the registered country of a block, not the
        place a router stands in.
  dbip  DB-IP "IP to Country Lite", CC BY 4.0 (https://db-ip.com). The app
        uses it only after the user agreed and shows the attribution.

IPv6 is reduced to the upper 64 bits; ranges finer than a /64 are folded
into the /64 they start in (first range wins).

Format (little endian):
  magic "GEO1", date: 10 bytes ASCII (YYYY-MM-DD), ncc:u16, pad:u16,
  n4:u32, n6:u32
  cc:       ncc * 2 bytes ASCII; country index i (1..=ncc) is cc[i-1],
            index 0 means "no country"
  v4_start: n4 * u32 (sorted), v4_idx: n4 * u8
  v6_start: n6 * u64 (sorted, upper 64 bits), v6_idx: n6 * u8
A lookup takes the last start <= address, so a range ends where the next
one starts. Private and special-use addresses are filtered by the app.
"""
import datetime
import gzip
import ipaddress
import struct
import sys

V4_END = (1 << 32) - 1
V6_END = (1 << 64) - 1
# Codes that are not a country (or name none): treated as unknown.
SKIP = {"", "ZZ", "XX", "--"}


def runs(intervals, top):
    """Sorted (start, end, cc) with overlaps clipped (first wins) and
    adjacent equal codes merged. A gap between two ranges is unrouted space
    a traceroute never meets, so it joins the range before it (halves the
    table); only space before the first range gets cc=None."""
    intervals.sort(key=lambda r: (r[0], r[1]))
    out = []
    pos = 0
    for start, end, cc in intervals:
        start = max(start, pos)
        if start > end:
            continue
        if start > pos:
            if out:
                out[-1][1] = start - 1
            else:
                out.append([pos, start - 1, None])
        if out and out[-1][2] == cc and out[-1][1] + 1 == start:
            out[-1][1] = end
        else:
            out.append([start, end, cc])
        pos = end + 1
        if pos > top:
            break
    if pos <= top and out:
        out[-1][1] = top
    # Merge gap entries that touch each other.
    merged = []
    for r in out:
        if merged and merged[-1][2] == r[2] and merged[-1][1] + 1 == r[0]:
            merged[-1][1] = r[1]
        else:
            merged.append(r)
    return merged


def read_rir(paths):
    v4, v6 = [], []
    for p in paths:
        with open(p, encoding="ascii", errors="replace") as f:
            for line in f:
                if line.startswith("#") or "|" not in line:
                    continue
                parts = line.strip().split("|")
                if len(parts) < 7 or parts[1] == "*":
                    continue
                cc, kind, start, value, status = parts[1].upper(), parts[2], parts[3], parts[4], parts[6]
                if status not in ("allocated", "assigned") or cc in SKIP:
                    continue
                try:
                    if kind == "ipv4":
                        s = int(ipaddress.IPv4Address(start))
                        v4.append((s, min(s + int(value) - 1, V4_END), cc))
                    elif kind == "ipv6":
                        net = ipaddress.IPv6Network(f"{start}/{value}", strict=False)
                        v6.append((int(net.network_address) >> 64, int(net.broadcast_address) >> 64, cc))
                except ValueError:
                    continue
    return v4, v6


def read_dbip(path):
    v4, v6 = [], []
    opener = gzip.open if path.endswith(".gz") else open
    with opener(path, "rt", encoding="ascii", errors="replace") as f:
        for line in f:
            parts = line.strip().split(",")
            if len(parts) < 3:
                continue
            cc = parts[2].strip('"').upper()
            if cc in SKIP:
                continue
            try:
                a = ipaddress.ip_address(parts[0])
                b = ipaddress.ip_address(parts[1])
            except ValueError:
                continue
            if a.version == 4:
                v4.append((int(a), int(b), cc))
            else:
                v6.append((int(a) >> 64, int(b) >> 64, cc))
    return v4, v6


def main():
    mode, dst, srcs = sys.argv[1], sys.argv[2], sys.argv[3:]
    v4, v6 = read_rir(srcs) if mode == "rir" else read_dbip(srcs[0])
    r4 = runs(v4, V4_END)
    r6 = runs(v6, V6_END)
    codes = sorted({r[2] for r in r4 + r6 if r[2]})
    if len(codes) > 255:
        sys.exit("too many country codes")
    index = {c: i + 1 for i, c in enumerate(codes)}
    date = datetime.date.today().isoformat().encode("ascii")
    out = bytearray(b"GEO1") + date
    out += struct.pack("<HHII", len(codes), 0, len(r4), len(r6))
    for c in codes:
        out += c.encode("ascii")[:2].ljust(2, b"?")
    out += b"".join(struct.pack("<I", r[0]) for r in r4)
    out += bytes(index.get(r[2], 0) for r in r4)
    out += b"".join(struct.pack("<Q", r[0]) for r in r6)
    out += bytes(index.get(r[2], 0) for r in r6)
    with open(dst, "wb") as f:
        f.write(out)
    print(f"{mode}: {len(codes)} countries, {len(r4)} IPv4 runs, {len(r6)} IPv6 runs, {len(out)} bytes")


if __name__ == "__main__":
    main()
