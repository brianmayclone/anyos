"""Makes a small installer package for macOS (.pkg): an archive with a table in
XML, and in it the files as a compressed cpio archive."""
import gzip
import hashlib
import plistlib
import struct
import zlib

FOLDER, FILE = 0o040000, 0o100000


def cpio(entries):
    """`entries`: path, mode with the kind, content."""
    out = b""
    for number, (path, mode, data) in enumerate([*entries, ("TRAILER!!!", 0, b"")], 1):
        name = path.encode() + b"\0"
        out += b"070707" + b"%06o" * 7 % (0, number, mode, 0, 0, 1, 0) + b"%011o%06o%011o" % (0, len(name), len(data)) + name + data
    return out


def package(target, name, program, shared, *, with_identifier=True):
    """An application `name` with its program, and files below
    `/Library/Application Support`: path, mode with the kind, content."""
    properties = {"CFBundleName": name, "CFBundleExecutable": name,
                  "CFBundleShortVersionString": "1.0", "CFBundlePackageType": "APPL"}
    if with_identifier:
        properties["CFBundleIdentifier"] = f"org.example.{name}"
    info = plistlib.dumps(properties)
    app = f"./Applications/{name}.app"
    folders = [".", "./Applications", app, f"{app}/Contents", f"{app}/Contents/MacOS", "./Library", "./Library/Application Support"]
    entries = [(path, FOLDER | 0o755, b"") for path in folders]
    entries += [(f"{app}/Contents/Info.plist", FILE | 0o644, info), (f"{app}/Contents/MacOS/{name}", FILE | 0o755, program)]
    entries += [(f"./Library/Application Support/{path}", mode, data) for path, mode, data in shared]
    about = f'<pkg-info format-version="2" identifier="org.example.{name}" version="1.0" install-location="/"/>'.encode()
    heap, table = b"\0" * 20, ""
    for number, (path, data) in enumerate((("PackageInfo", about), ("Payload", gzip.compress(cpio(entries), mtime=0))), 1):
        sha = hashlib.sha1(data).hexdigest()
        table += (f'<file id="{number}"><name>{path}</name><type>file</type><data><offset>{len(heap)}</offset><size>{len(data)}</size>'
                  f'<length>{len(data)}</length><encoding style="application/octet-stream"/><archived-checksum style="sha1">{sha}</archived-checksum>'
                  f'<extracted-checksum style="sha1">{sha}</extracted-checksum></data></file>')
        heap += data
    text = ('<?xml version="1.0" encoding="UTF-8"?><xar><toc><checksum style="sha1"><offset>0</offset><size>20</size></checksum>'
            f"{table}</toc></xar>").encode()
    packed = zlib.compress(text)
    target.write_bytes(struct.pack(">4sHHQQI", b"xar!", 28, 1, len(packed), len(text), 1) + packed + hashlib.sha1(packed).digest() + heap[20:])
