#!/usr/bin/env python3
"""A graphics card that is there but does not work, for the way back of its driver.

    dead_card.py --socket /tmp/gpu.sock --card 1002:73bf [--value 0]

A PCI function served over the vfio-user protocol, with the usual address ranges
of its maker. All registers read as ones, like a card that dropped off the bus,
or as --value. It proves nothing about real hardware.
"""
import argparse
import json
import os
import select
import socket
import struct
import sys

from i2c_pad import CONFIG, INFO, IRQ, READ, REGION, VERSION, WRITE, answer

MIB = 1 << 20
RANGES = {0x1002: {0: (256 * MIB, 0xC), 2: (2 * MIB, 0xC), 5: (MIB, 0)},
          0x8086: {0: (16 * MIB, 4), 2: (256 * MIB, 0xC), 4: (64, 1)},
          0x10DE: {0: (16 * MIB, 0), 1: (256 * MIB, 0xC), 3: (32 * MIB, 0xC)}}


class Card:
    def __init__(self, vendor, device, value):
        self.ranges, self.value, self.reads, self.writes = RANGES[vendor], value, 0, 0
        c = bytearray(4096)
        struct.pack_into("<HHHHI", c, 0, vendor, device, 0, 0x10, 0x030000 << 8 | 0xA1)
        struct.pack_into("<HH", c, 0x2C, vendor, device)
        c[0x34], c[0x3D] = 0x40, 1
        c[0x40:0x4E] = struct.pack("<BBHIIH", 5, 0x50, 0x80, 0, 0, 0)  # MSI, 64-bit address
        c[0x50:0x58] = struct.pack("<BBHHH", 1, 0, 3, 0, 0)  # power management
        self.config = c
        self.config_write(0x10, bytes(24))

    def config_write(self, at, data):
        for i, value in enumerate(data):
            if at + i in (4, 5, 0x3C, 0x42, 0x54, 0x55) or 0x10 <= at + i < 0x28 or 0x44 <= at + i < 0x4E:
                self.config[at + i] = value
        low = [struct.unpack_from("<I", self.config, 0x10 + 4 * n)[0] for n in range(6)]
        for n in range(6):
            if n in self.ranges:
                size, flags = self.ranges[n]
                low[n] = low[n] & ~(size - 1) & 0xFFFFFFFF | flags
            elif not (n - 1 in self.ranges and self.ranges[n - 1][1] & 4):  # not the upper half of a range
                low[n] = 0
            struct.pack_into("<I", self.config, 0x10 + 4 * n, low[n])

    def message(self, command, body, fds):
        if command == VERSION:
            caps = {"capabilities": {"max_msg_fds": 8, "max_data_xfer_size": MIB}}
            return struct.pack("<HH", 0, 0) + json.dumps(caps).encode() + b"\0"
        if command == INFO:
            return struct.pack("<IIII", 16, 3, 9, 5)
        if command == REGION:
            index = struct.unpack_from("<I", body, 8)[0]
            size = 4096 if index == CONFIG else self.ranges.get(index, (0, 0))[0]
            return struct.pack("<IIIIQQ", 32, 3 if size else 0, index, 0, size, 0)
        if command == IRQ:
            index = struct.unpack_from("<I", body, 8)[0]
            return struct.pack("<IIII", 16, 7 if index == 0 else 1, index, int(index < 2))
        if command in (READ, WRITE):
            at, region, size = struct.unpack_from("<QII", body)
            if command == WRITE:
                if region == CONFIG:
                    self.config_write(at, body[16:16 + size])
                else:
                    self.writes += 1
                return body[:16]
            if region == CONFIG:
                return body[:16] + bytes(self.config[at:at + size]).ljust(size, b"\0")
            self.reads += 1
            return body[:16] + (self.value.to_bytes(4, "little") * (size // 4 + 2))[at & 3:][:size]
        return b""


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--socket", required=True)
    p.add_argument("--card", required=True, help="vendor:device")
    p.add_argument("--value", type=lambda v: int(v, 16), default=0xFFFFFFFF, help="what every register reads as")
    args = p.parse_args()
    if os.path.exists(args.socket):
        os.unlink(args.socket)
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(args.socket)
    listener.listen(1)
    print("ready", flush=True)
    card = Card(*(int(n, 16) for n in args.card.split(":")), args.value)
    connection = listener.accept()[0]
    try:
        while select.select([connection], [], [])[0] and answer(connection, card):
            pass
    except (EOFError, ConnectionError):
        pass
    print(f"registers: {card.reads} reads, {card.writes} writes, sleep state D{card.config[0x54] & 3}")


if __name__ == "__main__":
    sys.exit(main())
