#!/usr/bin/env python3
"""Verify WXE's file, CMS, RFC 3161 and chain checks on pinned local media.

All changes used by rejection tests are made to private in-memory reads.
The host build runs the production parser and BearSSL verification code.
"""
import argparse
import ctypes as c
from datetime import datetime, timezone
from pathlib import Path
import struct
import subprocess
import tempfile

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
                ("record", c.c_void_p), ("context", c.c_void_p)]


def build(folder):
    bear = REPO / "third_party/bearssl"
    wx = REPO / "libs/libwxecore/win32"
    sources = [
        "hash/sha2small", "codec/ccopy", "codec/dec32be", "codec/enc32be",
        "rsa/rsa_i31_pkcs1_vrfy", "rsa/rsa_i31_pub", "rsa/rsa_pkcs1_sig_unpad",
        "int/i31_decode", "int/i31_decmod", "int/i31_encode", "int/i31_ninv31",
        "int/i31_modpow2", "int/i31_montmul", "int/i31_tmont", "int/i31_fmont",
        "int/i31_muladd", "int/i31_bitlen", "int/i31_sub", "int/i31_add",
        "int/i32_div32", "x509/x509_decoder",
    ]
    library = Path(folder) / "verify.so"
    subprocess.run(["cc", "-O2", "-fPIC", "-shared", "-I", bear / "inc", "-I", bear / "src",
                    wx / "authenticode.c", *(bear / "src" / (s + ".c") for s in sources),
                    "-o", library], check=True)
    auth = c.CDLL(str(library)).auth_file
    auth.argtypes = [c.c_void_p, READ, c.c_uint32, c.POINTER(Store)]
    auth.restype = c.c_uint32
    return auth


def check_file(auth, path, root, crls):
    original = path.read_bytes()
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
        if status != expected:
            raise RuntimeError(f"{path.name} {label}: {status:#x}, expected {expected:#x}")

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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--retail-root", type=Path, required=True)
    parser.add_argument("--trust-root", type=Path, help="Microsoft Root CA 2010 in DER form")
    parser.add_argument("--trust-crls", type=Path, help="Current DER revocation lists, as for windows_office.py")
    args = parser.parse_args()
    if args.trust_crls and not args.trust_root:
        parser.error("--trust-crls requires --trust-root")
    crls = [data for _, data in trust_crls(args.trust_crls)] if args.trust_crls else []
    root = b""
    if args.trust_root:
        verify(args.trust_root, "msroot2010")
        root = args.trust_root.read_bytes()
    with tempfile.TemporaryDirectory() as folder:
        auth = build(folder)
        for relative, kind in RETAIL_FILES.items():
            if kind == "dvd":
                # The DVD launcher has a different timestamp certificate
                # profile. Only Setup32/64 and the four CABs are covered.
                continue
            path = args.retail_root / relative
            verify(path, kind)
            check_file(auth, path, root, crls)


if __name__ == "__main__":
    main()
