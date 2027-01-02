# SPDX-License-Identifier: MIT
"""The network that the modelled Wi-Fi cards hear. Nothing is sent by radio."""
import struct

BSSID = bytes((0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0x01))
NAME, CHANNEL = b"anyOS model", 6
RSN = bytes.fromhex("0100000fac040100000fac040100000fac020000")  # WPA2 with a password, CCMP


def part(number, data):
    return bytes((number, len(data))) + data


def beacon(sequence):
    head = struct.pack("<HH6s6s6sH", 0x80, 0, b"\xff" * 6, BSSID, BSSID, sequence << 4 & 0xffff)
    body = struct.pack("<QHH", 1_000_000 + sequence * 102_400, 100, 0x0411)
    return (head + body + part(0, NAME) + part(1, bytes.fromhex("82848b960c121824")) + part(3, bytes((CHANNEL,)))
            + part(5, bytes((0, 1, 0, 0))) + part(48, RSN) + part(50, bytes.fromhex("3048606c")))
