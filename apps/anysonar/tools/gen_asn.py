#!/usr/bin/env python3
"""Build resources/asn.bin (IP range -> autonomous system) for anySonar.

Usage: gen_asn.py ip2asn-combined.tsv.gz resources/asn.bin

Source: iptoasn.com "ip2asn-combined" (https://iptoasn.com), released under
the Open Data Commons Public Domain Dedication and License (PDDL 1.0). It can
be downloaded without an account; anySonar only uses sources of that kind.

Keys are the smallest globally routed prefixes: IPv4 /24 and IPv6 /48; finer
ranges are folded into the prefix they start in (first range wins). "Not routed" space is kept as its
own entry: router addresses on exchange LANs often sit there and must not be
credited to the neighbouring network.

Format (little endian):
  magic "ASN1", date: 10 bytes ASCII, nas:u32, n4:u32, n6:u32
  systems:  nas * (asn:u32, name_off:u32), sorted by asn
  v4_start: n4 * u24 (address >> 8, sorted), v4_idx: n4 * u24 (index into
            systems, 0xFFFFFF = not routed)
  v6_start: n6 * u48 (address >> 80, sorted), v6_idx: n6 * u24
  names:    blob of [len:u8, UTF-8 bytes] at name_off
"""
import datetime
import gzip
import ipaddress
import re
import struct
import sys

NONE = 0xFFFFFF
V4_END = (1 << 24) - 1  # /24 keys
V6_END = (1 << 48) - 1  # /48 keys

SUFFIX = re.compile(
    r"[ ,]+(co\.?,? ?ltd\.?|corporation|corp\.?|incorporated|inc\.?|limited|ltd\.?|llc|l\.l\.c\.|plc|"
    r"gmbh( & co\.? ?kg)?|ag|s\.?a\.?|s\.?p\.?a\.?|b\.?v\.?|pty|pte|oy|ab|a/s|as|kg|sarl|s\.?r\.?l\.?)\.?$",
    re.I,
)


def short(desc: str) -> str:
    """'CLOUDFLARENET - Cloudflare, Inc.' -> 'Cloudflare'."""
    desc = " ".join(desc.split())
    if " - " in desc:
        handle, org = desc.split(" - ", 1)
        name = org if len(org) >= 3 else handle
    else:
        name = desc
    name = re.sub(r",\s*[A-Z]{2}$", "", name)  # trailing ", DE"
    for _ in range(3):
        new = SUFFIX.sub("", name).strip(" ,.-")
        if new == name or len(new) < 3:
            break
        name = new
    return name.encode("utf-8")[:32].decode("utf-8", "ignore").strip()


def runs(rows, top):
    """(start, end, key) sorted, overlaps clipped (first wins), adjacent equal
    keys merged, gaps filled with None."""
    rows.sort(key=lambda r: (r[0], r[1]))
    out, pos = [], 0
    for s, e, k in rows:
        s = max(s, pos)
        if s > e:
            continue
        if s > pos:
            out.append([pos, s - 1, None])
        if out and out[-1][2] == k and out[-1][1] + 1 == s:
            out[-1][1] = e
        else:
            out.append([s, e, k])
        pos = e + 1
        if pos > top:
            break
    if pos <= top:
        out.append([pos, top, None])
    merged = []
    for r in out:
        if merged and merged[-1][2] == r[2]:
            merged[-1][1] = r[1]
        else:
            merged.append(r)
    return merged


def main(src, dst):
    v4, v6, names = [], [], {}
    with gzip.open(src, "rt", encoding="utf-8", errors="replace") as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            if len(p) < 5:
                continue
            try:
                a, b, asn = ipaddress.ip_address(p[0]), ipaddress.ip_address(p[1]), int(p[2])
            except ValueError:
                continue
            key = asn if asn != 0 else None
            if key is not None and key not in names:
                names[key] = short(p[4]) or f"AS{asn}"
            if a.version == 4:
                v4.append((int(a) >> 8, int(b) >> 8, key))
            else:
                v6.append((int(a) >> 80, int(b) >> 80, key))
    r4, r6 = runs(v4, V4_END), runs(v6, V6_END)
    asns = sorted(names)
    index = {a: i for i, a in enumerate(asns)}
    blob, offs, seen = bytearray(), [], {}
    for a in asns:
        b = names[a].encode("utf-8")[:255]
        if b not in seen:
            seen[b] = len(blob)
            blob += bytes([len(b)]) + b
        offs.append(seen[b])
    idx = lambda k: NONE if k is None else index[k]
    out = bytearray(b"ASN1") + datetime.date.today().isoformat().encode()
    out += struct.pack("<III", len(asns), len(r4), len(r6))
    out += b"".join(struct.pack("<II", a, o) for a, o in zip(asns, offs))
    out += b"".join(r[0].to_bytes(3, "little") for r in r4)
    out += b"".join(idx(r[2]).to_bytes(3, "little") for r in r4)
    out += b"".join(r[0].to_bytes(6, "little") for r in r6)
    out += b"".join(idx(r[2]).to_bytes(3, "little") for r in r6)
    out += blob
    with open(dst, "wb") as f:
        f.write(out)
    print(f"{len(asns)} systems ({len(blob)} name bytes), {len(r4)} IPv4 runs, {len(r6)} IPv6 runs, {len(out)} bytes")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
