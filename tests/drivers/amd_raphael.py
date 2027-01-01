#!/usr/bin/env python3
"""The graphics built into AMD's desktop processors (Granite Ridge, 1002:13c0).

    amd_raphael.py --socket /tmp/gpu.sock [--trace file] [--picture out.png]

Served over the vfio-user protocol, for the driver of AMD for Windows: numbers and
ranges of the card, its memory, and the list of its parts as Linux shows it. The
processors for security, clocks and the picture answer, and the engine for copies works,
so the driver starts and moves pictures. There is no part that draws and no monitor. The
order of points within a block is made up, and so is that the card adds to the place of
a large page and does not round it. It proves nothing about real hardware.
"""
import argparse
import collections
import mmap
import os
import select
import socket
import struct
import sys
import time

import amd_raphael_show as show
import amd_tables
from amd_raphael_copy import Copies
from amd_raphael_draw import Drawing
from amd_raphael_monitor import Plugged
from amd_raphael_parts import COMMAND, READY, RUNNING, SHOW_ANSWERED, SHOW_MAIL, Parts
from dead_card import Card
from test_board import board
from i2c_pad import CONFIG, DMA_MAP, INFO, IRQ, READ, REGION, RESET, SET_IRQS, WRITE, answer

MIB = 1 << 20
MEMORY = 2048 * MIB  # the processor sees the start of it
RANGES = {0: (256 * MIB, 0xC), 2: (2 * MIB, 0xC), 4: (256, 1), 5: (512 << 10, 0)}
# Hardware ID, version and register bases of each part
PARTS = [
    (1, (13, 0, 5), (0x16000, 0xDC0000, 0xE00000, 0xE40000, 0x243FC00)),
    (2, (13, 0, 5), (0x16000, 0xDC0000, 0xE00000, 0xE40000, 0x243FC00)), (3, (13, 0, 4), (0x16600, 0x2400C00)),
    (4, (13, 0, 10), (0x16800, 0x16A00, 0x1CC00, 0x440000, 0x2401000, 0x242D400)),
    (5, (13, 0, 4), (0x17400, 0x2401400)), (6, (13, 0, 4), (0x16C00, 0x2401800)), (6, (13, 0, 4), (0x16E00, 0x2401C00)),
    (6, (13, 0, 4), (0x17000, 0x2402000)), (6, (13, 0, 4), (0x17200, 0x2402400)), (6, (13, 0, 4), (0x1B000, 0x242D800)),
    (6, (13, 0, 4), (0x1B200, 0x242DC00)), (11, (10, 3, 6), (0x1260, 0xA000, 0x2402C00)),
    (12, (3, 1, 2), (0x7800, 0x7E00, 0x2403000)), (14, (6, 0, 0), (0x480000, 0x2403800)),
    (24, (7, 0, 1), (0x10000, 0x2406000, 0x4EC0000)), (34, (2, 4, 1), (0x13200, 0x1A000, 0x2408800)),
    (35, (2, 4, 1), (0xC00, 0x13300, 0x2408C00)), (40, (5, 2, 1), (0x10A0, 0x240A000)),
    (41, (5, 2, 0), (0xF20, 0x240A400)), (42, (5, 2, 6), (0x1260, 0xA000, 0x2402C00)),
    (45, (2, 0, 1), (0x1E0, 0x260, 0x280, 0x240B400, 0x2413C00, 0x2416000)),
    (46, (4, 0, 1), (0x7000, 0xC00000, 0x240B800, 0x7C00000, 0x12400000)),
    (48, (7, 1, 0), (0x2C0, 0xB40000, 0x240C000, 0x11000000)),
    (70, (6, 0, 0), (0, 0x14, 0xD20, 0x10400, 0x241B000, 0x4040000)),
    (70, (6, 0, 0), (0, 0x14, 0xD20, 0x10400, 0x241B000, 0x4040000)),
    (108, (7, 3, 0), (0, 0x14, 0xD20, 0x10400, 0x241B000, 0x4040000)), (150, (9, 5, 0), (0x14000, 0x2425800)),
    (150, (9, 5, 0), (0x54000, 0x2425C00)), (255, (13, 0, 5), (0x16000, 0xDC0000, 0xE00000, 0xE40000, 0x243FC00)),
    (271, (3, 1, 5), (0x12, 0xC0, 0x34C0, 0x9000, 0x2403C00)),
]
# One shader engine with one pair of compute units
SHADERS = (1, 1, 0, 1, 2, 1024, 32, 32, 1792, 512, 256, 32, 16, 32, 64, 1, 1, 2, 1,
           2, 1, 2, 2, 16, 1, 32, 16, 1, 128, 2)
# Abilities in the longer part of the configuration: own ones of the maker, second
# link, access control, translation, process numbers, latency, link layer, 16 GT/s
MORE = [(0x100, 0xB, 1), (0x270, 0x19, 1), (0x2A0, 0xD, 1), (0x2B0, 0xF, 1), (0x2D0, 0x1B, 1), (0x320, 0x18, 1),
        (0x400, 0x25, 1), (0x410, 0x26, 1)]
MEMORY_SIZE, BOOT_DONE, LIST_VERSION, INDEX_HIGH = 0xDE3, 0x16061, 0x16A00, 6
SECURE_SYSTEM = 0x16091
# What the real card answered to the start of the driver. The names are those of Linux. Only the offset, the place
# of its memory in that of the computer, is made up: 32 GiB.
MMMC_FB_OFFSET, MMMC_FB_BASE, MMMC_FB_TOP = 0x1A8D7, 0x1A8EC, 0x1A8ED
HDP_NONSURFACE_BASE = 0xF60  # the same place once more, in steps of 256 bytes
IH_STATUS = 0x1162
SEEN = {IH_STATUS: 7, HDP_NONSURFACE_BASE: 0xF4000000, 0xD35: 0x311C13C0, SECURE_SYSTEM: 0x7C0B01, 0xE20: 3, MMMC_FB_OFFSET: 0x800, MMMC_FB_BASE: 0xF400,
        MMMC_FB_TOP: 0xF47F}
# The processor for the clocks: a number of a question goes to MAIL, then ANSWERED is one and RESULT has the answer.
SEEN_FAR = {0x3B30208: 0x9000B, RUNNING: 1}
MAIL, ANSWERED, RESULT, VERSION = 0x3B10508, 0x58984 // 4, 0x58988 // 4, 0x625400
FAR_INDEX, FAR_DATA = 0x14, 0x15  # registers of other parts by their address


class Raphael(Parts, Copies, Drawing, Card):
    def __init__(self, trace=None, watch=False):
        super().__init__(0x1002, 0x13C0, 0)
        self.ranges, self.trace, self.watch = RANGES, trace, watch
        c = self.config
        struct.pack_into("<I", c, 8, 0x030000 << 8 | 0xC1)
        struct.pack_into("<HH", c, 0x2C, *board())
        # Behind power management: a PCI Express endpoint, 16 GT/s and 16 lanes
        c[0x51], c[0x54] = 0x64, 8  # keeps its state when it is switched back on, as the real one
        struct.pack_into("<HHIHHIHH", c, 0x64, 0x0010, 0x0002, 0x8FA1, 0x2810, 0, 0x00400D04, 0, 0x1104)
        # The longer part: each ability names the place of the next one.
        for (at, ident, version), after in zip(MORE, [m[0] for m in MORE[1:]] + [0]):
            struct.pack_into("<I", c, at, ident | version << 16 | after << 20)
        self.config_write(0x10, bytes(24))
        self.fd = os.memfd_create("memory")
        os.ftruncate(self.fd, MEMORY)
        self.memory = mmap.mmap(self.fd, MEMORY)
        numbered = []
        for ident, version, bases in PARTS:
            numbered.append((ident, sum(p[0] == ident for p in numbered), version, bases))
        table = amd_tables.parts_list(numbered, SHADERS[:22], newer=True)
        self.memory[MEMORY - 65536:MEMORY - 65536 + len(table)] = table
        # What the start of the computer has left: the program that starts the security processor is done.
        self.v, self.counts = {MEMORY_SIZE: MEMORY // MIB, BOOT_DONE: 1 << 31, LIST_VERSION: 2, ANSWERED: 1, COMMAND: READY, SHOW_ANSWERED: 1,
                  **SEEN}, collections.Counter()
        self.v.update(show.AT_START)
        self.far = dict(SEEN_FAR)
        self.ram, self.irq, self.plugged = [], None, None
        self.add_engine()
        self.add_queues()

    def read(self, at):
        self.counts[at] += 1
        if at in (1, 0xD, 0xF):  # through a window: memory, or a register by address
            place = self.v.get(at - 1, 0)
            if at != 1 or not place >> 31:
                return self.read(place // 4) if place // 4 not in (1, 0xD, 0xF) else 0
            place = self.v.get(INDEX_HIGH, 0) << 31 | place & 0x7FFFFFFF
            return struct.unpack_from("<I", self.memory, place)[0] if place + 4 <= MEMORY else 0
        if at == FAR_DATA:
            value = self.far.get(self.v.get(FAR_INDEX, 0), 0)
            self.note("fr", self.v.get(FAR_INDEX, 0), value)
            return value
        told = self.plugged.read(at) if self.plugged else None
        return self.v.get(at, 0) if told is None else told

    def write(self, at, value):
        if at in (1, 0xD, 0xF):
            place = self.v.get(at - 1, 0)
            if at != 1 or not place >> 31:
                return self.write(place // 4, value) if place // 4 not in (1, 0xD, 0xF) else None
            place = self.v.get(INDEX_HIGH, 0) << 31 | place & 0x7FFFFFFF
            if place + 4 <= MEMORY:
                struct.pack_into("<I", self.memory, place, value)
            return None
        if at == FAR_DATA:
            place = self.v.get(FAR_INDEX, 0)
            self.note("fw", place, value)
            self.far[place] = value
            if place == SHOW_MAIL:
                self.show_asked(value, VERSION)
            if place == MAIL:
                self.v[ANSWERED] = 1
                if value == 2:
                    self.v[RESULT] = VERSION
                self.asked(value, RESULT)
            return None
        self.v[at] = value
        self.written(at, value)
        self.copy_written(at, value)
        self.queue_written(at, value)
        show.written(self, at, value)
        if self.plugged:
            self.plugged.written(at, value)
        return None

    def note(self, kind, at, value):
        if self.trace:
            print(f"{kind} {at:06x} {value:08x} {time.monotonic():.4f}", file=self.trace)

    def message(self, command, body, fds):
        if command == REGION and struct.unpack_from("<I", body, 8)[0] == 0 and not self.watch:
            return struct.pack("<IIIIQQ", 32, 7, 0, 0, RANGES[0][0], 0), self.fd
        if command == SET_IRQS:
            _, flags, index, _, _ = struct.unpack_from("<IIIII", body)
            if index == 1 and flags & 0x20:
                self.irq = fds[0] if flags & 4 and fds else None
            return b""
        if command == RESET:
            return b""
        if command == DMA_MAP:
            _, _, offset, address, size = struct.unpack_from("<IIQQQ", body)
            if fds:
                self.ram.append((address, size, mmap.mmap(fds[0], size, offset=offset)))
            return b""
        if command not in (READ, WRITE):
            return super().message(command, body, fds)
        at, region, size = struct.unpack_from("<QII", body)
        data = body[16:16 + size]
        if region == 0:
            if self.watch:
                self.note("mr" if command == READ else "mw", at, int.from_bytes((data or self.memory[at:at + 4])[:4], "little"))
            if command == READ:
                return body[:16] + self.memory[at:at + size]
            self.memory[at:at + size] = data
            return body[:16]
        # The ports are the same window again.
        if region in (4, 5):
            if command == READ:
                words = b"".join(self.read(a // 4).to_bytes(4, "little") for a in range(at & ~3, at + size, 4))
                self.note("r", at // 4, int.from_bytes(words[:4], "little"))
                return body[:16] + words[at & 3:][:size]
            for i in range(0, size & ~3, 4):
                value = int.from_bytes(data[i:i + 4], "little")
                self.note("w", (at + i) // 4, value)
                self.write((at + i) // 4, value)
            return body[:16]
        if region == CONFIG:
            self.note("cr" if command == READ else "cw", at, int.from_bytes((data or self.config[at:at + size])[:4], "little"))
        if region == 2:
            if command == WRITE:
                self.note("bell", at // 4, int.from_bytes(data[:4], "little"))
                self.copy_bell(at, int.from_bytes(data, "little"))
                self.queue_bell(at, int.from_bytes(data, "little"))
            return body[:16] + (bytes(size) if command == READ else b"")
        return super().message(command, body, fds)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--socket", required=True)
    p.add_argument("--trace", type=argparse.FileType("w"))
    p.add_argument("--watch", action="store_true", help="also name each access to the memory in the trace, slow")
    p.add_argument("--set", action="append", default=[], metavar="AT:VALUE",
                   help="what a register holds at the start, both in hex, or with c in front a place of the configuration")
    p.add_argument("--monitor", type=int, metavar="NUMBER", help="a DisplayPort monitor is plugged in at this connector, 0 to 4")
    p.add_argument("--picture", help="not there yet, the card shows nothing")
    args = p.parse_args()
    if os.path.exists(args.socket):
        os.unlink(args.socket)
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(args.socket)
    listener.listen(1)
    print("ready", flush=True)
    card = Raphael(args.trace, args.watch)
    for at, value in (pair.split(":") for pair in args.set):
        if at.startswith("c"):  # of the configuration, as c70:00400d04
            struct.pack_into("<I", card.config, int(at[1:], 16), int(value, 16))
        else:
            card.v[int(at, 16)] = int(value, 16)
    if args.monitor is not None:
        card.plugged = Plugged(card, args.monitor)
    connection = listener.accept()[0]
    try:
        # A queue that waits looks again after a moment.
        while not select.select([connection], [], [], 0.002 if card.waiting() else None)[0] or answer(connection, card):
            if card.waiting():
                card.go_on()
    except (EOFError, ConnectionError):
        pass
    if args.trace:
        args.trace.close()
    if card.engine:
        print(card.engine.report(), card.queues_report(), f"{card.sent} interrupts", sep="\n")
    print("most read:", ", ".join(f"{at:x} ({n})" for at, n in card.counts.most_common(16)))


if __name__ == "__main__":
    sys.exit(main())
