#!/usr/bin/env python3
"""Exercise WXE's BearSSL CRL verifier with temporary synthetic credentials."""
import ctypes as c
from datetime import datetime, timezone
from pathlib import Path
import tempfile

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa

from windows_authenticode import Bytes, OFFLINE, build


class Time(c.Structure):
    _fields_ = [("date", c.c_uint32), ("clock", c.c_uint32)]


class Certificate(c.Structure):
    _fields_ = [(name, Bytes) for name in (
        "encoded", "tbs", "signature", "issuer", "subject", "serial", "extensions",
        "key_id", "authority_id", "algorithm", "public_key"
    )] + [("start", Time), ("end", Time)]


def span(data):
    return Bytes(data, len(data))


def test_signed_crl():
    with tempfile.TemporaryDirectory() as folder:
        build(folder)
        verify = c.CDLL(str(Path(folder) / "verify.so")).wxe_tls_crl
        verify.argtypes = [Bytes, Time, c.POINTER(Certificate), c.POINTER(Certificate), Bytes, c.c_int]
        verify.restype = c.c_uint32

    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "Test CA")])
    aki = x509.AuthorityKeyIdentifier.from_issuer_public_key(key.public_key())
    start = datetime(2026, 6, 1, tzinfo=timezone.utc)
    end = datetime(2026, 6, 4, tzinfo=timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name)
            .serial_number(1).public_key(key.public_key()).not_valid_before(start)
            .not_valid_after(end).add_extension(x509.BasicConstraints(True, None), True)
            .sign(key, hashes.SHA256()))
    issuer = Certificate(encoded=span(cert.public_bytes(serialization.Encoding.DER)),
                         subject=span(name.public_bytes()), key_id=span(aki.key_identifier),
                         start=Time(20260601), end=Time(20260604))
    subject = Certificate(issuer=span(name.public_bytes()), serial=span(b"\x05"))
    uri = b"http://example.invalid/list.crl"
    scope = x509.IssuingDistributionPoint(
        [x509.UniformResourceIdentifier(uri.decode())], None, True, False, None, False, False)
    builder = (x509.CertificateRevocationListBuilder().issuer_name(name).last_update(start)
               .next_update(end).add_extension(aki, False).add_extension(x509.CRLNumber(1), False)
               .add_extension(scope, True))

    def signed(crl):
        return crl.sign(key, hashes.SHA256()).public_bytes(serialization.Encoding.DER)

    def check(data, date=20260602, url=uri, ca=False):
        return verify(span(data), Time(date), issuer, subject, span(url), ca)

    good = signed(builder)
    assert check(good) == 0
    assert check(good, 20260531) == OFFLINE
    assert check(good, 20260604) == OFFLINE
    assert check(good, url=uri + b"2") == OFFLINE
    assert check(good, ca=True) == OFFLINE
    assert check(good[:-1]) == OFFLINE
    assert check(good[:-1] + bytes([good[-1] ^ 1])) == OFFLINE
    entry = x509.RevokedCertificateBuilder().serial_number(5).revocation_date(start).build()
    revoked = signed(builder.add_revoked_certificate(entry))
    assert check(revoked) == 0x800B010C
    subject.serial = span(b"\x06")
    assert check(revoked) == 0


if __name__ == "__main__":
    test_signed_crl()
