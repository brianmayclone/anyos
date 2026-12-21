# SPDX-License-Identifier: MIT
"""Generate stored, MSZIP and LZX cabinet fixtures."""
from struct import pack
import zlib


def block(data, dictionary=None):
    packed = data
    if dictionary is not None:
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
# Reuse the same file and folder boundaries with no compression.
stored = block(first) + block(second)
print("#ifdef _M_IX86")
plain = header[:8] + pack("<I", offset + len(stored)) + header[12:]
plain += pack("<IHH", offset, 2, 0) + entry + stored
print("static const unsigned char stored_cab[] = {", ",".join(map(str, plain)), "};")
print("#endif")



def lzx_record(bits):
    # The first bit of each little-endian 16-bit word is the high bit.
    bits += '0' * (-len(bits) % 16)
    raw = b''.join(pack('<H', int(bits[i:i+16], 2)) for i in range(0, len(bits), 16))
    return raw


def lengths(values):
    # Four two-bit pretree codes encode deltas from an all-zero previous tree.
    symbols = [0, 8, 15, 16]
    return (''.join('0010' if i in symbols else '0000' for i in range(20))
            + ''.join(f'{symbols.index(-n % 17):02b}' for n in values))


def lzx_archive(aligned):
    # A single compressed block spans two cabinet frames. The first 256
    # bytes are literals, then a distance of 256 becomes repeated offset R0.
    # Both match codes have length two, all 256 literals have length nine.
    stream = '0' + ('010' if aligned else '001') + f'{33792:024b}'
    if aligned:
        stream += '011' * 8
    stream += lengths([9] * 256)
    matches = [0] * (36 * 8)
    matches[7] = matches[16 * 8 + 7] = 2
    stream += lengths(matches)
    stream += lengths([0] * 246 + [1, 1, 0])
    stream += ''.join(f'{256 + n:09b}' for n in range(256))
    stream += '01' + '1' + '0000010' + '001' * 126
    payload = b''
    for frame, size in [(stream, 32768), ('001' * 4, 1024)]:
        compressed = lzx_record(frame)
        payload += pack('<IHH', 0, len(compressed), size) + compressed
    return (pack('<4sIIIIIBBHHHHH', b'MSCF', 0, offset + len(payload), 0, 44, 0, 3, 1, 1, 1, 0, 7, 0)
            + pack('<IHH', offset, 2, 0x1203) + entry + payload)


for method in (0, 1):
    print(f'static unsigned char lzx{method}[] = {{', ','.join(map(str, lzx_archive(method))), '};')
