#!/usr/bin/env python3
"""Register model of an Intel Gen9.5 graphics device for driver tests.

    intel_gpu.py --socket /tmp/gpu.sock [--id 9b41] [--trace FILE]
    qemu ... -device '{"driver":"vfio-user-pci","addr":"2.0",
              "socket":{"type":"unix","path":"/tmp/gpu.sock"}}'

A PCI function served over the vfio-user protocol. Registers keep what was
written, and those a driver waits for answer as if the hardware had obeyed. It
draws nothing and runs no commands. At the end it lists the registers that were
read most, which shows where a driver waited in vain. It proves nothing about
real hardware.
"""
import argparse
import array
import collections
import json
import mmap
import os
import socket
import struct
import sys

from i2c_pad import (CONFIG, DMA_MAP, INFO, IRQ, READ, REGION, SET_IRQS, VERSION, WRITE, answer)

MIB = 1 << 20
REGISTERS, GTT = 8 * MIB, 8 * MIB
BARS = {0: REGISTERS + GTT, 2: 256 * MIB, 4: 64}
FORCEWAKE = {0xA278: 0xD84, 0xA188: 0x130044, 0xA270: 0xD88}
ENGINES = {0x2000: "render", 0x22000: "copy", 0x12000: "video", 0x1A000: "enhance"}
# Registers of an engine whose upper half selects the bits to change
MASKED = {0x9C, 0xD0, 0x29C, 0x244, 0xC0, 0x20C0}
PCODE, PCODE_DATA = 0x138124, 0x138128


class Registers:
    def __init__(self):
        self.values = {0x42000: 0xF8000000 >> 0,   # fuses of all power wells are read
                       0x46010: 0, 0x9120: 0x02000000 | 7 << 20}
        self.reads = collections.Counter()

    def read(self, at):
        self.reads[at] += 1
        return self.values.get(at, 0)

    def write(self, at, value):
        v = self.values
        if at in FORCEWAKE:  # upper half selects the bits
            ack = FORCEWAKE[at]
            v[ack] = v.get(ack, 0) & ~(value >> 16) | value & value >> 16
        elif at == PCODE:  # mailbox of the power controller, always content
            v[at] = value & 0x7FFFFF00
            v[PCODE_DATA] = 1
        elif at == 0x941C:  # resets are over at once
            v[at] = 0
        elif at in (0x45400, 0x45404, 0x45408, 0x4540C):  # power wells: request, state
            v[at] = value & 0xAAAAAAAA | (value & 0xAAAAAAAA) >> 1
        elif at in (0x45008, 0x44FE8):  # display buffer
            v[at] = value & ~(1 << 30) | (value >> 31) << 30
        elif at in (0x46010, 0x46014):  # clock generators lock
            v[at] = value & ~(1 << 30) | (value >> 31) << 30
            bit = 0 if at == 0x46010 else 8
            v[0x6C060] = v.get(0x6C060, 0) & ~(1 << bit) | (value >> 31) << bit
        elif at & ~0xFFF in ENGINES and at & 0xFFF in MASKED:
            mask = value >> 16
            new = v.get(at, 0) & ~mask | value & mask
            if at & 0xFFF == 0xD0:  # reset requested: ready for it
                new = new & ~2 | (new & 1) << 1
            elif at & 0xFFF == 0x9C:  # stopped: idle
                new = new & ~0x200 | (new & 0x100) << 1
            v[at] = new
        else:
            v[at] = value


class Graphics:
    """The PCI function"""
    def __init__(self, ident, trace):
        self.trace = trace
        self.registers = Registers()
        self.shared = {}
        for bar, bytes_ in ((0, BARS[0]), (2, BARS[2])):
            fd = os.memfd_create(f"bar{bar}")
            os.ftruncate(fd, bytes_)
            self.shared[bar] = fd
        self.table = mmap.mmap(self.shared[0], BARS[0])
        self.ram = []
        self.irq = self.again = None
        c = bytearray(4096)
        struct.pack_into("<HHHHI", c, 0, 0x8086, ident, 0, 0x10, 0x030000 << 8 | 2)
        self.masks = {0x10: BARS[0], 0x18: BARS[2], 0x20: BARS[4]}
        self.fixed = {0x10: 4, 0x18: 0xC, 0x20: 1}
        for at, flags in self.fixed.items():
            struct.pack_into("<I", c, at, flags)
        struct.pack_into("<HH", c, 0x2C, 0x17AA, 0x22B1)
        c[0x34] = 0x40
        c[0x3D] = 1
        struct.pack_into("<H", c, 0x50, 3 << 6)  # 8 MiB of address table, no reserved memory
        c[0x40:0x4E] = struct.pack("<BBHIIH", 5, 0xD0, 0x80, 0, 0, 0)  # MSI, 64-bit address
        c[0xD0:0xD8] = struct.pack("<BBHHH", 1, 0, 3, 8, 0)  # power management
        self.config = c

    def config_write(self, at, data):
        for i, value in enumerate(data):
            a = at + i
            if a in (4, 5, 0x3C, 0x42, 0xD4, 0xD5) or 0x10 <= a < 0x24 or 0x44 <= a < 0x4E:
                self.config[a] = value
        for a, size in self.masks.items():
            low = struct.unpack_from("<I", self.config, a)[0]
            struct.pack_into("<I", self.config, a, low & ~(size - 1) & 0xFFFFFFFF | self.fixed[a])

    def region_read(self, region, at, size):
        if region == CONFIG:
            return bytes(self.config[at:at + size]).ljust(size, b"\0")
        if region == 0 and at >= REGISTERS:
            return self.table[at:at + size]
        if region != 0:
            return bytes(size)
        data = b"".join(self.registers.read(a).to_bytes(4, "little") for a in range(at & ~3, at + size, 4))
        if self.trace:
            print(f"r {at:06x} {data[at & 3:][:size][::-1].hex()}", file=self.trace)
        return data[at & 3:][:size]

    def region_write(self, region, at, data):
        if region == CONFIG:
            self.config_write(at, data)
        elif region == 0 and at >= REGISTERS:
            self.table[at:at + len(data)] = data
        elif region == 0:
            if self.trace:
                print(f"w {at:06x} {data[::-1].hex()}", file=self.trace)
            if at & 3 or len(data) & 3:  # part of a register
                old = bytearray(self.registers.values.get(at & ~3, 0).to_bytes(4, "little"))
                old[at & 3:(at & 3) + len(data)] = data
                at, data = at & ~3, bytes(old[:4])
            for i in range(0, len(data), 4):
                self.registers.write(at + i, int.from_bytes(data[i:i + 4], "little"))

    def message(self, command, body, fds):
        if command == VERSION:
            caps = {"capabilities": {"max_msg_fds": 8, "max_data_xfer_size": MIB}}
            return struct.pack("<HH", 0, 0) + json.dumps(caps).encode() + b"\0"
        if command == INFO:
            return struct.pack("<IIII", 16, 3, 9, 5)
        if command == REGION:
            index = struct.unpack_from("<I", body, 8)[0]
            size = {**BARS, CONFIG: 4096}.get(index, 0)
            return struct.pack("<IIIIQQ", 32, 3 if size else 0, index, 0, size, 0)
        if command == IRQ:
            index = struct.unpack_from("<I", body, 8)[0]
            return struct.pack("<IIII", 16, 7 if index == 0 else 1, index, int(index < 2))
        if command == SET_IRQS:
            _, flags, index, _, count = struct.unpack_from("<IIIII", body)
            if index == 1 and flags & 0x20:
                self.irq = fds[0] if flags & 4 and fds else None
            return b""
        if command == DMA_MAP:
            _, flags, offset, address, size = struct.unpack_from("<IIQQQ", body)
            if fds:
                self.ram.append((address, size, mmap.mmap(fds[0], size, offset=offset)))
            return b""
        if command in (READ, WRITE):
            at, region, size = struct.unpack_from("<QII", body)
            if command == READ:
                return body[:16] + self.region_read(region, at, size)
            self.region_write(region, at, body[16:16 + size])
            return body[:16]
        return b""


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--id", type=lambda v: int(v, 16), default=0x9B41)
    p.add_argument("--socket", required=True)
    p.add_argument("--trace", type=argparse.FileType("w"))
    args = p.parse_args()
    if os.path.exists(args.socket):
        os.unlink(args.socket)
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(args.socket)
    listener.listen(1)
    print("ready", flush=True)
    device = Graphics(args.id, args.trace)
    connection = listener.accept()[0]
    try:
        while answer(connection, device):
            pass
    except (EOFError, ConnectionError):
        pass
    print("most read:", ", ".join(f"{at:x} ({n})" for at, n in device.registers.reads.most_common(12)))


if __name__ == "__main__":
    sys.exit(main())
