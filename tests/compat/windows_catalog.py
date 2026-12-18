#!/usr/bin/env python3
"""Exercise WXE catalog verification using separately supplied local Office media."""
import argparse
import ctypes as c
from datetime import datetime, timezone
from hashlib import sha256
from pathlib import Path
import tempfile

import windows_authenticode as auth
from windows_office import CATALOG_CRLS, trust_crls, verify


def check_catalog(fn, path, anchors, lists, expected=0):
    data = path.read_bytes()
    now = datetime.now(timezone.utc)

    def check(content, expected, roots=anchors, crls=lists):
        cursor = 0

        @auth.READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(content) - cursor:
                return 0
            c.memmove(target, content[cursor:cursor + count], count)
            cursor += count
            return 1

        store = auth.Store()
        store.date = int(now.strftime("%Y%m%d"))
        store.clock = int(now.strftime("%H%M%S"))
        store.root, store.root2011 = [auth.Bytes(x, len(x)) for x in roots]
        (store.root_crl, store.signing_crl, store.timestamp_crl,
         store.root2011_crl, store.signing2011_crl) = [auth.Bytes(x, len(x)) for x in crls]
        result = fn(None, read, len(content), c.byref(store))
        if expected is not None and result != expected:
            raise RuntimeError(f"{path.name} got {result:#x}, expected {expected:#x}")
        return result

    result = check(data, expected)
    print(path.name, hex(result))
    if result:
        return
    check(data[:-1], auth.BAD_MESSAGE)
    check(data + b'\0', auth.BAD_MESSAGE)
    pos = data.index(bytes.fromhex("060a2b0601040182370c0101")) + 14
    check(data[:pos] + bytes([data[pos] ^ 1]) + data[pos + 1:], auth.BAD_DIGEST)
    check(data, auth.UNTRUSTED, roots=[anchors[0], anchors[0]])
    for i in (0, 2, 3, 4):
        check(data, auth.OFFLINE, crls=lists[:i] + [b""] + lists[i+1:])
    check(data, auth.BAD_CHAIN, roots=[anchors[0], b""])
    for i in (0, 2, 3, 4):
        altered = lists[i][:-1] + bytes([lists[i][-1] ^ 1])
        check(data, auth.OFFLINE, crls=lists[:i] + [altered] + lists[i+1:])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("retail-root", "trust-root", "catalog-root", "trust-crls"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    verify(args.trust_root, "msroot2010")
    verify(args.catalog_root, "msroot2011")
    roots = [args.trust_root.read_bytes(), args.catalog_root.read_bytes()]
    crls = [x for _, x in trust_crls(args.trust_crls)]
    crls.extend(x for _, x in trust_crls(args.trust_crls, CATALOG_CRLS))
    with tempfile.TemporaryDirectory() as folder:
        fn = auth.build(folder)
        for line in Path(__file__).with_name("office_x64.sha256").read_text().splitlines():
            if line.endswith(".cat"):
                digest, relative = line.split()
                path = args.retail_root / relative
                if sha256(path.read_bytes()).hexdigest() != digest:
                    raise RuntimeError(f"unverified catalog {path.name}")
                # This pinned neutral catalog has a mismatched supplemental
                # timestamp certificate. Keep it as a rejection vector.
                expected = auth.BAD_TIMESTAMP if path.name == "stream.x64.x-none.dat.cat" else 0
                check_catalog(fn, path, roots, crls, expected)


if __name__ == "__main__":
    main()
