#!/usr/bin/env python3
"""A revoked certificate stays revoked, whatever else is wrong with its chain.

Makes a root, an authority, signers and revocation lists of its own and runs
the production code of WXE below that root. An expired certificate or a missing
list may be excused by a caller. Neither may hide a revocation.
"""
import ctypes as c
from datetime import datetime, timedelta, timezone
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import tempfile

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding, rsa
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

import foreign_signature as fs
from foreign_signature import der, oid
from windows_authenticode import OFFLINE, READ, REPO, Bytes, Store

REVOKED, EXPIRED, WRONG_USAGE = 0x800B010C, 0x800B0101, 0x800B0110
CHECK = 0x20000000  # CERT_CHAIN_REVOCATION_CHECK_CHAIN
OFFLINE_OK = 0xF00
NOW = datetime.now(timezone.utc).replace(microsecond=0)
DAY = timedelta(days=1)


class Time(c.Structure):
    _fields_ = [("date", c.c_uint32), ("clock", c.c_uint32)]

    @classmethod
    def of(cls, when):
        return cls(int(when.strftime("%Y%m%d")), int(when.strftime("%H%M%S")))


def span(data):
    return Bytes(data or b"", len(data or b""))


class Authority:
    def __init__(self, name, above=None, purpose=None):
        self.key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        self.name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)])
        self.uri = f"http://example.invalid/{name.replace(' ', '-')}.crl"
        self.purpose = purpose
        self.cert = (above or self).issue(self.name, self.key, purpose, authority=True)
        self.der = encoded(self.cert)

    def issue(self, name, key, purpose, *, authority=False, end=NOW + 300 * DAY, names=()):
        use = dict.fromkeys(("content_commitment", "key_encipherment", "data_encipherment", "key_agreement",
                             "encipher_only", "decipher_only"), False)
        cert = (x509.CertificateBuilder().subject_name(name).issuer_name(self.name).public_key(key.public_key())
                .serial_number(x509.random_serial_number()).not_valid_before(NOW - 400 * DAY).not_valid_after(end)
                .add_extension(x509.BasicConstraints(ca=authority, path_length=None), True)
                .add_extension(x509.KeyUsage(digital_signature=not authority, key_cert_sign=authority,
                                             crl_sign=authority, **use), True)
                .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), False)
                .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(self.key.public_key()), False)
                .add_extension(x509.CRLDistributionPoints([x509.DistributionPoint(
                    [x509.UniformResourceIdentifier(self.uri)], None, None, None)]), False))
        if purpose:
            cert = cert.add_extension(x509.ExtendedKeyUsage([purpose]), False)
        if names:
            cert = cert.add_extension(x509.SubjectAlternativeName(names), False)
        return cert.sign(self.key, hashes.SHA256())

    def revoke(self, *certs, old=False):
        """The list of this authority, or one that is out of date"""
        builder = (x509.CertificateRevocationListBuilder().issuer_name(self.name).last_update(NOW - 30 * DAY)
                   .next_update(NOW + (-20 if old else 30) * DAY)
                   .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(self.key.public_key()), False)
                   .add_extension(x509.CRLNumber(1), False))
        for cert in certs:
            builder = builder.add_revoked_certificate(
                x509.RevokedCertificateBuilder().serial_number(cert.serial_number).revocation_date(NOW - 40 * DAY).build())
        return encoded(builder.sign(self.key, hashes.SHA256()))


def encoded(thing):
    return thing.public_bytes(serialization.Encoding.DER)


def test_checker(folder, root):
    """The checker with ROOT in the place of the first pinned digest"""
    wx = REPO / "libs/libwxecore/win32"
    source = (wx / "authenticode.c").read_text()
    table = re.search(r"root_hashes\[2\]\[32\] = \{\s*\{([^}]*)\}", source)
    digest = ", ".join(f"0x{b:02x}" for b in sha256(root).digest())
    source = source[:table.start(1)] + digest + source[table.end(1):]
    source += "\nint wxe_certificate_metadata(Bytes data, AuthCertificate *cert) { return certificate(data, cert); }\n"
    checker = Path(folder) / "authenticode_test.c"
    checker.write_text(source)
    # Only the types: the rest of these files needs Windows headers.
    text, more = (wx / "wintrust.h").read_text(), (wx / "wintrust.c").read_text()
    types = text[text.index("typedef struct {\n    u32 encoding"):text.index("int wxe_auth_time")]
    types += more[more.index("typedef struct {\n    u32 size;\n    const WxeCertContext *cert;\n    u32 errors, info;"):
                  more.index("} Chain;")] + "} Chain;\n"
    types += more[more.index("typedef struct {\n    u32 size, flags;\n    const void *extra;"):
                  more.index("} PolicyResult;")] + "} PolicyResult;\n"
    (Path(folder) / "chain_types.h").write_text(
        "typedef uint8_t u8;\ntypedef uint16_t u16;\ntypedef uint32_t u32;\n" + types)
    # The root is also the only one for servers, in the form of the build.
    cert = x509.load_der_x509_certificate(root)
    numbers = cert.public_key().public_numbers()

    def text_of(data):
        return '(unsigned char*)"' + "".join(f"\\x{b:02x}" for b in data) + f'",{len(data)}'
    (Path(folder) / "anchors.inc").write_text(
        "{{" + text_of(cert.subject.public_bytes()) + "},BR_X509_TA_CA,{BR_KEYTYPE_RSA,{.rsa={" +
        text_of(numbers.n.to_bytes(256, "big")) + "," + text_of(numbers.e.to_bytes(3, "big")) + "}}}}\n")
    bear = REPO / "third_party/bearssl"
    library = Path(folder) / "chain.so"
    flags = ["-O1", "-fPIC", "-shared", "-I", folder, "-I", wx, "-I", bear / "inc", "-I", bear / "src"]
    # Windows has characters of 16 bits. The machine's own headers do not mind.
    subprocess.run(["cc", *flags, "-fshort-wchar", "-D__stdcall=", REPO / "tests/compat/windows_revocation_order.c",
                    checker, *sorted((bear / "src").rglob("*.c")), "-o", library], check=True)
    loaded = c.CDLL(str(library))
    for name in ("test_code_chain", "test_other_purpose", "test_server", "auth_file"):
        getattr(loaded, name).restype = c.c_uint32
    return loaded


class Pki:
    def __init__(self):
        self.root = Authority("Test root")
        self.code = Authority("Test code", self.root, ExtendedKeyUsageOID.CODE_SIGNING)
        self.time = Authority("Test time", self.root, ExtendedKeyUsageOID.TIME_STAMPING)
        self.key = rsa.generate_private_key(public_exponent=65537, key_size=2048)

    def signer(self, days, above=None, name="Test signer"):
        above = above or self.code
        return above.issue(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)]), self.key, above.purpose,
                           end=NOW + days * DAY)


def same(label, got, wanted):
    same.count += 1
    if got != wanted:
        raise RuntimeError(f"{label}: {got:#x} instead of {wanted:#x}")


same.count = 0


def check_chains(lib, pki):
    good, old = pki.signer(300), pki.signer(-5)
    now = Time.of(NOW)

    def run(signer, root_list, code_list, policy=1, excuse=0, flags=CHECK, top=pki.root.der):
        parts = (Bytes * 5)(*map(span, (encoded(signer), pki.code.der, top, root_list, code_list)))
        verdict = c.c_uint32()
        status = lib.test_code_chain(parts, c.byref(now), c.byref(now), flags, policy, excuse, c.byref(verdict))
        return status, verdict.value

    clean, stale = pki.root.revoke(), pki.root.revoke(old=True)
    authority = pki.root.revoke(pki.code.cert)
    lists = {"clean": pki.code.revoke(), "revoked": pki.code.revoke(good, old), "missing": None}
    for signer, dated in ((good, 0), (old, EXPIRED)):
        for above, root_list in (("clean", clean), ("missing", None), ("stale", stale), ("revoked", authority)):
            for own, code_list in lists.items():
                revoked = "revoked" in (above, own)
                missing = own == "missing" or above in ("missing", "stale")
                want = REVOKED if revoked else dated or (OFFLINE if missing else 0)
                label = f"expired {bool(dated)}, list of the root {above}, of the authority {own}"
                status, verdict = run(signer, root_list, code_list)
                same(label, status, want)
                same(label + ", base policy", verdict, want)
                same(label + ", Microsoft root", run(signer, root_list, code_list, 7)[1], REVOKED if revoked else 0)
                same(label + ", all excused", run(signer, root_list, code_list, 1, 1 | OFFLINE_OK)[1],
                     REVOKED if revoked else 0)
                parts = (Bytes * 5)(*map(span, (encoded(signer), pki.code.der, pki.root.der, root_list, code_list)))
                errors = c.c_uint32()
                other = lambda policy: lib.test_other_purpose(parts, c.byref(now), CHECK, policy, 1 | OFFLINE_OK,
                                                              c.byref(errors))
                same(label + ", another purpose", other(1), REVOKED if revoked else WRONG_USAGE)
                same(label + ", another purpose, Microsoft root", other(7), REVOKED if revoked else 0)
        # A caller that asks for no lists gets no answer about them, as in Windows.
        same("no lists asked", run(signer, clean, lists["revoked"], flags=0)[0], dated)
    # The same names below another root
    other = Authority("Test root")
    for signer in (good, old):
        for policy in (1, 7):
            for above, own in ((clean, "clean"), (None, "clean"), (clean, "missing"), (None, "missing")):
                status, verdict = run(signer, above, lists[own], policy, 1 | OFFLINE_OK, top=other.der)
                if not status or not verdict:
                    raise RuntimeError("a chain below a foreign root was accepted")
                same.count += 1
    print("code signing chains: a revocation wins over dates and missing lists")


def check_servers(lib, pki):
    """The way of a program that asks a server on the network"""
    web = Authority("Test web", pki.root, ExtendedKeyUsageOID.SERVER_AUTH)
    host, now = "www.example.invalid", Time.of(NOW)
    name = host.encode("utf-16-le") + b"\0\0"
    clean, stale = pki.root.revoke(), pki.root.revoke(old=True)
    uris = (Bytes * 2)(span(pki.root.uri.encode()), span(web.uri.encode()))
    # Of SSL policy flags: none, dates, dates and unknown lists
    excuses = (0, 1, 1 | OFFLINE_OK)
    for days, server, dated in ((300, 0, 0), (-5, -16, EXPIRED)):
        signer = web.issue(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, host)]), pki.key, web.purpose,
                           end=NOW + days * DAY, names=[x509.DNSName(host)])
        lists = {"clean": web.revoke(), "revoked": web.revoke(signer), "missing": None}
        for above, root_list in (("clean", clean), ("missing", None), ("stale", stale),
                                 ("revoked", pki.root.revoke(web.cert))):
            for own, code_list in lists.items():
                revoked = "revoked" in (above, own)
                missing = own == "missing" or above in ("missing", "stale")
                parts = (Bytes * 5)(*map(span, (encoded(signer), web.der, pki.root.der, root_list, code_list)))
                for flags in excuses:
                    errors, asked = c.c_uint32(), c.c_uint32()
                    got = lib.test_server(parts, uris, c.byref(now), server, CHECK, flags, name, c.byref(errors),
                                          c.byref(asked))
                    want = REVOKED if revoked else 0
                    if not revoked and dated and not flags & 1:
                        want = dated
                    elif not revoked and not dated and missing and not flags & OFFLINE_OK:
                        want = OFFLINE
                    label = f"server, expired {bool(dated)}, list of the root {above}, own {own}, excused {flags:#x}"
                    same(label, got, want)
                    same(label + ", errors", errors.value & 5, (4 if revoked else 0) | (1 if dated else 0))
        # Without a request for lists none is loaded.
        lib.test_server(parts, uris, c.byref(now), server, 0, 0, name, c.byref(errors), c.byref(asked))
        same("lists loaded without a request", asked.value, 0)
        same("another name", lib.test_server(
            (Bytes * 5)(*map(span, (encoded(signer), web.der, pki.root.der, clean, lists["clean"]))), uris,
            c.byref(now), server or -18, CHECK, 1, "other.invalid".encode("utf-16-le") + b"\0\0",
            c.byref(errors), c.byref(asked)), 0x800B010F)
    print("servers: a revocation wins over dates and missing lists")


def cms(kind, content, wrapped, signer, key, bag, version, more=(), unsigned=b""):
    attributes = b"".join(sorted([der(0x30, oid("1.2.840.113549.1.9.3"), der(0x31, kind)),
                                  der(0x30, oid("1.2.840.113549.1.9.4"), der(0x31, der(4, sha256(content).digest()))),
                                  *more]))
    signature = key.sign(der(0x31, attributes), padding.PKCS1v15(), hashes.SHA256())
    serial = signer.serial_number
    record = der(0x30, der(2, b"\1"), der(0x30, signer.issuer.public_bytes(),
                                          der(2, serial.to_bytes(serial.bit_length() // 8 + 1, "big"))),
                 fs.SHA256, der(0xa0, attributes), fs.RSA, der(4, signature), unsigned and der(0xa1, unsigned(signature)))
    return der(0x30, oid("1.2.840.113549.1.7.2"), der(0xa0, der(
        0x30, der(2, bytes([version])), der(0x31, fs.SHA256), der(0x30, kind, der(0xa0, wrapped)),
        der(0xa0, b"".join(map(encoded, bag))), der(0x31, record))))


def signed_file(pki, signer, tsa):
    """A tiny PE image, signed and with a time token from ten days ago"""
    image = bytearray(1024)
    image[:2], image[60:64] = b"MZ", (128).to_bytes(4, "little")
    image[128:132] = b"PE\0\0"
    image[132:152] = bytes.fromhex("64860100") + bytes(12) + (240).to_bytes(2, "little") + b"\x22\0"
    image[152:154] = b"\x0b\x02"
    image[152 + 60:152 + 64] = (512).to_bytes(4, "little")
    image[152 + 108:152 + 112] = (16).to_bytes(4, "little")
    image[392 + 16:392 + 24] = (512).to_bytes(4, "little") * 2  # One section, its size and place
    entry = 152 + 144
    digest = sha256(image[:152 + 64] + image[152 + 68:entry] + image[entry + 8:]).digest()
    link = der(0xa0, der(0xa2, der(0x80)))
    content = (der(0x30, oid("1.3.6.1.4.1.311.2.1.15"), der(0x30, der(3, b"\0"), link)) +
               der(0x30, fs.SHA256, der(4, digest)))

    def token(signature):
        info = der(0x30, der(2, b"\1"), oid("1.2.3.4"), der(0x30, fs.SHA256, der(4, sha256(signature).digest())),
                   der(2, b"\5"), der(0x18, (NOW - 10 * DAY).strftime("%Y%m%d%H%M%SZ").encode()))
        named = der(0x30, oid("1.2.840.113549.1.9.16.2.47"),
                    der(0x31, der(0x30, der(0x30, der(0x30, der(4, sha256(encoded(tsa)).digest()))))))
        return der(0x30, oid("1.3.6.1.4.1.311.3.3.1"), der(0x31, cms(
            oid("1.2.840.113549.1.9.16.1.4"), info, der(4, info), tsa, pki.key, (tsa, pki.time.cert), 3, (named,))))

    message = cms(fs.INDIRECT, content, der(0x30, content), signer, pki.key, (signer, pki.code.cert), 1, (), token)
    message += bytes(-len(message) % 8)
    image[entry:entry + 8] = len(image).to_bytes(4, "little") + (len(message) + 8).to_bytes(4, "little")
    return bytes(image) + (len(message) + 8).to_bytes(4, "little") + b"\0\2\2\0" + message


def check_files(lib, pki):
    signer, tsa = pki.signer(-5), pki.signer(300, pki.time, "Test clock")
    data = signed_file(pki, signer, tsa)
    now = Time.of(NOW)

    def run(root_list, code_list, time_list, old_time_list=None):
        cursor = 0

        @READ
        def read(_, target, count):
            nonlocal cursor
            if count > len(data) - cursor:
                return 0
            c.memmove(target, data[cursor:cursor + count], count)
            cursor += count
            return 1

        store = Store(root=span(pki.root.der), date=now.date, clock=now.clock, root_crl=span(root_list),
                      signing_crl=span(code_list), timestamp_crl=span(time_list),
                      timestamp2010_crl=span(old_time_list))
        return lib.auth_file(None, read, len(data), c.byref(store))

    root, code, clock = pki.root.revoke(), pki.code.revoke(), pki.time.revoke()
    # The signer has expired since, but the time token proves an earlier day.
    same("signed file", run(root, code, clock), 0)
    for i in range(3):
        parts = [root, code, clock]
        parts[i] = None
        same("one list missing", run(*parts), OFFLINE)
    bad = (pki.root.revoke(pki.code.cert), pki.code.revoke(signer), pki.time.revoke(tsa))
    for i in range(3):
        for hidden in range(8):
            parts = [None if hidden >> k & 1 else x for k, x in enumerate((root, code, clock))]
            parts[i] = bad[i]
            same("revoked, others missing", run(*parts), REVOKED)
    # The list of today belongs to another key of the time stamp authority.
    for other in (None, code):
        same("list of the former time stamp authority", run(root, code, other, clock), 0)
        same("time stamp revoked by the former authority", run(root, code, other, bad[2]), REVOKED)
        same("no list fits the time stamp", run(root, code, other, code), OFFLINE)
    print("signed files: a missing list does not hide a revocation")


def main():
    pki = Pki()
    with tempfile.TemporaryDirectory() as folder:
        lib = test_checker(folder, pki.root.der)
        check_chains(lib, pki)
        check_servers(lib, pki)
        check_files(lib, pki)
    print(f"{same.count} checks")


if __name__ == "__main__":
    main()
