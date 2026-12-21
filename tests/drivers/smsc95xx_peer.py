"""Isolated LAN9500 register and packet model for asix.py --smsc95xx."""
from struct import pack, unpack_from
from zlib import crc32

from ethernet_peer import CLIENT

DEVICE = bytes.fromhex("12 01 0002 ff 00 01 40 2404 0095 0100 000000 01")


def block(frames):
    data = bytearray()
    for frame in frames:
        data.extend(bytes(-len(data) % 4))
        data.extend(pack('<HHH', 0, len(frame) + 4, 0xcccc))
        data.extend(frame)
        data.extend(pack('<I', crc32(frame)))
    assert len(data) <= 4096
    return data


def unpack_packet(data, mps):
    flags, length = unpack_from('<II', data)
    assert 14 <= length <= 1514 and flags == (0x3000 | length)
    if len(data) < length + 8:
        return None
    assert len(data) == length + 8
    return data[8:]


class Registers:
    def __init__(self, cable):
        self.cable = cable
        self.active = False
        self.factory = {0x108: int.from_bytes(CLIENT[:4], 'little'),
                        0x104: int.from_bytes(CLIENT[4:], 'little')}
        self.reg = {0: 0x95000003, 0x14: 0, 0x114: 0, **self.factory}
        self.phy = {}
        self.reset = False

    def request(self, req, bm, value, index, data):
        assert value == 0
        if bm == 192 and req == 0xa1:
            result = self.reg[index]
            # Require the driver to observe the busy phase before each completion.
            if index == 0x14:
                self.reg[index] &= ~8
            if index == 0x114:
                self.reg[index] &= ~1
            return pack('<I', result)
        if bm != 64 or req != 0xa0:
            return None
        word, = unpack_from('<I', data)
        if index == 0x14 and word == 8:
            self.reset = True
            for addr in self.factory:
                self.reg[addr] = 0
        elif index == 0x114:
            assert self.reset and (self.reg[index] & 1) == 0
            assert word >> 11 == 1 and word & 1
            addr = (word >> 6) & 31
            if word & 2:
                self.phy[addr] = self.reg[0x118]
            else:
                if addr == 1:
                    assert self.phy[0] == 0x1200 and self.phy[4] == 0x1e1
                    self.phy[1] = 0 if self.cable.unplug.is_set() else 0x24
                if addr == 5:
                    # After reconnect the partner advertises only 10 half.
                    self.phy[5] = 0x20 if self.cable.stopped.is_set() else 0x1e1
                self.reg[0x118] = self.phy[addr]
                if addr == 0:
                    self.phy[0] &= ~0x8000
        elif index == 0x100:
            if word:
                assert all(self.reg[k] == v for k, v in self.factory.items())
                assert self.reg[0x10] == 4 and self.reg[0x130] == 0
                assert self.reg[0x14] == 0x1422 and self.reg[0x38] in (8, 64)
                assert not self.cable.unplug.is_set()
                if self.cable.stopped.is_set():
                    assert word == 0x88000c
                    self.cable.restarted.set()
                else:
                    assert word == 0x18000c
            elif self.active and self.cable.unplug.is_set():
                self.cable.stopped.set()
            self.active = bool(word)
        self.reg[index] = word
        return b''
