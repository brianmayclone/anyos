#!/usr/bin/env python3
"""Verify WXE's file, CMS, RFC 3161 and chain checks on pinned local media.

All changes used by rejection tests are made to private in-memory reads.
The host build runs the production parser and BearSSL verification code.
"""
import argparse
import ctypes as c
from datetime import datetime, timezone
from hashlib import sha256
from pathlib import Path
import random
import struct
import subprocess
import tempfile
from zipfile import ZipFile

from windows_office import RETAIL_FILES, trust_crls, verify

REPO = Path(__file__).resolve().parents[2]
BAD_DIGEST = 0x80096010
BAD_MESSAGE = 0x8009200D
BAD_TIMESTAMP = 0x80096005
BAD_CHAIN = 0x800B010A
UNTRUSTED = 0x800B0109
OFFLINE = 0x80092013
READ = c.CFUNCTYPE(c.c_int, c.c_void_p, c.c_void_p, c.c_uint32)


class Bytes(c.Structure):
    _fields_ = [("data", c.c_char_p), ("size", c.c_uint32)]


class Store(c.Structure):
    _fields_ = [("root", Bytes), ("date", c.c_uint32), ("clock", c.c_uint32),
                ("root_crl", Bytes), ("signing_crl", Bytes), ("timestamp_crl", Bytes),
                ("record", c.c_void_p), ("context", c.c_void_p),
                ("root2011", Bytes), ("root2011_crl", Bytes), ("signing2011_crl", Bytes),
                ("legacy", c.c_int), ("revoked", c.c_void_p), ("signing2024_crl", Bytes * 2), ("anchor", c.c_void_p), ("purposes", c.POINTER(Bytes)), ("choice", c.c_void_p),
                ("timestamp2010_crl", Bytes)]


class Choice(c.Structure):
    """Which signature counts: AuthChoice"""
    _fields_ = [("index", c.c_uint32), ("only", c.c_int), ("others", c.c_uint32), ("checked", c.c_uint32)]


def build(folder, source=None):
    bear = REPO / "third_party/bearssl"
    wx = REPO / "libs/libwxecore/win32"
    sources = [
        "hash/sha2small", "hash/sha2big", "hash/sha1", "hash/md5", "codec/dec32le", "codec/enc32le", "codec/dec64be", "codec/enc64be", "codec/ccopy", "codec/dec32be", "codec/enc32be",
        "rsa/rsa_i31_pkcs1_vrfy", "rsa/rsa_i31_pub", "rsa/rsa_pkcs1_sig_unpad",
        "int/i31_decode", "int/i31_decmod", "int/i31_encode", "int/i31_ninv31",
        "int/i31_modpow2", "int/i31_montmul", "int/i31_tmont", "int/i31_fmont",
        "int/i31_muladd", "int/i31_bitlen", "int/i31_sub", "int/i31_add",
        "int/i32_div32", "x509/x509_decoder",
    ]
    library = Path(folder) / "verify.so"
    subprocess.run(["cc", "-O2", "-fPIC", "-shared", "-I", bear / "inc", "-I", bear / "src", "-I", wx,
                    source or wx / "authenticode.c", *(bear / "src" / (s + ".c") for s in sources),
                    "-o", library], check=True)
    loaded = c.CDLL(str(library))
    auth = loaded.auth_file
    auth.library = loaded
    auth.argtypes = [c.c_void_p, READ, c.c_uint32, c.POINTER(Store)]
    auth.restype = c.c_uint32
    return auth


def timestamp_bindings(data):
    """Inspect only the pinned CABs' two ESSCertIDv2s, independently of WXE.

    This diagnostic cannot confer trust. It reports whether the signed
    identifiers agree with the token's certificate bag, including the DER
    SEQUENCE tag of the IMPLICIT time attribute certificate (TAC).
    """
    def field(pos, limit, tag):
        if pos + 2 > limit or data[pos] != tag:
            raise ValueError("unexpected DER tag")
        head, length = pos + 2, data[pos + 1]
        if length >= 128:
            n = length & 127
            if not 1 <= n <= 4 or head + n > limit:
                raise ValueError("invalid DER length")
            length = int.from_bytes(data[head:head + n], "big")
            head += n
        if head + length > limit:
            raise ValueError("truncated DER value")
        return head, head + length

    # These are test vectors checked against office_x64.sha256 before
    # looking up either OID. Do not locate fields this way in a verifier.
    def attribute(oid, start, end):
        marker = bytes.fromhex(oid)
        if data.count(marker, start, end) != 1:
            raise ValueError("expected one signed attribute")
        return field(data.index(marker, start, end) + len(marker), end, 0x31)

    offset = struct.unpack_from("<I", data, 8)[0]
    pos, end = attribute("060a2b060104018237030301", offset, len(data))
    pos, end = field(pos, end, 0x30)  # ContentInfo
    _, pos = field(pos, end, 6)
    pos, end = field(pos, end, 0xa0)
    pos, end = field(pos, end, 0x30)  # SignedData
    for tag in (2, 0x31, 0x30):
        _, pos = field(pos, end, tag)
    first, after = field(pos, end, 0xa0)
    _, second = field(first, after, 0x30)
    _, tac = field(second, after, 0x30)
    _, stop = field(tac, after, 0xa1)
    if stop != after:
        raise ValueError("unexpected timestamp certificates")
    # Match the issuer and serial from SignerInfo rather than assuming
    # either of the two X.509 certificates is the timestamp signer.
    pos, end = field(after, end, 0x31)
    pos, end = field(pos, end, 0x30)
    _, pos = field(pos, end, 2)
    sid, sid_end = field(pos, end, 0x30)
    matches = []
    for start, stop in ((first, second), (second, tac)):
        cert, limit = field(start, stop, 0x30)
        tbs, limit = field(cert, limit, 0x30)
        _, serial = field(tbs, limit, 0xa0)
        _, serial_end = field(serial, limit, 2)
        _, issuer = field(serial_end, limit, 0x30)
        _, issuer_end = field(issuer, limit, 0x30)
        if data[issuer:issuer_end] + data[serial:serial_end] == data[sid:sid_end]:
            matches.append(sha256(data[start:stop]).digest())
    pos, end = attribute("060b2a864886f70d010910022f", sid_end, end)
    pos, end = field(pos, end, 0x30)
    pos, end = field(pos, end, 0x30)
    item, pos = field(pos, end, 0x30)
    signer, finish = field(item, pos, 4)
    item, last = field(pos, end, 0x30)
    supplemental, finish2 = field(item, last, 4)
    if finish - signer != 32 or finish2 - supplemental != 32 or last != end or finish2 != last:
        raise ValueError("unexpected ESSCertIDv2 profile")
    signer_match = matches == [data[signer:finish]]
    tac_match = sha256(b"\x30" + data[tac + 1:after]).digest() == data[supplemental:finish2]
    return signer_match, tac_match, signer, supplemental, after - 1


def check_file(auth, path, root, crls, *, payload_digest=None):
    original = path.read_bytes()
    if payload_digest is not None and sha256(original).hexdigest() != payload_digest:
        raise RuntimeError(f"unverified payload cabinet {path.name}")
    now = datetime.now(timezone.utc)

    def check(label, expected, *, anchor=root, date=int(now.strftime("%Y%m%d")), flip=None, lists=crls):
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(original) - cursor:
                return 0
            c.memmove(target, original[cursor:cursor + count], count)
            if flip is not None and cursor <= flip < cursor + count:
                c.c_ubyte.from_address(target + flip - cursor).value ^= 1
            cursor += count
            return 1

        store = Store(Bytes(anchor, len(anchor)), date, int(now.strftime("%H%M%S")),
                      *(Bytes(x, len(x)) for x in lists))
        status = auth(None, read, len(original), c.byref(store))
        if expected is not None and status != expected:
            raise RuntimeError(f"{path.name} {label}: {status:#x}, expected {expected:#x}")
        return status

    if payload_digest is not None:
        status = check("payload", None)
        detail = ""
        if status in (0, BAD_TIMESTAMP):
            leaf, tac, signer_id, tac_id, tac_byte = timestamp_bindings(original)
            detail = f"  ESSCertIDv2 signer_match={leaf} tac_match={tac}"
            if not status:
                # RFC 5035: the first identifier binds the signer. Others only
                # limit which further certificates may be used, and WXE uses
                # none. Microsoft's own tokens often carry a TAC that differs.
                if not leaf:
                    raise RuntimeError(f"{path.name} accepted a mismatched timestamp identifier")
                check("timestamp signer identifier", BAD_TIMESTAMP, flip=signer_id)
                check("TAC identifier", BAD_TIMESTAMP, flip=tac_id)
                check("unused and unsigned TAC bytes", 0, flip=tac_byte)
        print(f"{path.name}  WinTrust {status:#010x}" + detail)
        return status == 0

    check("no anchor", UNTRUSTED, anchor=b"")
    if root:
        check("both authenticated chains, no revocation material", OFFLINE, lists=[])
        check("wrong anchor", UNTRUSTED, anchor=root[:-1] + bytes([root[-1] ^ 1]))
        check("timestamp in the future", BAD_TIMESTAMP, date=20200101)
        check("expired anchor", UNTRUSTED, date=20400101)
    if crls:
        check("both chains verified and not revoked", 0)
        check("stale CRL", OFFLINE, date=20340901)
        check("future CRL", OFFLINE, date=20241001)
        check("wrong authority", OFFLINE, lists=[crls[0], crls[2], crls[1]])
        for i, original_crl in enumerate(crls):
            for label, bad in [
                ("missing", b""), ("truncated", original_crl[:-1]),
                ("signature", original_crl[:-1] + bytes([original_crl[-1] ^ 1])),
            ]:
                check(f"CRL {i} {label}", OFFLINE, lists=crls[:i] + [bad] + crls[i+1:])
    if path.name in ("Setup32.exe", "v32.cab"):
        if path.suffix == ".exe":
            pe = struct.unpack_from("<I", original, 60)[0]
            start = struct.unpack_from("<I", original, pe + 24 + 96 + 32)[0]
            check("directory size", BAD_MESSAGE, flip=pe + 24 + 96 + 36)
            check("covered section", BAD_DIGEST, flip=1024)
        else:
            start = struct.unpack_from("<I", original, 8)[0]
            check("reserved offset", BAD_MESSAGE, flip=44)
            check("compressed data", BAD_DIGEST, flip=start - 1)

        def after(prefix):
            pattern = bytes.fromhex(prefix)
            return original.index(pattern, start) + len(pattern)

        check("messageDigest", BAD_DIGEST, flip=after("06092a864886f70d01090431220420"))
        check("signed program attribute", BAD_DIGEST, flip=after("060a2b06010401823702010c") + 12)
        check("signer signature", BAD_DIGEST, flip=after("300d06092a864886f70d010101050004820100"))
        check("timestamp signature", BAD_TIMESTAMP, flip=after("300d06092a864886f70d01010b050004820200"))
        if root:
            check("leaf certificate signature", BAD_CHAIN, flip=after("300d06092a864886f70d01010b05000382010100"))
            check("issuer certificate signature", BAD_CHAIN, flip=after("300d06092a864886f70d01010b05000382020100"))
    print(f"{path.name}: signature and rejection checks passed")


def check_payload(auth, folder, root, crls):
    passed = count = 0
    manifest = Path(__file__).with_name("office_x64.sha256")
    for line in manifest.read_text(encoding="ascii").splitlines():
        expected, relative = line.split("  ")
        if not relative.endswith(".cab"):
            continue
        path = folder / relative
        if not path.resolve().is_relative_to(folder.resolve()):
            raise RuntimeError(f"unverified payload cabinet {relative}")
        count += 1
        passed += check_file(auth, path, root, crls, payload_digest=expected)
    print(f"Verified {passed}/{count} payload cabinets")
    return count > 0 and passed == count


def check_vendor(auth, path, samples=400):
    """SHA-256 images of other vendors below one of the pinned public roots."""
    original = path.read_bytes()
    now = int(datetime.now(timezone.utc).strftime("%Y%m%d"))
    start = struct.unpack_from("<I", original, struct.unpack_from("<I", original, 60)[0] + 24 +
                               (128 if original[struct.unpack_from("<I", original, 60)[0] + 24] == 0x0b and
                                original[struct.unpack_from("<I", original, 60)[0] + 25] == 1 else 144))[0]

    def check(label, expected, *, flip=None, legacy=1, date=now, record=None):
        data = bytearray(original)
        if flip is not None:
            data[flip] ^= 1
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, bytes(data[cursor:cursor + count]), count)
            cursor += count
            return 1

        store = Store(date=date, legacy=legacy, record=record)
        status = auth(None, read, len(data), c.byref(store))
        if expected is not None and status not in (expected if isinstance(expected, tuple) else (expected,)):
            raise RuntimeError(f"{path.name} {label}: {status:#x}")
        return status

    def after(prefix, last=False):
        pattern = bytes.fromhex(prefix)
        return (original.rindex(pattern) if last else original.index(pattern, start)) + len(pattern)

    seen = []

    @c.CFUNCTYPE(c.c_int, c.c_void_p, c.POINTER(c.c_void_p), c.c_void_p, c.c_uint64, c.c_int)
    def record(_, chain, signer, at, kind):
        seen.append((sum(chain[i] is not None for i in range(4)), kind))
        return 1

    check("valid", 0, record=c.cast(record, c.c_void_p))
    if len(seen) != 1 or seen[0][0] not in (3, 4) or seen[0][1] != 2:
        raise RuntimeError(f"{path.name}: unexpected chain {seen}")
    if check("revocation requested", None, legacy=0) == 0:
        raise RuntimeError(f"{path.name}: accepted without revocation lists")
    check("signed in the future", BAD_TIMESTAMP, date=20150101)
    check("code", BAD_DIGEST, flip=start // 2)
    check("messageDigest", BAD_DIGEST, flip=after("06092a864886f70d01090431220420"))
    check("messageDigest of the time", BAD_TIMESTAMP, flip=after("06092a864886f70d01090431220420", last=True))
    time = bytes.fromhex("06092a864886f70d010905310f170d")
    if time in original[start:]:
        check("signing time", BAD_TIMESTAMP, flip=original.rindex(time) + len(time) + 5)
    # The bag has certificates that the chain does not use, and an unsigned
    # attribute or the algorithm's parameters may differ. No change may do more
    # than leave the result as it is, and most have to be noticed.
    rng, noticed = random.Random(7), 0
    for flip in rng.sample(range(start + 8, len(original) - 8), samples):
        noticed += check("random bit", None, flip=flip) != 0
    if noticed < samples // 2:
        raise RuntimeError(f"{path.name}: only {noticed} of {samples} changes noticed")
    print(f"{path.name}: vendor signature valid, {noticed} of {samples} changed bits of it noticed")


def check_second(auth, path, root, crls, root2011=b"", root2011_crl=b"", signing2011_crl=b""):
    """Microsoft's files with a SHA-1 signature that carries a SHA-256 one."""
    original = path.read_bytes()
    pe = struct.unpack_from("<I", original, 60)[0]
    start = struct.unpack_from("<I", original, pe + 24 + (128 if original[pe + 24:pe + 26] == b"\x0b\x01" else 144))[0]
    now = datetime.now(timezone.utc)
    second = original.index(bytes.fromhex("060a2b060104018237020401"), start)
    purposes = original[second:]
    generator = bytes.fromhex("2b060104018237" "4c0501")

    def check(label, expected, *, data=original, flip=None, legacy=0, trusted=root, wanted=None):
        data = bytearray(data)
        if flip is not None:
            data[flip] ^= 1
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, bytes(data[cursor:cursor + count]), count)
            cursor += count
            return 1

        def held(value):
            return Bytes(value, len(value))
        store = Store(root=held(trusted), date=int(now.strftime("%Y%m%d")), clock=int(now.strftime("%H%M%S")),
                      root_crl=held(crls[0]), signing_crl=held(crls[1]), timestamp_crl=held(crls[2]), legacy=legacy, root2011=held(root2011),
                      root2011_crl=held(root2011_crl), signing2011_crl=held(signing2011_crl))
        if wanted is not None:
            store.purposes = (Bytes * 2)(held(wanted), Bytes())
        status = auth(None, read, len(data), c.byref(store))
        if status not in expected:
            raise RuntimeError(f"{path.name} {label}: {status:#x}")

    def after(prefix, begin=start):
        pattern = bytes.fromhex(prefix)
        return original.index(pattern, begin) + len(pattern)

    # The list of the timestamp authority of 2010 is not part of the store, and
    # revocation is the last step.
    good = (0, OFFLINE)
    check("valid", good)
    check("valid, old profiles allowed", good, legacy=1)
    for legacy in (0, 1):
        check("code", (BAD_DIGEST,), flip=start // 2, legacy=legacy)
        check("root missing", (UNTRUSTED,), trusted=b"", legacy=legacy)
        check("another root", (UNTRUSTED,), trusted=root[:-1] + bytes([root[-1] ^ 1]), legacy=legacy)
        bad = (BAD_MESSAGE, BAD_DIGEST, BAD_TIMESTAMP, BAD_CHAIN)
        check("messageDigest of the old signature", bad, flip=after("06092a864886f70d01090431160414"), legacy=legacy)
        check("messageDigest of the new signature", bad, flip=after("06092a864886f70d01090431220420", second),
              legacy=legacy)
        for at in range(second + 40, len(original) - 16, 97):
            # Unused certificates and unsigned parts may differ. The result
            # must never be better than that of the original.
            try:
                check("random bit", bad, flip=at, legacy=legacy)
            except RuntimeError:
                check("random bit", good + (UNTRUSTED,), flip=at, legacy=legacy)
    signs = generator in purposes
    check("purpose", good if signs else (BAD_CHAIN,), wanted=generator)
    check("purpose of a protected process", (BAD_CHAIN,), wanted=bytes.fromhex("2b0601040182370a0318"))
    print(f"{path.name}: second signature valid, {'generates' if signs else 'does not generate'} code")


def check_legacy(auth, path):
    """SHA-1 cabinets or images signed below the Microsoft Root Authority."""
    original = path.read_bytes()
    now = datetime.now(timezone.utc)

    def check(label, expected, *, flip=None, legacy=1, date=int(now.strftime("%Y%m%d"))):
        data = bytearray(original)
        if flip is not None:
            data[flip] ^= 1
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, bytes(data[cursor:cursor + count]), count)
            cursor += count
            return 1

        store = Store(date=date, legacy=legacy)
        status = auth(None, read, len(data), c.byref(store))
        if status not in (expected if isinstance(expected, tuple) else (expected,)):
            raise RuntimeError(f"{path.name} {label}: {status:#x}")

    start = struct.unpack_from("<I", original, 8)[0]

    def after(prefix, index=0):
        pattern, pos = bytes.fromhex(prefix), start
        for _ in range(index + 1):
            pos = original.index(pattern, pos) + len(pattern)
        return pos

    # A countersignature of 2006 has an MD5 digest, after its signing time.
    md5 = bytes.fromhex("06092a864886f70d01090431120410")
    check("valid", 0)
    check("not requested", BAD_MESSAGE, legacy=0)
    check("signed in the future", BAD_TIMESTAMP, date=20000101)
    check("compressed data", BAD_DIGEST, flip=start - 1)
    check("messageDigest", BAD_DIGEST, flip=after("06092a864886f70d01090431160414"))
    check("signer signature", BAD_DIGEST, flip=after("300d06092a864886f70d010101050004820100"))
    check("signing time", BAD_TIMESTAMP, flip=after("06092a864886f70d010905310f170d") + 5)
    # The time's signature is the last one in the file, with either identifier.
    pattern = bytes.fromhex("06092a864886f70d010105050004820100" if md5 not in original[start:]
                            else "06092a864886f70d010101050004820100")
    check("countersignature", BAD_TIMESTAMP, flip=original.rindex(pattern) + len(pattern))
    if md5 in original[start:]:
        check("MD5 messageDigest of the time", BAD_TIMESTAMP, flip=after(md5.hex()))
    root = original.index(b"Microsoft Root Authority", start)
    # The name of the issuer in an authority, or an unused copy of the root.
    check("first name of the root", (0, BAD_CHAIN, BAD_TIMESTAMP), flip=root)
    damaged = 0
    # Every bit in the certificate signatures and keys counts. The bag repeats
    # some certificates, so a damaged unused copy may still verify. SHA-1 has
    # two identifiers, and the authorities of 2000 and 2002 are signed with MD5.
    # The authority for timestamps is signed by a key of 1024 bits.
    for algorithm in ("300d06092a864886f70d0101050500", "300d06092a864886f70d0101040500",
                      "300906052b0e03021d0500"):
        for size in ("0382010100", "03818100"):
            for i in range(original.count(bytes.fromhex(algorithm + size), start)):
                flip = after(algorithm + size, i)
                check(f"certificate {i}", (0, BAD_CHAIN, BAD_TIMESTAMP, UNTRUSTED), flip=flip)
                try:
                    check("", 0, flip=flip)
                except RuntimeError:
                    damaged += 1
    # Both signers and both authorities. The root is not taken from the file.
    if damaged < (3 if md5 not in original[start:] else 4):
        raise RuntimeError(f"{path.name}: only {damaged} certificate signatures count")
    print(f"{path.name}: SHA-1 signature and rejection checks passed")


def check_second_authority(auth, path, root, crls, listed, root2011=b"", root2011_crl=b""):
    """A file of a code signing authority of 2024: SHA-384 certificates.

    The authority is below the root of 2011 if that is given, else of 2010.
    """
    original = path.read_bytes()
    now = datetime.now(timezone.utc)

    def check(label, expected, *, extra=listed, lists=crls, flip=None, second_crl=root2011_crl):
        data = bytearray(original)
        if flip is not None:
            data[flip] ^= 1
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, bytes(data[cursor:cursor + count]), count)
            cursor += count
            return 1

        store = Store(Bytes(root, len(root)), int(now.strftime("%Y%m%d")), int(now.strftime("%H%M%S")),
                      *(Bytes(x, len(x)) for x in lists))
        store.root2011 = Bytes(root2011, len(root2011))
        store.root2011_crl = Bytes(second_crl, len(second_crl))
        store.signing2024_crl[bool(root2011) ^ 1] = Bytes(extra, len(extra))
        status = auth(None, read, len(data), c.byref(store))
        if status != expected:
            raise RuntimeError(f"{path.name} {label}: {status:#x}, expected {expected:#x}")

    check("both chains verified and not revoked", 0)
    check("missing list", OFFLINE, extra=b"")
    check("list of another authority", OFFLINE, extra=crls[1])
    check("list signature", OFFLINE, extra=listed[:-1] + bytes([listed[-1] ^ 1]))
    check("truncated list", OFFLINE, extra=listed[:-1])
    check("missing root list", OFFLINE, lists=[b"", *crls[1:]])
    if root2011:
        check("missing root list of 2011", OFFLINE, second_crl=b"")
    pe = struct.unpack_from("<I", original, 60)[0]
    wide = struct.unpack_from("<H", original, pe + 24)[0] == 0x20b
    start = struct.unpack_from("<I", original, pe + 24 + (112 if wide else 96) + 32)[0]
    # BIT STRING values that follow the outer algorithm of the certificates.
    pattern, pos = bytes.fromhex("300d06092a864886f70d01010c05000382020100"), start
    for _ in range(1 if root2011 else 2):
        pos = original.index(pattern, pos) + len(pattern)
        check("certificate signature", BAD_CHAIN, flip=pos)
    check("file contents", BAD_DIGEST, flip=start - 1)
    print(f"{path.name}: SHA-384 certificate and rejection checks passed")


def check_installer(auth, path, root, crls, listed, root2011, root2011_crl):
    """An installer database of Microsoft Code Signing PCA 2024."""
    original = path.read_bytes()
    now = datetime.now(timezone.utc)

    def status(data, extra=listed):
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, bytes(data[cursor:cursor + count]), count)
            cursor += count
            return 1

        store = Store(Bytes(root, len(root)), int(now.strftime("%Y%m%d")), int(now.strftime("%H%M%S")),
                      *(Bytes(x, len(x)) for x in crls))
        store.root2011 = Bytes(root2011, len(root2011))
        store.root2011_crl = Bytes(root2011_crl, len(root2011_crl))
        store.signing2024_crl[0] = Bytes(extra, len(extra))
        return auth(None, read, len(data), c.byref(store))

    def check(label, data, *expected, **options):
        found = status(data, **options)
        if found not in expected:
            raise RuntimeError(f"{path.name} {label}: {found:#x}")

    def flipped(pos, bit=1):
        data = bytearray(original)
        data[pos] ^= bit
        return data

    check("verified and not revoked", original, 0)
    check("missing list", original, OFFLINE, extra=b"")
    sector = 1 << struct.unpack_from("<H", original, 30)[0]
    directory = (struct.unpack_from("<I", original, 48)[0] + 1) * sector
    names = {}
    for pos in range(directory, directory + sector, 128):
        size = struct.unpack_from("<H", original, pos + 64)[0]
        if size:
            names[original[pos:pos + size - 2].decode("utf-16le")] = pos
    signature = names["\5DigitalSignature"]
    check("renamed signature", flipped(signature + 2), 0x800B0100)
    if "\5MsiDigitalSignatureEx" in names:
        check("time of the database", flipped(directory + 96), BAD_DIGEST)
    check("class", flipped(directory + 80), BAD_DIGEST)
    large = [pos for name, pos in names.items()
             if original[pos + 66] == 2 and struct.unpack_from("<I", original, pos + 120)[0] >= 4096 and pos != signature]
    for pos in large:
        start = (struct.unpack_from("<I", original, pos + 116)[0] + 1) * sector
        check("stream contents", flipped(start + 7), BAD_DIGEST)
    start = (struct.unpack_from("<I", original, signature + 116)[0] + 1) * sector
    check("signature contents", flipped(start + 200), BAD_MESSAGE, BAD_DIGEST, BAD_CHAIN)
    check("truncated", original[:len(original) // 2], BAD_MESSAGE, BAD_DIGEST)
    # Damaged structure must neither pass nor crash. Padding is not signed.
    chooser, kinds = random.Random(5), {}
    regions = [(24, 512), (directory, directory + sector)]
    for i in range(struct.unpack_from("<I", original, 44)[0]):
        fat = (struct.unpack_from("<I", original, 76 + 4 * i)[0] + 1) * sector
        regions.append((fat, fat + sector))
    for _ in range(3000):
        data = bytearray(original)
        for _ in range(chooser.randint(1, 4)):
            pos = chooser.randrange(*chooser.choice(regions)) & ~3
            struct.pack_into("<I", data, pos, chooser.choice(
                [0, 1, 2, 0x7FFFFFFF, 0xFFFFFFFE, 0xFFFFFFFF, chooser.randrange(200), chooser.getrandbits(32)]))
        found = status(data)
        kinds[found] = kinds.get(found, 0) + 1
    print(f"{path.name}: installer database and rejection checks passed,",
          {f"{k:#x}": v for k, v in sorted(kinds.items())})


class Package(c.Structure):
    _fields_ = [(n, c.c_uint8 * 32) for n in ("contents", "directory", "types", "blocks", "integrity")] + [
        ("has_integrity", c.c_int)]


def check_package(auth, path, root, crls, listed, root2011, root2011_crl):
    """The signature of an MSIX package of Microsoft Code Signing PCA 2024."""
    verify = auth.library.auth_package
    verify.argtypes = [Bytes, c.POINTER(Store), c.POINTER(Package)]
    verify.restype = c.c_uint32
    now = datetime.now(timezone.utc)
    with ZipFile(path) as package:
        signature = package.read("AppxSignature.p7x")
        info = package.getinfo("AppxSignature.p7x")
        types, blocks = (sha256(package.read(n)).digest() for n in ("[Content_Types].xml", "AppxBlockMap.xml"))
    if signature[:4] != b"PKCX":
        raise RuntimeError(f"{path.name}: unexpected signature format")
    original = signature[4:]

    def status(data, extra=listed, authority=root2011):
        store = Store(Bytes(root, len(root)), int(now.strftime("%Y%m%d")), int(now.strftime("%H%M%S")),
                      *(Bytes(x, len(x)) for x in crls))
        store.root2011 = Bytes(authority, len(authority))
        store.root2011_crl = Bytes(root2011_crl, len(root2011_crl))
        store.signing2024_crl[0] = Bytes(extra, len(extra))
        found = Package()
        c.memset(c.byref(found), 0xAA, c.sizeof(found))
        data = bytes(data)
        code = verify(Bytes(data, len(data)), c.byref(store), c.byref(found))
        if code and any(bytes(found)):
            raise RuntimeError(f"{path.name}: digests of a rejected signature")
        return code, found

    def check(label, data, *expected, **options):
        code, _ = status(data, **options)
        if code not in expected:
            raise RuntimeError(f"{path.name} {label}: {code:#x}")

    code, found = status(original)
    if code or bytes(found.types) != types or bytes(found.blocks) != blocks:
        raise RuntimeError(f"{path.name}: {code:#x}, or other digests than in the package")
    contents = sha256()
    with path.open("rb") as stream:
        left = info.header_offset
        while left:
            data = stream.read(min(left, 1 << 20))
            contents.update(data)
            left -= len(data)
    if contents.digest() != bytes(found.contents):
        raise RuntimeError(f"{path.name}: digest of the contents")
    check("missing list", original, OFFLINE, extra=b"")
    # The signer comes from an authority that this computer does not know, or
    # only the name of the authority is the same.
    check("unknown authority", original, UNTRUSTED, BAD_CHAIN, authority=root)
    middle = len(root2011) // 2
    other_key = root2011[:middle] + bytes([root2011[middle] ^ 1]) + root2011[middle + 1:]
    check("authority with another key", original, UNTRUSTED, BAD_CHAIN, authority=other_key)
    check("truncated", original[:-1], BAD_MESSAGE)

    def flipped(pos, bit=1):
        data = bytearray(original)
        data[pos] ^= bit
        return data

    names = original.index(b"APPXAXPC")
    check("format identifier", flipped(original.index(bytes.fromhex("4bdfc50a07cee24d"))), BAD_MESSAGE)
    check("mark", flipped(names), BAD_MESSAGE)
    check("unknown name", flipped(names + 4), BAD_MESSAGE)
    duplicate = bytearray(original)
    duplicate[names + 40:names + 44] = b"AXPC"
    check("duplicate name", duplicate, BAD_MESSAGE)
    check("signed digest", flipped(names + 8), BAD_DIGEST)
    chooser, kinds = random.Random(7), {}
    for _ in range(1500):
        data = flipped(chooser.randrange(len(original)), 1 << chooser.randrange(8))
        kind, other = status(data)
        # Some fields of a timestamp are not signed, the digests always are.
        if not kind and bytes(other) != bytes(found):
            raise RuntimeError(f"{path.name}: accepted changed digests")
        kinds[kind] = kinds.get(kind, 0) + 1
    print(f"{path.name}: package signature and rejection checks passed,",
          {f"{k:#x}": v for k, v in sorted(kinds.items())})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--retail-root", type=Path)
    parser.add_argument("--legacy", type=Path, nargs="+", default=[],
                        help="Cabinets with a SHA-1 signature, such as the DirectX redistributables of 2006 and 2007")
    parser.add_argument("--vendor", type=Path, nargs="+", default=[],
                        help="PE files that carry a SHA-256 signature and a pinned root of another vendor")
    parser.add_argument("--second", type=Path, nargs="+", default=[],
                        help="Microsoft PE files with a SHA-1 signature that carries a SHA-256 one, such as "
                             "mscorsvw.exe of .NET Framework 4.8")
    parser.add_argument("--second2011", type=Path, nargs="+", default=[], metavar="FILE",
                        help="Root CA 2011 and the DER lists of it and of Code Signing PCA 2011, then files as for "
                             "--second, such as ngen.exe")
    parser.add_argument("--trust-root", type=Path, help="Microsoft Root CA 2010 in DER form")
    parser.add_argument("--trust-crls", type=Path, help="Current DER revocation lists, as for windows_office.py")
    parser.add_argument("--windows-pca2024", type=Path, nargs="+", default=[], metavar="FILE",
                        help="The DER list of Microsoft Windows Code Signing PCA 2024, then PE files it covers")
    parser.add_argument("--pca2024", type=Path, nargs="+", default=[], metavar="FILE",
                        help="The DER list of Microsoft Code Signing PCA 2024, Root CA 2011, its list, then PE files")
    parser.add_argument("--installer", type=Path, nargs="+", default=[], metavar="FILE",
                        help="Like --pca2024, then installer databases")
    parser.add_argument("--package", type=Path, nargs="+", default=[], metavar="FILE",
                        help="Like --pca2024, then MSIX packages")
    parser.add_argument("--payload-cabs", action="store_true",
                        help="Also inspect signed timestamp bindings on pinned x64 media and fail on any rejection")
    args = parser.parse_args()
    if args.payload_cabs and not args.trust_crls:
        parser.error("--payload-cabs requires --trust-root and --trust-crls")
    if args.trust_crls and not args.trust_root:
        parser.error("--trust-crls requires --trust-root")
    for given, least in ((args.windows_pca2024, 2), (args.pca2024, 4), (args.installer, 4), (args.package, 4)):
        if given and (len(given) < least or not args.trust_crls):
            parser.error("the checks of 2024 require a signed file, --trust-root and --trust-crls")
    if (args.second or args.second2011) and not args.trust_crls:
        parser.error("--second and --second2011 require --trust-root and --trust-crls")
    if not (args.second or args.second2011 or args.retail_root or args.legacy or args.vendor or args.installer or args.package or args.pca2024 or args.windows_pca2024):
        parser.error("--retail-root, --legacy, --vendor, --pca2024, --windows-pca2024, --installer or --package is required")
    crls = [data for _, data in trust_crls(args.trust_crls)] if args.trust_crls else []
    root = b""
    if args.trust_root:
        verify(args.trust_root, "msroot2010")
        root = args.trust_root.read_bytes()
    with tempfile.TemporaryDirectory() as folder:
        auth = build(folder)
        for path in args.legacy:
            check_legacy(auth, path)
        for path in args.second:
            check_second(auth, path, root, crls)
        for path in args.second2011[3:]:
            check_second(auth, path, root, crls, *(p.read_bytes() for p in args.second2011[:3]))
        for path in args.vendor:
            check_vendor(auth, path)
        for path in args.windows_pca2024[1:]:
            check_second_authority(auth, path, root, crls, args.windows_pca2024[0].read_bytes())
        for path in args.pca2024[3:]:
            check_second_authority(auth, path, root, crls, *(p.read_bytes() for p in args.pca2024[:3]))
        for path in args.installer[3:]:
            check_installer(auth, path, root, crls, *(p.read_bytes() for p in args.installer[:3]))
        for path in args.package[3:]:
            check_package(auth, path, root, crls, *(p.read_bytes() for p in args.package[:3]))
        if not args.retail_root:
            return
        for relative, kind in RETAIL_FILES.items():
            if kind == "dvd":
                # The DVD launcher has a different timestamp certificate
                # profile. Only Setup32/64 and the four CABs are covered.
                continue
            path = args.retail_root / relative
            verify(path, kind)
            check_file(auth, path, root, crls)
        if args.payload_cabs and not check_payload(auth, args.retail_root, root, crls):
            raise SystemExit(1)


if __name__ == "__main__":
    main()
