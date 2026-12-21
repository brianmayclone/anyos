"""Remote NDIS personality for the USB Ethernet fixture."""
from struct import pack, unpack_from


def configuration(mps):
    body = bytes([
        9, 4, 0, 0, 1, 0xe0, 1, 3, 0,
        5, 36, 0, 16, 1,
        5, 36, 6, 0, 1,
        7, 5, 131, 3, 16, 0, 8,
        9, 4, 1, 0, 2, 10, 0, 0, 0,
        7, 5, 129, 2, *pack("<H", mps), 0,
        7, 5, 2, 2, *pack("<H", mps), 0,
    ])
    return bytes([9, 2, len(body) + 9, 0, 2, 1, 0, 128, 50]) + body


def command(data, mac):
    kind, length, req = unpack_from('<3I', data)
    assert length == len(data)
    if kind == 2:
        assert data[12:] == pack('<3I', 1, 0, 4096)
        return pack('<13I', 0x80000002, 52, req, 0, 1, 0, 1, 0, 1, 2048, 2, 0, 0)
    if kind == 4:
        oid, = unpack_from('<I', data, 12)
        response = {0x01010102: mac, 0x00010114: bytes(4)}[oid]
        return pack('<6I', 0x80000004, 24 + len(response), req, 0, len(response), 16) + response
    assert kind == 5 and data[12:] == pack('<5I', 0x1010e, 4, 20, 0, 13)
    return pack('<4I', 0x80000005, 16, req, 0)


def packet(ethernet):
    return pack('<4I', 1, 44 + len(ethernet), 36, len(ethernet)) + bytes(28) + ethernet


def unpack_packet(data):
    kind, size, offset, length = unpack_from('<4I', data)
    assert kind == 1 and size == length + 44 and offset == 36
    assert data[size:] in (b'', b'\0')
    return data[44:size]
