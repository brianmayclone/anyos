"""Pack Orbit: package.py FOLDER makes Orbit.apk from the liborbit.so in it. It is a part of
the system and not signed."""
from pathlib import Path
from struct import pack
import sys
import xml.etree.ElementTree as ET
import zipfile

ANDROID = "http://schemas.android.com/apk/res/android"
# Android framework attribute resource IDs in the manifest subset used here.
IDS = {"label": 0x01010001, "name": 0x01010003, "hasCode": 0x0101000C,
       "exported": 0x01010010, "value": 0x01010024, "minSdkVersion": 0x0101020C,
       "versionCode": 0x0101021B, "targetSdkVersion": 0x01010270}
NONE = 0xFFFFFFFF


def chunk(kind, header, payload):
    return pack("<HHI", kind, 8 + len(header), 8 + len(header) + len(payload)) + header + payload


def manifest():
    strings = list(IDS)

    def idx(s):
        if s not in strings:
            strings.append(s)
        return strings.index(s)

    def node(kind, data):
        return chunk(kind, pack("<II", 1, NONE), data)

    def element(tag):
        attrs = []
        short = lambda key: key.removeprefix("{" + ANDROID + "}")
        # Android looks for them in the order of their numbers
        for key, value in sorted(tag.attrib.items(), key=lambda a: IDS.get(short(a[0]), NONE)):
            name = short(key)
            ns = idx(ANDROID) if name != key else NONE
            if ns != NONE and name not in IDS:
                raise ValueError(name)
            if value.isdigit():
                kind, data = 16, int(value)
            elif value in {"true", "false"}:
                kind, data = 18, NONE if value == "true" else 0
            else:
                kind, data = 3, idx(value)
            attrs.append(pack("<IIIHBBI", ns, idx(name), idx(value), 8, 0, kind, data))
        name = pack("<II", NONE, idx(tag.tag))
        start = name + pack("<6H", 20, 20, len(attrs), 0, 0, 0) + b"".join(attrs)
        return node(0x102, start) + b"".join(map(element, tag)) + node(0x103, name)

    ns = pack("<II", idx("android"), idx(ANDROID))
    xml = Path(__file__).with_name("AndroidManifest.xml").read_text()
    tree = node(0x100, ns) + element(ET.fromstring(xml)) + node(0x101, ns)
    offsets, data = bytearray(), bytearray()
    for s in strings:
        assert s.isascii() and len(s) < 128
        offsets.extend(pack("<I", len(data)))
        data.extend(bytes([len(s)] * 2) + s.encode() + b"\0")
    data.extend(bytes(-len(data) % 4))
    pool = chunk(1, pack("<5I", len(strings), 0, 256, 28 + len(offsets), 0), offsets + data)
    ids = chunk(0x180, b"", b"".join(pack("<I", n) for n in IDS.values()))
    return chunk(3, b"", pool + ids + tree)


if __name__ == "__main__":
    out = Path(sys.argv[1])
    with zipfile.ZipFile(out / "Orbit.apk", "w") as archive:
        archive.writestr(zipfile.ZipInfo("AndroidManifest.xml"), manifest())
        archive.writestr(zipfile.ZipInfo("lib/x86_64/liborbit.so"), (out / "liborbit.so").read_bytes())
