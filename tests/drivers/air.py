# SPDX-License-Identifier: MIT
"""The network that the modelled Wi-Fi cards hear and join. Nothing is sent by radio."""
import hashlib
import hmac
import os
import struct

BSSID = bytes((0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0x01))
NAME, PASSWORD, CHANNEL = b"anyOS model", b"model password", 6
RSN = bytes.fromhex("0100000fac040100000fac040100000fac020000")  # WPA2 with a password, CCMP
MIXED = os.environ.get("AIR") == "mixed"  # also WPA3, and management frames may be protected
if MIXED:
    RSN = bytes.fromhex("0100000fac040100000fac040200000fac02000fac0880000000000fac06")


def part(number, data):
    return bytes((number, len(data))) + data


def beacon(sequence):
    head = struct.pack("<HH6s6s6sH", 0x80, 0, b"\xff" * 6, BSSID, BSSID, sequence << 4 & 0xffff)
    body = struct.pack("<QHH", 1_000_000 + sequence * 102_400, 100, 0x0411)
    return (head + body + part(0, NAME) + part(1, bytes.fromhex("82848b960c121824")) + part(3, bytes((CHANNEL,)))
            + part(5, bytes((0, 1, 0, 0))) + part(48, RSN) + part(50, bytes.fromhex("3048606c")))


class AccessPoint:
    """Answers what a station sends. The card stands for the encryption, so frames stay readable."""

    def __init__(self, log):
        self.log, self.sequence, self.joined = log, 100, False
        self.nonce, self.group = bytes(range(32)), bytes(range(16))
        self.master = hashlib.pbkdf2_hmac("sha1", PASSWORD, NAME, 4096, 32)
        self.keys, self.counter = None, 0

    def frame(self, kind, station, body):
        self.sequence += 1
        return struct.pack("<HH6s6s6sH", kind, 0, station, BSSID, BSSID, self.sequence << 4 & 0xffff) + body

    def hear(self, frame, ethernet=False):
        """The frames that answer this one"""
        if ethernet:
            return self.login(frame[6:12], frame[14:]) if frame[12:14] == b"\x88\x8e" else []
        kind, station = frame[0] & 0xfc, frame[10:16]
        if kind == 0x40:
            return [self.frame(0x50, station, beacon(self.sequence)[24:])]
        if kind == 0xb0:
            self.log("AIR authentication")
            return [self.frame(0xb0, station, struct.pack("<HHH", 0, 2, 0))]
        if kind in (0x00, 0x20):
            self.log(f"AIR association, {len(frame)} bytes: {frame[24:].hex()}")
            rates = part(1, bytes.fromhex("82848b960c121824")) + part(50, bytes.fromhex("3048606c"))
            self.counter = 1
            return [self.frame(0x10, station, struct.pack("<HHH", 0x0411, 0, 0xc001) + rates),
                    self.packet(station, self.message(0x008a))]
        if kind in (0xa0, 0xc0):
            self.log(f"AIR the station leaves, reason {struct.unpack_from('<H', frame, 24)[0]}")
            self.joined = False
        if kind & 0x0c == 8 and not kind & 0x40:
            head = 26 if kind & 0x80 else 24
            if frame[head + 6:head + 8] == b"\x88\x8e":
                return self.login(station, frame[head + 8:])
        return []

    def packet(self, station, payload):
        return self.frame(0x0208, station, bytes.fromhex("aaaa03000000888e") + payload)

    def message(self, flags, data=b""):
        body = (struct.pack(">BHHQ", 2, flags, 16, self.counter) + self.nonce + bytes(16 + 8 + 8 + 16)
                + struct.pack(">H", len(data)) + data)
        packet = struct.pack(">BBH", 2, 3, len(body)) + body
        return self.signed(packet) if flags & 0x100 else packet

    def signed(self, packet):
        clear = packet[:81] + bytes(16) + packet[97:]
        return clear[:81] + hmac.new(self.keys[:16], clear, "sha1").digest()[:16] + clear[97:]

    def login(self, station, packet):
        flags, = struct.unpack_from(">H", packet, 5)
        packet = packet[:4 + struct.unpack_from(">H", packet, 2)[0]]
        if not flags & 0x200:  # the second message brings the number of the station
            other = packet[17:49]
            text = b"Pairwise key expansion\0" + min(station, BSSID) + max(station, BSSID)
            text += min(self.nonce, other) + max(self.nonce, other)
            self.keys = b"".join(hmac.new(self.master, text + bytes((i,)), "sha1").digest() for i in range(3))[:48]
        if self.signed(packet) != packet:
            self.log("AIR message of the login with a wrong signature")
            return []
        self.log(f"AIR message {4 if flags & 0x200 else 2} of the login is right")
        if flags & 0x200:
            self.joined = True
            return []
        from cryptography.hazmat.primitives.keywrap import aes_key_wrap
        data = part(48, RSN) + part(0xdd, bytes.fromhex("000fac010100") + self.group)
        if MIXED:
            data += part(0xdd, bytes.fromhex("000fac090400000000000000") + self.group[::-1])
        data += b"\xdd" + bytes(-len(data) % 8 - 1) if len(data) % 8 else b""
        self.counter += 1
        return [self.packet(station, self.message(0x13ca, aes_key_wrap(self.keys[16:32], data)))]
