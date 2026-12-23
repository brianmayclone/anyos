#!/usr/bin/env python3
"""Write compile-only class files for the Android framework DEX files.

The public SDK omits the internal interfaces used by AXE. Signatures come
straight from the pinned system image. Every method body only throws.
"""
import struct
import sys
from multiprocessing import Pool
from zipfile import ZIP_STORED, ZipFile


class Dex:
    def __init__(self, data):
        self.d = data
        h = struct.unpack_from("<14I", data, 56)
        self.s, self.t, self.p, self.f, self.m, self.c = h[1], h[3], h[5], h[7], h[9], h[11]
        self.nclasses = h[10]
        self.cache = {}

    def u32(self, o): return struct.unpack_from("<I", self.d, o)[0]
    def u16(self, o): return struct.unpack_from("<H", self.d, o)[0]

    def leb(self, o):
        r = s = 0
        while True:
            b = self.d[o]; o += 1
            r |= (b & 127) << s; s += 7
            if b < 128: return r, o

    def string(self, i):  # Modified UTF-8, as class files expect.
        r = self.cache.get(i)
        if r is None:
            _, o = self.leb(self.u32(self.s + 4 * i))
            r = self.cache[i] = self.d[o:self.d.index(0, o)]
        return r

    def type(self, i): return self.string(self.u32(self.t + 4 * i))

    def types(self, o):
        return [self.type(self.u16(o + 4 + 2 * i)) for i in range(self.u32(o))] if o else []

    def proto(self, i):
        _, r, a = struct.unpack_from("<3I", self.d, self.p + 12 * i)
        return b"(" + b"".join(self.types(a)) + b")" + self.type(r)

    def value(self, o):
        head = self.d[o]; o += 1
        kind, n = head & 31, (head >> 5) + 1
        if kind == 31: return ("Z", head >> 5), o
        if kind == 30: return None, o
        if kind == 28:
            size, o = self.leb(o); out = []
            for _ in range(size):
                v, o = self.value(o); out.append(v)
            return ("[", out), o
        if kind == 29:
            _, _, o = self.annotation(o); return None, o
        raw = self.d[o:o + n]; o += n
        if kind in (0, 2, 4, 6): return ({0: "B", 2: "S", 4: "I", 6: "J"}[kind], int.from_bytes(raw, "little", signed=True)), o
        if kind == 3: return ("C", int.from_bytes(raw, "little")), o
        if kind == 16: return ("F", raw.rjust(4, b"\0")), o
        if kind == 17: return ("D", raw.rjust(8, b"\0")), o
        return ({23: "s", 24: "t"}.get(kind, "?"), int.from_bytes(raw, "little")), o

    def annotation(self, o):
        t, o = self.leb(o); n, o = self.leb(o); items = {}
        for _ in range(n):
            k, o = self.leb(o)
            v, o = self.value(o)
            items[self.string(k)] = v
        return self.type(t), items, o

    def annotations(self, o):
        out = {}
        for i in range(self.u32(o) if o else 0):
            t, items, _ = self.annotation(self.u32(o + 4 + 4 * i) + 1)
            out[t] = items
        return out


class Pool_:
    def __init__(self): self.b = bytearray(); self.n = 1; self.k = {}
    def add(self, tag, raw, wide=False):
        key = (tag, raw)
        if key not in self.k:
            self.k[key] = self.n; self.b += bytes([tag]) + raw; self.n += 2 if wide else 1
        return self.k[key]
    def utf(self, s): return self.add(1, struct.pack(">H", len(s)) + s)
    def cls(self, desc): return self.add(7, struct.pack(">H", self.utf(name(desc))))


def name(desc): return desc[1:-1] if desc[:1] == b"L" else desc
def attr(p, n, body): return struct.pack(">HI", p.utf(n), len(body)) + body


def signature(p, dex, notes):
    v = notes.get(b"Ldalvik/annotation/Signature;")
    if not v: return []
    return [attr(p, b"Signature", struct.pack(">H", p.utf(b"".join(dex.string(x[1]) for x in v[b"value"][1]))))]


def emit(dex, i):
    ci, acc, sup, ifs, _, ann, data, static = struct.unpack_from("<8I", dex.d, dex.c + 32 * i)
    me = dex.type(ci); p = Pool_(); fields = []; methods = []; notes = {}; fa = {}; ma = {}
    if ann:
        c, nf, nm, _ = struct.unpack_from("<4I", dex.d, ann)
        notes = dex.annotations(c); o = ann + 16
        for k in range(nf): fa[dex.u32(o)] = dex.u32(o + 4); o += 8
        for k in range(nm): ma[dex.u32(o)] = dex.u32(o + 4); o += 8
    values = []
    if static:
        n, o = dex.leb(static)
        for _ in range(n):
            v, o = dex.value(o); values.append(v)
    if data:
        o = data; counts = []
        for _ in range(4):
            n, o = dex.leb(o); counts.append(n)
        for part in (0, 1):
            idx = 0
            for k in range(counts[part]):
                d, o = dex.leb(o); a, o = dex.leb(o); idx += d
                _, t, n = struct.unpack_from("<HHI", dex.d, dex.f + 8 * idx)
                desc = dex.type(t); at = signature(p, dex, dex.annotations(fa.get(idx, 0)))
                if part == 0 and a & 16 and k < len(values) and values[k]:
                    kind, v = values[k]; c = 0
                    if desc in b"ZBCSI" and kind in "ZBCSI": c = p.add(3, struct.pack(">i", v))
                    elif desc == b"J" and kind in "BSIJ": c = p.add(5, struct.pack(">q", v), True)
                    elif desc == b"F" and kind == "F": c = p.add(4, v[::-1])
                    elif desc == b"D" and kind == "D": c = p.add(6, v[::-1], True)
                    elif kind == "s" and desc == b"Ljava/lang/String;":
                        c = p.add(8, struct.pack(">H", p.utf(dex.string(v))))
                    if c: at.append(attr(p, b"ConstantValue", struct.pack(">H", c)))
                fields.append(struct.pack(">4H", a & 0x50df, p.utf(dex.string(n)), p.utf(desc), len(at)) + b"".join(at))
        for part in (2, 3):
            idx = 0
            for k in range(counts[part]):
                d, o = dex.leb(o); a, o = dex.leb(o); _, o = dex.leb(o); idx += d
                _, pr, n = struct.unpack_from("<HHI", dex.d, dex.m + 8 * idx)
                nm = dex.string(n)
                if nm == b"<clinit>": continue
                desc = dex.proto(pr); mn = dex.annotations(ma.get(idx, 0)); at = signature(p, dex, mn)
                if not a & 0x500:
                    size = 1; q = 1
                    while desc[q:q + 1] != b")":
                        size += 2 if desc[q:q + 1] in b"JD" else 1
                        while desc[q:q + 1] == b"[": q += 1
                        q = desc.index(b";", q) + 1 if desc[q:q + 1] == b"L" else q + 1
                    at.append(attr(p, b"Code", struct.pack(">HHI", 1, size, 2) + b"\x01\xbf" + b"\0" * 4))
                t = mn.get(b"Ldalvik/annotation/Throws;")
                if t: at.append(attr(p, b"Exceptions", struct.pack(">H", len(t[b"value"][1])) + b"".join(
                    struct.pack(">H", p.cls(dex.type(x[1]))) for x in t[b"value"][1])))
                methods.append(struct.pack(">4H", a & 0x1dff, p.utf(nm), p.utf(desc), len(at)) + b"".join(at))
    at = signature(p, dex, notes); inner = []
    def nested(desc, flags, simple):
        outer = desc[:desc.rindex(b"$")] + b";"
        return struct.pack(">4H", p.cls(desc), p.cls(outer), p.utf(simple), flags)
    v = notes.get(b"Ldalvik/annotation/InnerClass;")
    if v and v.get(b"name") and b"$" in me:
        simple = dex.string(v[b"name"][1])
        if me.endswith(b"$" + simple + b";"): inner.append(nested(me, v[b"accessFlags"][1] & 0x761f, simple))
    v = notes.get(b"Ldalvik/annotation/MemberClasses;")
    for x in v[b"value"][1] if v else []:
        t = dex.type(x[1]); flags, simple = dex.inner.get(t, (9, None))
        if simple and t.endswith(b"$" + simple + b";"): inner.append(nested(t, flags & 0x761f, simple))
    if inner: at.append(attr(p, b"InnerClasses", struct.pack(">H", len(inner)) + b"".join(inner)))
    ifaces = [p.cls(t) for t in dex.types(ifs)]
    body = struct.pack(">3H", acc & 0x7611 | (0 if acc & 0x200 else 0x20), p.cls(me),
                       p.cls(dex.type(sup)) if sup != 0xffffffff else 0)
    body += struct.pack(">H", len(ifaces)) + b"".join(struct.pack(">H", x) for x in ifaces)
    for group in (fields, methods, at): body += struct.pack(">H", len(group)) + b"".join(group)
    return name(me).decode() + ".class", struct.pack(">IHHH", 0xcafebabe, 0, 52, p.n) + bytes(p.b) + body


def convert(job):
    path, member = job
    dex = Dex(ZipFile(path).read(member)); dex.inner = {}
    for i in range(dex.nclasses):
        ann = dex.u32(dex.c + 32 * i + 20)
        v = dex.annotations(dex.u32(ann)).get(b"Ldalvik/annotation/InnerClass;") if ann else None
        if v and v.get(b"name"):
            dex.inner[dex.type(dex.u32(dex.c + 32 * i))] = (v[b"accessFlags"][1], dex.string(v[b"name"][1]))
    return [emit(dex, i) for i in range(dex.nclasses)]


def main():
    out, jars = sys.argv[1], sys.argv[2:]
    jobs = [(j, n) for j in jars for n in ZipFile(j).namelist() if n.startswith("classes") and n.endswith(".dex")]
    seen = set()
    with Pool() as pool, ZipFile(out, "w", ZIP_STORED) as z:
        for group in pool.imap(convert, jobs):
            for n, data in group:
                if n not in seen: seen.add(n); z.writestr(n, data)
    print(len(seen), "classes")


if __name__ == "__main__":
    main()
