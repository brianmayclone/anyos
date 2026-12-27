#!/usr/bin/env python3
"""Sign a PE file with keys of our own, below a root that nobody trusts.

foreign_signature.py IN.exe OUT.exe [--expired] [--root ROOT.crt]

The signature is complete and correct: file, signer and chain. Only its root
is not one of the pinned ones, so every check has to refuse the file.
"""
import argparse
from datetime import datetime, timedelta, timezone
from hashlib import sha256
from pathlib import Path
import struct

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding, rsa
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID


def der(tag, *parts):
    body = b"".join(parts)
    size = len(body)
    if size < 128:
        return bytes([tag, size]) + body
    length = size.to_bytes((size.bit_length() + 7) // 8, "big")
    return bytes([tag, 128 | len(length)]) + length + body


def oid(text):
    first, second, *rest = map(int, text.split("."))
    out = bytes([first * 40 + second])
    for n in rest:
        part = [n & 127]
        while n := n >> 7:
            part.insert(0, n & 127 | 128)
        out += bytes(part)
    return der(6, out)


NULL = der(5)
SHA256 = der(0x30, oid("2.16.840.1.101.3.4.2.1"), NULL)
RSA = der(0x30, oid("1.2.840.113549.1.1.1"), NULL)
INDIRECT = oid("1.3.6.1.4.1.311.2.1.4")


def certificates(expired):
    now = datetime.now(timezone.utc)
    names = [x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, f"anyOS test {n}")])
             for n in ("root", "authority", "signer")]
    keys = [rsa.generate_private_key(public_exponent=65537, key_size=2048) for _ in names]
    made = []
    for i, name in enumerate(names):
        above = max(i - 1, 0)
        end = now - timedelta(days=30) if expired and i == 2 else now + timedelta(days=300)
        use = {k: False for k in ("content_commitment", "key_encipherment", "data_encipherment", "key_agreement",
                                  "encipher_only", "decipher_only")}
        cert = (x509.CertificateBuilder().subject_name(name).issuer_name(names[above])
                .public_key(keys[i].public_key()).serial_number(x509.random_serial_number())
                .not_valid_before(now - timedelta(days=400)).not_valid_after(end)
                .add_extension(x509.BasicConstraints(ca=i < 2, path_length=None), True)
                .add_extension(x509.KeyUsage(digital_signature=i == 2, key_cert_sign=i < 2, crl_sign=i < 2, **use), True)
                .add_extension(x509.SubjectKeyIdentifier.from_public_key(keys[i].public_key()), False)
                .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(keys[above].public_key()), False))
        if i:
            cert = cert.add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.CODE_SIGNING]), False)
        made.append(cert.sign(keys[above], hashes.SHA256()))
    return made, keys[2]


def sign(image, expired=False):
    """The signed image and the root's certificate in DER form"""
    data = bytearray(image)
    data += bytes(-len(data) % 8)
    pe = struct.unpack_from("<I", data, 60)[0]
    checksum = pe + 24 + 64
    entry = pe + 24 + (128 if data[pe + 24:pe + 26] == b"\x0b\x01" else 144)
    if struct.unpack_from("<II", data, entry) != (0, 0):
        raise ValueError("the image is signed already")
    digest = sha256(data[:checksum] + data[checksum + 4:entry] + data[entry + 8:]).digest()
    link = der(0xa0, der(0xa2, der(0x80)))
    content = (der(0x30, oid("1.3.6.1.4.1.311.2.1.15"), der(0x30, der(3, b"\0"), link)) +
               der(0x30, SHA256, der(4, digest)))
    certs, key = certificates(expired)
    attributes = b"".join(sorted([
        der(0x30, oid("1.2.840.113549.1.9.3"), der(0x31, INDIRECT)),
        der(0x30, oid("1.2.840.113549.1.9.4"), der(0x31, der(4, sha256(content).digest()))),
        der(0x30, oid("1.3.6.1.4.1.311.2.1.12"), der(0x31, der(0x30))),
    ]))
    signature = key.sign(der(0x31, attributes), padding.PKCS1v15(), hashes.SHA256())
    serial = certs[2].serial_number
    signer = der(0x30, der(2, b"\1"),
                 der(0x30, certs[2].issuer.public_bytes(), der(2, serial.to_bytes(serial.bit_length() // 8 + 1, "big"))),
                 SHA256, der(0xa0, attributes), RSA, der(4, signature))
    bag = b"".join(x.public_bytes(serialization.Encoding.DER) for x in certs)
    message = der(0x30, oid("1.2.840.113549.1.7.2"), der(0xa0, der(
        0x30, der(2, b"\1"), der(0x31, SHA256), der(0x30, INDIRECT, der(0xa0, der(0x30, content))),
        der(0xa0, bag), der(0x31, signer))))
    message += bytes(-len(message) % 8)
    struct.pack_into("<II", data, entry, len(data), len(message) + 8)
    data += struct.pack("<IHH", len(message) + 8, 0x200, 2) + message
    return bytes(data), certs[0].public_bytes(serialization.Encoding.DER)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--expired", action="store_true")
    parser.add_argument("--root", type=Path)
    args = parser.parse_args()
    signed, root = sign(args.image.read_bytes(), args.expired)
    args.out.write_bytes(signed)
    if args.root:
        args.root.write_bytes(root)
