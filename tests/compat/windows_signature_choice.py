#!/usr/bin/env python3
"""What WINTRUST_SIGNATURE_SETTINGS may change in the check of a signature.

--trust DIR holds the public Microsoft roots and revocation lists by the names
below. MICROSOFT are original files of Microsoft with a time token, VENDOR ones
of another vendor below a pinned root, IMAGE is any PE file without a signature.
Files are only changed in memory. The host build runs the production code.
"""
import argparse
import ctypes as c
from datetime import datetime, timezone
from pathlib import Path
import tempfile

from foreign_signature import sign
from windows_authenticode import (BAD_CHAIN, BAD_DIGEST, BAD_MESSAGE, BAD_TIMESTAMP, READ, UNTRUSTED, Bytes, Choice,
                                  Store, build)

NO_SIGNATURE = 0x800B0100
TOKEN = bytes.fromhex("060a2b060104018237030301")  # RFC 3161 token
COUNTER = bytes.fromhex("06092a864886f70d010906")  # PKCS#9 countersignature
DIGEST = bytes.fromhex("06092a864886f70d010904")  # PKCS#9 message digest
NESTED = bytes.fromhex("060a2b060104018237020401")
TODAY = int(datetime.now(timezone.utc).strftime("%Y%m%d"))
# No settings, only the count, the first one
SETTINGS = (None, (0, 0), (0, 1))


class Checker:
    def __init__(self, auth, trust):
        self.auth = auth
        self.trust = {p.name: p.read_bytes() for p in trust.iterdir()} if trust else {}
        self.checks = 0

    def held(self, name, foreign):
        data = self.trust.get(name, b"")
        if foreign and data and name.endswith(".crt"):
            data = data[:-1] + bytes([data[-1] ^ 1])
        return Bytes(data, len(data))

    def run(self, data, setting, *, legacy=0, date=TODAY, foreign=False):
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, bytes(data[cursor:cursor + count]), count)
            cursor += count
            return 1

        get = lambda name: self.held(name, foreign)
        choice = Choice(*setting, 77, 77) if setting else None
        store = Store(root=get("msroot2010.crt"), date=date, clock=120000, root_crl=get("root.crl"),
                      signing_crl=get("codesign.crl"), timestamp_crl=get("timestamp.crl"), timestamp2010_crl=get("timestamp2010.crl"),
                      root2011=get("msroot2011.crt"), root2011_crl=get("root2011.crl"),
                      signing2011_crl=get("codesign2011.crl"), legacy=legacy,
                      signing2024_crl=(Bytes * 2)(get("codesign2024.crl"), get("wincodesign2024.crl")),
                      choice=c.cast(c.pointer(choice), c.c_void_p) if choice else None)
        self.checks += 1
        return self.auth(None, read, len(data), c.byref(store)), choice

    def expect(self, label, expected, *args, **options):
        status, choice = self.run(*args, **options)
        if status not in expected:
            raise RuntimeError(f"{label}: {status:#x}, expected {', '.join(map(hex, expected))}")
        return choice


def changed(data, pattern):
    """All attributes of this kind get an identifier that nobody knows."""
    if pattern not in data:
        return None
    return data.replace(pattern, pattern[:-1] + bytes([pattern[-1] ^ 0x40]))


def check(checker, path, legacy):
    original = path.read_bytes()
    name = path.name
    further = 0
    for setting in SETTINGS:
        for old in legacy:
            choice = checker.expect(f"{name} {setting} valid", (0,), original, setting, legacy=old)
            if choice:
                further = choice.others
                if choice.checked:
                    raise RuntimeError(f"{name}: the first signature is good, but {choice.checked} was used")
    settings = SETTINGS + tuple((i + 1, 1) for i in range(further))
    for i in range(further):
        choice = checker.expect(f"{name} signature {i + 1}", (0,), original, (i + 1, 1), legacy=legacy[0])
        if choice.checked != i + 1:
            raise RuntimeError(f"{name}: signature {choice.checked} instead of {i + 1}")
    for behind in (further + 1, further + 2, 0x7fffffff, 0xffffffff):
        for old in legacy:
            checker.expect(f"{name} signature {behind}", (NO_SIGNATURE,), original, (behind, 1), legacy=old)
    if further:
        # A damaged further signature changes nothing for the first one.
        content = bytearray(original)
        content[original.index(DIGEST, original.index(NESTED)) + len(DIGEST) + 8] ^= 1
        for setting in SETTINGS:
            checker.expect(f"{name} {setting} second damaged", (0,), content, setting, legacy=0)
        checker.expect(f"{name} the damaged one", (BAD_DIGEST, BAD_MESSAGE, BAD_CHAIN), content, (1, 1), legacy=0)
    content = bytearray(original)
    content[0x400] ^= 1
    if original[:4] == b"MSCF":
        content[0x400] ^= 1
        content[int.from_bytes(original[8:12], "little") - 1] ^= 1
    late = 20340101  # The roots are valid until 2035 or longer
    for setting in settings:
        for old in legacy:
            label = f"{name} {setting} legacy {old}"
            checker.expect(label + " changed file", (BAD_DIGEST,), content, setting, legacy=old)
            for pattern in (TOKEN, COUNTER):
                bare = changed(original, pattern)
                if bare:
                    # Without its time, a signature counts from today, and the
                    # signer's certificate has ended by then.
                    checker.expect(label + " expired, no time", (BAD_TIMESTAMP, BAD_CHAIN, UNTRUSTED), bare, setting,
                                   legacy=old, date=late)
            checker.expect(label + " time in the future", (BAD_TIMESTAMP,), original, setting, legacy=old,
                           date=20200101)
            if checker.trust and not old:
                checker.expect(label + " foreign root", (UNTRUSTED,), original, setting, legacy=old, foreign=True)
    if legacy == (1,):
        # The reason is really the end of the certificate: the same file
        # without its time is good on a day before.
        bare = changed(original, TOKEN) or changed(original, COUNTER)
        days = [year * 10000 + month * 100 + 15 for year in range(2018, TODAY // 10000 + 1) for month in range(1, 13)]
        good = [day for day in days if not checker.run(bare, None, legacy=1, date=day)[0]]
        if not good:
            raise RuntimeError(f"{name}: never valid without its time")
        print(f"{name}: valid without a time from {good[0]} to {good[-1]}, refused in 2034")
    print(f"{name}: {further} further signatures, all rejection checks passed")


def check_foreign(checker, path):
    image = path.read_bytes()
    for expired, wanted in ((False, UNTRUSTED), (True, BAD_CHAIN)):
        signed, _ = sign(image, expired)
        content = bytearray(signed)
        content[0x400] ^= 1
        for setting in SETTINGS:
            checker.expect(f"foreign root, expired {expired}, {setting}", (wanted,), signed, setting, legacy=1)
            checker.expect("foreign and changed", (BAD_DIGEST,), content, setting, legacy=1)
            # Callers that ask for revocation lists cannot get one here.
            status, _ = checker.run(signed, setting, legacy=0)
            if not status:
                raise RuntimeError("foreign root accepted")
    print("own signature below a foreign root: refused, also expired and changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trust", type=Path)
    parser.add_argument("--microsoft", type=Path, nargs="+", default=[])
    parser.add_argument("--vendor", type=Path, nargs="+", default=[])
    parser.add_argument("--image", type=Path)
    args = parser.parse_args()
    if args.microsoft and not args.trust:
        parser.error("--microsoft requires --trust")
    with tempfile.TemporaryDirectory() as folder:
        checker = Checker(build(folder), args.trust)
        for path in args.microsoft:
            check(checker, path, (0, 1))
        for path in args.vendor:
            check(checker, path, (1,))
        if args.image:
            check_foreign(checker, args.image)
        print(f"{checker.checks} checks")


if __name__ == "__main__":
    main()
