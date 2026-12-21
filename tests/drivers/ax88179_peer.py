"""AX88179 vendor register and aggregate model for the isolated USB fixture."""
from struct import pack, unpack_from

from ethernet_peer import CLIENT

DEVICE = bytes.fromhex("12 01 0002 ff ff 00 40 950b 9017 0100 000000 01")


def block(frames):
    data, descriptors = bytearray(), bytearray()
    for frame in frames:
        data.extend(b'\0\0' + frame)
        data.extend(bytes(-len(data) % 8))
        descriptors.extend(pack('<II', (len(frame) + 2) << 16, 1 << 31))
    return data + descriptors + pack('<IHH', 0, len(frames) * 2, len(data))


def unpack_packet(data, mps):
    length, flags = unpack_from('<II', data)
    assert 14 <= length <= 1514
    assert flags == (0 if (length + 8) % mps else 0x80008000)
    if len(data) < length + 8:
        return None
    assert len(data) == length + 8
    return data[8:]


class Registers:
    def __init__(self, cable):
        self.cable = cable
        self.power = []
        self.autoneg = {}
        self.active = False
        self.fifo_busy = True
        self.aggregate = False

    def request(self, req, bm, value, index, data):
        if bm == 192:
            if (req, value, index) == (1, 16, 6):
                assert self.power == [0, 32, 3]
                return CLIENT
            if (req, value, index) == (2, 3, 17):
                assert self.autoneg == {4: 0x1e1, 9: 0x200, 0: 0x1200}
                return pack('<H', 0 if self.cable.unplug.is_set() else 0xa400)
            if (req, value, index) == (129, 140, 0):
                result = 1 << 30 if self.fifo_busy else 0
                self.fifo_busy = False
                return pack('<I', result)
        if bm == 64:
            if req == 2:
                assert value == 3 and len(data) == 2
                self.autoneg[index] = int.from_bytes(data, 'little')
                return b''
            assert req == 1 and index == len(data)
            if value in (38, 51):
                self.power.append(int.from_bytes(data, 'little'))
            elif value == 46:
                assert len(data) == 5 and data[3] == 2
                self.aggregate = True
            elif value == 34:
                medium = int.from_bytes(data, 'little')
                if medium:
                    assert medium == 0x10b and self.aggregate and not self.fifo_busy
                    if self.cable.stopped.is_set():
                        self.cable.restarted.set()
                elif self.active and self.cable.unplug.is_set():
                    self.cable.stopped.set()
                self.active = bool(medium)
            return b''
        return None
