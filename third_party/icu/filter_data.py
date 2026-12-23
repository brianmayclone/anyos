"""Reduces the packaged data of ICU: icufilter.py IN OUT"""
import collections, struct, sys
LANG = set("""root en de fr es it pt nl sv da nb no nn fi is pl cs sk sl hr sr sh bs hu ro bg el tr ru uk be lt lv et ga cy ca eu gl
ja ko zh yue ar he iw fa hi bn ta te th vi id in ms""".split())
CNV = ("ibm-943_", "ibm-942_", "ibm-5348", "gb18030", "gb2312", "ibm-1386", "windows-936", "ibm-1363", "windows-949", "ibm-949", "ibm-970", "euc-jp", "ibm-954", "ibm-33722", "jisx", "ibm-1373",
       "windows-950", "ibm-950", "ibm-1375", "big5", "euc-tw", "ibm-964", "windows-874", "ibm-874", "ibm-9066", "iso-8859", "ibm-912", "ibm-913", "ibm-914", "ibm-915", "ibm-920", "ibm-921", "ibm-923", "ibm-1089",
       "ibm-9005", "ibm-5012", "ibm-9067", "ibm-878", "ibm-1168", "ibm-5346", "ibm-5347", "ibm-5349", "ibm-5350", "ibm-9447", "ibm-9448", "ibm-9449", "ibm-5354", "ibm-437", "ibm-850", "ibm-852", "ibm-858",
       "ibm-866", "macos", "ibm-1276", "ibm-37_", "ibm-1047", "euc-", "iso-ir", "ksc", "lmb", "iso-2022", "noop")
data = open(sys.argv[1], "rb").read()
start = struct.unpack_from("<H", data)[0]
count = struct.unpack_from("<I", data, start)[0]
toc = [struct.unpack_from("<II", data, start + 4 + 8 * i) for i in range(count)]
items = []
for i, (name, at) in enumerate(toc):
    a = start + name
    end = toc[i + 1][1] if i + 1 < count else len(data) - start
    items.append((data[a:data.index(0, a)].decode(), data[start + at:start + end]))
def wanted(name):
    path = name.split("/", 1)[1]; base = path.rsplit("/", 1)[-1]; stem, _, kind = base.rpartition(".")
    if kind == "cnv": return base.startswith(CNV)
    if kind != "res" or stem == "res_index": return True
    first = stem.split("_")[0]
    # Names of languages are short and in lower case. The rest is not about one language.
    if not (first.islower() and 2 <= len(first) <= 3): return True
    return first in LANG
kept = [(n, b) for n, b in items if wanted(n)]
names = b"".join(n.encode() + b"\0" for n, _ in kept)
head = 4 + 8 * len(kept)
place = head + len(names); pad = -(place) % 16
body, table, at = [], [], head
place += pad
for n, b in kept:
    table.append((at, place)); at += len(n) + 1
    b += b"\0" * (-len(b) % 16); body.append(b); place += len(b)
out = data[:start] + struct.pack("<I", len(kept)) + b"".join(struct.pack("<II", *t) for t in table) + names + b"\0" * pad + b"".join(body)
open(sys.argv[2], "wb").write(out)
size = collections.Counter()
for n, b in kept: p = n.split("/"); size[p[1] if len(p) > 2 else n.rsplit(".", 1)[-1]] += len(b)
print(len(items), "->", len(kept), "items,", len(data), "->", len(out), "bytes", size.most_common())
print("dropped cnv:", " ".join(n.split("/")[1] for n, b in items if n.endswith("cnv") and not wanted(n))[:1500])
print("odd kept:", " ".join(n.split("/", 1)[1] for n, b in kept if n.endswith(".res") and "/" not in n.split("/", 1)[1] and n.split("/")[1].split("_")[0].split(".")[0] not in LANG))
