# SPDX-License-Identifier: MIT
"""Generate a small two-block MSZIP fixture with a cross-block reference."""
from struct import pack
import zlib


def block(data, dictionary):
    encoder = zlib.compressobj(9, wbits=-15, zdict=dictionary)
    packed = b"CK" + encoder.compress(data) + encoder.flush()
    payload = pack("<HH", len(packed), len(data)) + packed
    # The final partial word uses the reverse byte order.
    checksum = 0
    for pos in range(0, len(payload), 4):
        word = payload[pos:pos + 4]
        checksum ^= int.from_bytes(word, "little" if len(word) == 4 else "big")
    return pack("<I", checksum) + payload


first = bytes(range(256)) * 128
second = first[-1024:]
blocks = block(first, b"") + block(second, first)
entry = pack("<IIHHHH", len(first + second), 0, 0, 0, 0, 0) + b"test.bin\0"
offset = 36 + 8 + len(entry)
header = pack("<4sIIIIIBBHHHHH", b"MSCF", 0, offset + len(blocks), 0, 44, 0, 3, 1, 1, 1, 0, 7, 0)
archive = header + pack("<IHH", offset, 2, 1) + entry + blocks
print("static unsigned char cabinet[] = {", ",".join(map(str, archive)), "};")
