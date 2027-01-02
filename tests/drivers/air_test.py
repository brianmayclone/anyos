#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""The modelled network of `air.py` lets a station with the right password in, and no other."""
import hashlib
import hmac
import struct

from cryptography.hazmat.primitives.keywrap import aes_key_unwrap

import air

ME = bytes((2, 1, 2, 3, 4, 5))


def join(password):
    notes = []
    point = air.AccessPoint(notes.append)

    def send(kind, body):
        return point.hear(struct.pack("<HH6s6s6sH", kind, 0, air.BSSID, ME, air.BSSID, 0) + body)
    answer, = send(0xb0, struct.pack("<HHH", 0, 1, 0))
    assert answer[24:30] == bytes((0, 0, 2, 0, 0, 0))
    joined, first = send(0x00, bytes(4))
    assert joined[26:28] == b"\0\0"
    first = first[32:]
    nonce, theirs = bytes(range(50, 82)), first[17:49]
    text = b"Pairwise key expansion\0" + min(ME, air.BSSID) + max(ME, air.BSSID) + min(nonce, theirs) + max(nonce, theirs)
    master = hashlib.pbkdf2_hmac("sha1", password, air.NAME, 4096, 32)
    keys = b"".join(hmac.new(master, text + bytes((i,)), "sha1").digest() for i in range(3))

    def reply(flags, number):
        packet = struct.pack(">BBHBHHQ", 1, 3, 95, 2, flags, 0, number) + nonce + bytes(48) + b"\0\0"
        packet = packet[:81] + hmac.new(keys[:16], packet, "sha1").digest()[:16] + packet[97:]
        return send(0x0108, bytes.fromhex("aaaa03000000888e") + packet)
    third = reply(0x010a, 1)
    if third:
        third = third[0][32:]
        clear = third[:81] + bytes(16) + third[97:]
        assert third[81:97] == hmac.new(keys[:16], clear, "sha1").digest()[:16]
        data = aes_key_unwrap(keys[16:32], third[99:])
        assert data.startswith(bytes((48, len(air.RSN))) + air.RSN) and point.group in data
        assert reply(0x030a, 2) == []
    return point.joined


assert join(air.PASSWORD) and not join(b"another password")
print("PASS the modelled network")
