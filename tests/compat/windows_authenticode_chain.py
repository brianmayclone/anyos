#!/usr/bin/env python3
"""Which certificate chains WXE accepts below a pinned root of another vendor.

The chains are made here with openssl. The test builds a private copy of the
check in which the made root takes the place of the first pinned one.
"""
import ctypes as c
from datetime import datetime, timedelta, timezone
from hashlib import sha256
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from windows_authenticode import BAD_CHAIN, REPO, UNTRUSTED, Bytes, build

HARNESS = """
#include "authenticode.c"
uint32_t try_chain(Bytes leaf, Bytes bag, Bytes file, uint32_t date, unsigned *count) {
    AuthStore store = {0};
    Certificate chain[AUTH_CHAIN];
    *count = 0;
    return vendor_chain(leaf, (Bags){bag, file}, &store, (AuthTime){date, 120000}, 0, chain, count);
}
"""
CA = "basicConstraints=critical,CA:TRUE{}\nkeyUsage=critical,keyCertSign,cRLSign\n"
LEAF = "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=codeSigning\n"


def main():
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)

        def openssl(*args):
            subprocess.run(["openssl", *map(str, args)], check=True, capture_output=True)

        def make(name, parent, extensions):
            (tmp / "ext").write_text(extensions)
            openssl("req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj", f"/CN={name}",
                    "-keyout", tmp / f"{name}.key", "-out", tmp / "csr")
            signer = ["-CA", tmp / f"{parent}.pem", "-CAkey", tmp / f"{parent}.key"] if parent else \
                     ["-signkey", tmp / f"{name}.key"]
            openssl("x509", "-req", "-in", tmp / "csr", "-sha384", "-days", 30, "-set_serial", len(certs) + 1,
                    "-extfile", tmp / "ext", "-out", tmp / f"{name}.pem", *signer)
            openssl("x509", "-in", tmp / f"{name}.pem", "-outform", "DER", "-out", tmp / f"{name}.der")
            certs[name] = (tmp / f"{name}.der").read_bytes()

        certs = {}
        for name, parent, extensions in [
            ("root", None, CA.format("")), ("other", None, CA.format("")),
            ("upper", "root", CA.format("")), ("one", "root", CA.format(",pathlen:1")),
            ("zero", "root", CA.format(",pathlen:0")), ("strange", "other", CA.format("")),
            ("plain", "root", LEAF),
            ("under_upper", "upper", CA.format(",pathlen:0")), ("under_one", "one", CA.format(",pathlen:0")),
            ("under_zero", "zero", CA.format("")), ("under_strange", "strange", CA.format("")),
            ("under_plain", "plain", CA.format("")), ("third", "under_upper", CA.format("")),
            *((f"by_{ca}", ca, LEAF) for ca in ("upper", "zero", "under_upper", "under_one", "under_zero",
                                                "under_strange", "under_plain", "third")),
        ]:
            make(name, parent, extensions)

        shutil.copytree(REPO / "libs/libwxecore/win32", tmp / "win32")
        header = tmp / "win32/authenticode_vendor.h"
        pin = ", ".join(f"0x{b:02x}" for b in sha256(certs["root"]).digest())
        text, changed = re.subn(r"(vendor_roots\[\]\[32\] = \{\s*//[^\n]*\n\s*)\{[^}]*\}", rf"\1{{{pin}}}", header.read_text(), count=1)
        assert changed == 1
        header.write_text(text)
        (tmp / "win32/harness.c").write_text(HARNESS)
        check = build(tmp, tmp / "win32/harness.c").library.try_chain
        check.argtypes = [Bytes, Bytes, Bytes, c.c_uint32, c.POINTER(c.c_uint)]
        check.restype = c.c_uint32
        today = datetime.now(timezone.utc) + timedelta(days=1)

        def expect(label, status, count, leaf, bag, file=(), date=today):
            def joined(names):
                data = b"".join(certs[n] for n in names)
                return Bytes(data, len(data))
            found = c.c_uint()
            got = check(joined([leaf]), joined(bag), joined(file), int(date.strftime("%Y%m%d")), c.byref(found))
            if (got, found.value) != (status, count):
                raise RuntimeError(f"{label}: {got:#x} with {found.value} certificates")

        expect("one authority", 0, 3, "by_upper", ["by_upper", "upper", "root"])
        expect("one authority that allows none below", 0, 3, "by_zero", ["zero", "root"])
        expect("two authorities", 0, 4, "by_under_upper", ["by_under_upper", "upper", "root", "under_upper"])
        expect("path length one", 0, 4, "by_under_one", ["under_one", "one", "root"])
        expect("root in the file", 0, 4, "by_under_one", ["under_one", "one"], ["root"])
        expect("authority only in the file", UNTRUSTED, 0, "by_under_one", ["under_one"], ["one", "root"])
        expect("path length zero", UNTRUSTED, 0, "by_under_zero", ["under_zero", "zero", "root"])
        expect("no authority", UNTRUSTED, 0, "by_under_plain", ["under_plain", "plain", "root"])
        expect("three authorities", UNTRUSTED, 0, "by_third", ["third", "under_upper", "upper", "root"])
        expect("another root", UNTRUSTED, 0, "by_under_strange", ["under_strange", "strange", "other", "root"])
        expect("no root", UNTRUSTED, 0, "by_under_upper", ["under_upper", "upper"])
        expect("missing authority", UNTRUSTED, 0, "by_under_upper", ["under_upper", "root"])
        expect("nothing", BAD_CHAIN, 0, "by_under_upper", ["root"])
        expect("expired", BAD_CHAIN, 0, "by_under_upper", ["under_upper", "upper", "root"], date=today + timedelta(days=60))
    print("windows_authenticode_chain: 14 chains judged correctly")


if __name__ == "__main__":
    main()
