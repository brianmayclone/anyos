#!/usr/bin/env python3
"""Register model of an Intel Gen9 or Gen9.5 graphics device for driver tests.

    intel_gpu.py --socket /tmp/gpu.sock [--id 9b41] [--trace FILE] [--picture FILE.png] [--panel]
    qemu ... -device '{"driver":"vfio-user-pci","addr":"2.0",
              "socket":{"type":"unix","path":"/tmp/gpu.sock"}}'

A PCI function served over the vfio-user protocol. Registers keep what was
written, and those a driver waits for answer as if the hardware had obeyed. A
DisplayPort monitor with 1920x1080 is attached to port B, with --panel it is the
built-in display of a notebook at port A instead. Screens that are on
count frames and raise interrupts. At the end it saves the
picture that the first screen shows, read through the address table of the
device, and lists the registers that were read most, which shows where a driver
waited in vain. Commands are run by intel_commands.py. Both need guest memory from a shared memory backend. It
proves nothing about real hardware.
"""
import argparse
import array
import collections
import json
import mmap
import os
import select
import signal
import socket
import struct
import sys
import time
import zlib

from desktop_frame import compare
from intel_guc import GuC
from intel_panel import backlight_enabled, edp_pipe
from intel_commands import ENGINES, Engine, Fault
from i2c_pad import CONFIG, DMA_MAP, INFO, IRQ, READ, REGION, RESET, SET_IRQS, VERSION, WRITE, answer
from test_board import board

MIB = 1 << 20
REGISTERS, GTT = 8 * MIB, 8 * MIB
STOLEN = 0x70_0000_0000  # address of the memory behind the firmware's picture
RESERVED, RESERVED_BYTES = 0xB000_0000, 64 << 20  # memory a real firmware sets aside, as the registers name it
BARS = {0: REGISTERS + GTT, 2: 256 * MIB, 4: 64}
FORCEWAKE = {0xA278: 0xD84, 0xA188: 0x130044, 0xA270: 0xD88}
# Registers of an engine whose upper half selects the bits to change
MASKED = {0x9C, 0xD0, 0x29C, 0x244, 0xC0, 0x20C0}
PCODE, PCODE_DATA = 0x138124, 0x138128
# Helper processors, by the names in intel_guc_reg.h of Linux. The GuC uses
# the shared command transport and work queue. No firmware is executed.
GUC_STATUS, GUC_MESSAGE, GUC_LOAD, GUC_TRIGGER, HUC_STATUS = 0xC000, 0xC180, 0xC314, 0xC4C8, 0xD3B0


PIPES = (0x70000, 0x71000, 0x72000)
CLOCKS = {0x46010: 0, 0x46014: 8, 0x46040: 16, 0x46060: 24}  # generator: its lock bit
FLIP_DONE, VBLANK = 8, 1


def edid(small=False):
    """Prefers 1920x1080 at 60 Hz, shows 1920x1200, 1280x1024, 1024x768 and 800x600 too.
    small: prefers 1280x1024 instead and has nothing larger."""
    e = bytearray(128)
    e[:8] = bytes([0, 255, 255, 255, 255, 255, 255, 0])
    e[8:20] = struct.pack(">H", 1 << 10 | 14 << 5 | 25) + bytes([1, 0, 1, 0, 0, 0, 1, 36, 1, 4])
    e[20:25] = bytes([0xA5, 52, 29, 120, 0x06])
    e[25:35] = bytes.fromhex("ee91a3544c99260f5054")
    e[35:37] = bytes([0x21, 0x08])
    e[38:54] = bytes.fromhex("d1008180") + b"\1" * 12
    e[54:72] = bytes.fromhex("023a801871382d40582c450008222100001e")
    if small:
        e[12:16] = struct.pack("<I", 2)  # another one, by its serial number
        e[38:42] = bytes.fromhex("8180") + b"\1" * 2
        e[54:72] = bytes.fromhex("302a009851002a403070130008222100001e")
    e[72:90] = bytes([0, 0, 0, 0xFC, 0]) + b"anyOS model\n".ljust(13)
    e[90:108] = bytes([0, 0, 0, 0xFD, 0, 50, 75, 30, 90, 17, 0]) + b"\n".ljust(7)
    e[108:126] = bytes([0, 0, 0, 0x10]) + bytes(14)
    e[127] = -sum(e) & 255
    return bytes(e)


def save(path, data, stride, width, height):
    """Writes blue, green, red, unused as a PNG file"""
    rows = b""
    for y in range(height):
        row = data[y * stride:y * stride + 4 * width]
        rgb = bytearray(3 * width)
        rgb[0::3], rgb[1::3], rgb[2::3] = row[2::4], row[1::4], row[0::4]
        rows += b"\0" + rgb

    def chunk(name, body):
        return struct.pack(">I", len(body)) + name + body + struct.pack(">I", zlib.crc32(name + body))
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


class Monitor:
    """DisplayPort sink on the AUX channel"""
    def __init__(self, panel):
        self.memory = bytearray(0x800)
        self.memory[0:16] = bytes([0x12, 0x0A, 0x84, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        self.memory[0x200:0x208] = bytes([1, 0, 0x77, 0x77, 1, 1, 0, 0])  # link trained
        self.memory[0x600] = 1
        if panel:
            self.memory[0x0D] = 1  # embedded DisplayPort, other reset of the scrambler
            self.memory[0x700] = 2  # version 1.3
        self.edid, self.offset = edid(), 0

    def transfer(self, request):
        """One request, returns the reply"""
        command, address = request[0] >> 4, (request[0] & 15) << 16 | request[1] << 8 | request[2]
        size = request[3] + 1 if len(request) > 3 else 0
        if command == 9:
            return b"\0" + bytes(self.memory[address:address + size]).ljust(size, b"\0")
        if command == 8:
            if address + size <= len(self.memory) and not 0x200 <= address < 0x208:
                self.memory[address:address + size] = request[4:4 + size]
            return b"\0"
        if address != 0x50:
            return b"\x40"  # nobody at this I2C address
        if command & 3 == 1:
            data = (self.edid * 2)[self.offset:self.offset + size]
            self.offset = (self.offset + size) % 128
            return b"\0" + data
        if size and len(request) > 4:
            self.offset = request[4] % 128
        return b"\0"


class Registers:
    def __init__(self, panel, unplugged=False):
        self.values = {0x42000: 0xFE000000,  # fuses of all power wells are read
                       0x9120: 0x02000000 | 7 << 20,
                       0xC4000: 0 if panel or unplugged else 1 << 21,  # port B is plugged in
                       0x64000: 0x91 if panel else 0x90,  # port A: display found, idle, four lanes
                       0xC2014: 1 << 2 | 1 << 1 | 1}
        self.guc = None
        self.reads = collections.Counter()
        self.monitor, self.port = Monitor(panel), 0x64010 if panel else 0x64110
        self.latched, self.programmed = {}, {}
        self.started, self.frames, self.flips = {}, {}, set()
        self.engines, self.dark, self.fault, self.waited = {}, 0, None, 0
        self.again = {}  # causes that came once more before they were cleared

    def pending(self):
        """Causes for the main interrupt register"""
        v = self.values
        bits = 0
        for at, shift, first in ((0x44300, 0, 0), (0x44300, 16, 1), (0x44310, 0, 2), (0x44330, 0, 6)):
            bits |= (v.get(at + 8, 0) & v.get(at + 12, 0) & 0xFFFF << shift != 0) << first
        for n in range(3):
            bits |= (v.get(0x44408 + 16 * n, 0) & v.get(0x4440C + 16 * n, 0) != 0) << 16 + n
        bits |= (v.get(0x44448, 0) & v.get(0x4444C, 0) != 0) << 20
        bits |= (v.get(0xC4008, 0) & v.get(0xC400C, 0) != 0) << 23
        return bits

    def firmware(self, control):
        """A picture of 1024x768 on the first screen, as after a UEFI start"""
        self.values |= {0x70008: 3 << 30, 0x7F008: 3 << 30, 0x6001C: 1023 << 16 | 767, 0x70180: control,
                        0x70188: 4096 // 64, 0x70190: 767 << 16 | 1023, 0x40E0: 0x00020107, 0x40E4: 0x37271707,
                        0x2209C: 0x200, 0xCC00: 0x3B,
                        0x7027C: 891 << 16, 0x70240: 1 << 31 | 60}  # the plane has the whole display buffer
        self.started[PIPES[0]], self.frames[PIPES[0]] = time.monotonic(), 0

    def firmware_panel(self, joined):
        """Connect the existing firmware plane to the internal display."""
        # Gen9 i915_reg.h: eDP input A, DP SST, 8 bpc, four lanes on DDI A.
        # Leave the separate transcoder A off. Do not write a surface here:
        # the firmware image must never count as a guest flip.
        enable, lanes = 1 << 31, (4 - 1) << 1
        self.write(0x6F400, enable | 2 << 24 | lanes)
        self.write(0x64000, enable | lanes | 0x11)
        self.write(0xC7204, 7)  # panel power, reset and backlight enable
        self.write(0xC8250, enable)
        # Synthetic PWM period, same 40% level as a restored panel.
        self.write(0xC8254, 1000 << 16 | 400 if joined else 1000)
        if not joined:
            self.write(0xC8258, 400)

    def light(self, values, joined):
        """The screen is on, as a firmware leaves it: what the driver itself had
        set up in an earlier run, without its pointer and interrupts."""
        self.values |= {at: v for at, v in values.items()
                        if (0x40000 <= at < 0x90000 or 0xC4000 <= at < 0xD0000) and not 0x44000 <= at < 0x44800
                        and at & ~0xFFF not in self.engines}
        most, _ = brightness(self.values, joined)  # brightness: 40%
        if joined:
            self.values[0xC8254] = most << 16 | most * 2 // 5
        else:
            self.values[0xC8258] = most * 2 // 5
        for pipe in PIPES:
            self.values[pipe + 0x80] = 0
            if self.values.get(pipe + 0x180, 0) >> 31:
                self.values[pipe + 0x19C] = self.values[pipe + 0x1AC] = 0
                self.started[pipe], self.frames[pipe] = time.monotonic(), 0

    def plug(self):
        """Somebody connects the monitor to port B now."""
        v = self.values
        v[0xC4000] = v.get(0xC4000, 0) | 1 << 21
        v[0xC4030] = v.get(0xC4030, 0) | 2  # a long pulse
        v[0xC4008] = v.get(0xC4008, 0) | 1 << 21 & ~v.get(0xC4004, 0)

    def tick(self):
        """Start of a new frame on each screen that is on"""
        v = self.values
        for n, pipe in enumerate(PIPES):
            if pipe not in self.started:
                continue
            frame = int((time.monotonic() - self.started[pipe]) * 60)
            if frame == self.frames[pipe]:
                continue
            self.frames[pipe] = frame
            events = VBLANK
            v[pipe + 0xAC] = v.get(pipe + 0x84, 0)  # address of the pointer
            if pipe in self.flips:
                self.flips.discard(pipe)
                v[pipe + 0x1AC] = v.get(pipe + 0x19C, 0)
                self.latched[pipe] = tuple(v.get(pipe + at, 0) for at in (0x180, 0x190, 0x188, 0x18C, 0x1A4))
                events |= FLIP_DONE
            v[0x44408 + 16 * n] = v.get(0x44408 + 16 * n, 0) | events & ~v.get(0x44404 + 16 * n, 0)

    def read(self, at):
        self.reads[at] += 1
        if self.fault == "gone":
            return 0xFFFFFFFF
        v = self.values
        pipe = at & ~0xFFF
        if pipe in self.started and at - pipe in (0, 0x40):
            t = (time.monotonic() - self.started[pipe]) * 60
            return int(t % 1 * 1125) if at == pipe else int(t)
        if at & ~0xFFF in self.engines and at & 0xFFF == 0x3A0:
            engine = self.engines[at & ~0xFFF]
            return engine.read_index << 8 | engine.write_index
        if at & ~0xFFF in self.engines and at & 0xFFF in (0x358, 0x35C):  # clock of the engine with 12 MHz
            ticks = int(time.monotonic() * 12e6) & (1 << 36) - 1
            return ticks >> 32 if at & 4 else ticks & 0xFFFFFFFF
        if at == 0x44200:
            return v.get(at, 0) & 1 << 31 | self.pending()
        if at - pipe == 0x1AC and self.reads[at] % 2:  # seen on a ThinkPad P15s, may come and go
            return v.get(at, 0) | 0x20
        return v.get(at, 0)

    def write(self, at, value):
        v = self.values
        if at in FORCEWAKE:  # upper half selects the bits
            ack = FORCEWAKE[at]
            v[ack] = v.get(ack, 0) & ~(value >> 16) | value & value >> 16
        elif at == PCODE:  # mailbox of the power controller, always content
            v[at] = value & 0x7FFFFF00
            v[PCODE_DATA] = 1
        elif at == 0x941C:  # resets are over at once
            for engine in self.engines.values():
                engine.reset()
            v[at] = 0
            self.guc = None
            v[GUC_STATUS] = 1
        elif at == GUC_LOAD:  # upper half selects the bits, the copy is over at once
            v[at] = (v.get(at, 0) & ~(value >> 16) | value & value >> 16) & 0xFFFE
            if value & 1 and value & 1 << 4:  # the program of the GuC: good signature, ready
                self.guc = GuC(v.get(GUC_MESSAGE + 4, 0))
                v[GUC_STATUS] = 2 << 30 | 1 << 16 | 0xF0 << 8
            elif value & 1 and value & 1 << 9:  # the one of the HuC
                v[HUC_STATUS] = v.get(HUC_STATUS, 0) | 1 << 7
        elif at == GUC_TRIGGER and value & 1:  # register request or transport notification
            words = [v.get(GUC_MESSAGE + 4 * i, 0) for i in range(4)]
            if self.guc:
                self.guc.request(self.engines[0x2000], words)
            v[GUC_MESSAGE] = 0xF0000000
        elif at & ~0xFFF in self.engines and at & 0xFFF == 0x230:
            self.engines[at & ~0xFFF].submit(value)
        elif at & ~0xFFF in self.engines and at & 0xFFF == 0x3A0:  # event ring
            engine = self.engines[at & ~0xFFF]
            if value >> 16 & 7:
                engine.write_index = value & 7
            if value >> 24 & 7:
                engine.read_index = value >> 8 & 7
        elif at in (0x45400, 0x45404, 0x45408, 0x4540C):  # power wells: request, state
            v[at] = value & 0xAAAAAAAA | (value & 0xAAAAAAAA) >> 1
        elif at in (0x45008, 0x44FE8):  # display buffer
            v[at] = value & ~(1 << 30) | (value >> 31) << 30
        elif at in CLOCKS:  # clock generators lock
            v[at] = value & ~(1 << 30) | (value >> 31) << 30
            v[0x6C060] = v.get(0x6C060, 0) & ~(1 << CLOCKS[at]) | (value >> 31) << CLOCKS[at]
        elif at in (0x44308, 0x44318, 0x44328, 0x44338, 0x44408, 0x44418, 0x44428, 0x44448, 0x44468,
                    0x444E8, 0xC4008, 0x64838):  # interrupt causes, ones clear
            v[at] = v.get(at, 0) & ~value | self.again.get(at, 0) & value
            self.again[at] = self.again.get(at, 0) & ~value
        elif at in (0xC4000, 0x9120, 0x42000) or 0x4260 <= at <= 0x4270:  # fixed, or done at once
            pass
        elif 0x64000 <= at < 0x64500 and at & 0xFF == 0x10:
            self.auxiliary(at, value)
        elif 0x64000 <= at < 0x64500 and at & 0xFF == 0:  # port: idle while off
            v[at] = value & ~0x80 | (~value >> 31 & 1) << 7
        elif 0x64000 <= at < 0x64500 and at & 0xFF == 0x40:
            v[at] = value
            v[at + 4] = 1 << 25  # idle pattern sent
        elif at == 0xC7204:  # power of the panel, on and off at once
            v[at] = value
            v[0xC7200] = 1 << 31 | 8 if value & 1 else 0
        elif at == 0xC5104:  # I2C of the ports: nobody answers
            v[at] = value
            v[0xC5108] = 0 if value >> 31 else 0x400 if value >> 30 else 0
        elif at in (p + 8 for p in PIPES) or at == 0x7F008:
            v[at] = value & ~(1 << 30) | (value >> 31) << 30
            pipe = at - 8
            if at == 0x7F008:  # built-in display, fed by any pipe
                pipe = edp_pipe(v.get(0x6F400, 0), PIPES)
                if pipe is None:
                    return
            if value >> 31 and pipe not in self.started:
                self.started[pipe], self.frames[pipe] = time.monotonic(), 0
            elif not value >> 31:
                self.latched.pop(pipe, None)
                if self.started.pop(pipe, None) is not None:
                    # A queued surface did not reach a frame before shutdown.
                    # Only a new request can complete on the next start.
                    self.flips.discard(pipe)
                    self.dark += 1
        elif at in (p + 0x1AC for p in PIPES):
            return  # the live surface changes only at a frame boundary
        elif at in (p + 0x19C for p in PIPES):
            v[at] = value
            self.programmed[at - 0x19C] = object()
            self.flips.add(at - 0x19C)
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

    def auxiliary(self, at, value):
        v = self.values
        if not value >> 31:
            v[at] = v.get(at, 0) & ~(value & 0x72000000) & 0xFFF00000 | value & 0xFFFFF
            return
        if self.fault == "slow" and self.waited < 25:
            self.waited += 1
            time.sleep(1.6)
        if at != self.port or self.fault == "deaf":  # no monitor
            v[at] = value & 0x7FFFFFFF & ~(1 << 25) | 3 << 28 & ~(1 << 29) | 1 << 30
            return
        size = value >> 20 & 31
        words = b"".join(v.get(at + 4 + 4 * i, 0).to_bytes(4, "big") for i in range(5))
        reply = self.monitor.transfer(words[:size])
        for i in range(5):
            v[at + 4 + 4 * i] = int.from_bytes(reply[4 * i:4 * i + 4].ljust(4, b"\0"), "big")
        v[at] = value & 0xFFFFF | 1 << 30 | len(reply) << 20


def brightness(values, joined):
    """Maximum and level of the built-in display. The chipset of Skylake and
    Kaby Lake keeps both in one register, that of Comet Lake in two."""
    first = values.get(0xC8254, 0)
    return (first >> 16, first & 0xFFFF) if joined else (first, values.get(0xC8258, 0))


class Graphics:
    """The PCI function"""
    def __init__(self, ident, trace, panel, firmware=None, fault=None, reserved=False, lit=None, seen=None, unplugged=False):
        self.reserved, self.lit = mmap.mmap(-1, RESERVED_BYTES) if reserved or lit else None, lit
        self.firmware, self.fault, self.stolen = firmware, fault, None
        self.trace, self.panel, self.unplugged, self.resets = trace, panel, unplugged, 0
        self.registers = Registers(panel, unplugged)
        skylake = ident >> 8 == 0x19
        self.joined = skylake or ident >> 8 == 0x59
        self.shared, self.through, self.lost = {}, 0, 0
        for bar, bytes_ in ((0, BARS[0]), (2, BARS[2])):
            fd = os.memfd_create(f"bar{bar}")
            os.ftruncate(fd, bytes_)
            self.shared[bar] = fd
        self.table = mmap.mmap(self.shared[0], BARS[0])
        self.ram = []
        self.irq, self.raised = None, False
        self.as_found = {}  # registers that the firmware left otherwise
        self.registers.engines = {base: Engine(self, base) for base in ENGINES}
        c = bytearray(4096)
        struct.pack_into("<HHHHI", c, 0, 0x8086, ident, 0, 0x10, 0x030000 << 8 | (6 if skylake else 2))
        self.masks = {0x10: BARS[0], 0x18: BARS[2], 0x20: BARS[4]}
        self.fixed = {0x10: 4, 0x18: 0xC, 0x20: 1}
        for at, flags in self.fixed.items():
            struct.pack_into("<I", c, at, flags)
        struct.pack_into("<HH", c, 0x2C, *board())
        c[0x34] = 0x40
        c[0x3D] = 1
        struct.pack_into("<H", c, 0x50, 3 << 6)  # 8 MiB of address table, no reserved memory
        c[0x40:0x4E] = struct.pack("<BBHIIH", 5, 0xD0, 0x80, 0, 0, 0)  # MSI, 64-bit address
        c[0xD0:0xD8] = struct.pack("<BBHHH", 1, 0, 3, 8, 0)  # power management
        if self.reserved:
            struct.pack_into("<H", c, 0x50, 3 << 6 | RESERVED_BYTES // (32 * MIB) << 8)
            struct.pack_into("<I", c, 0x5C, RESERVED | 1)
            c[0x58:0x5C] = b"ANYO"  # this memory is really there, see stolen.c
            self.ram.append((RESERVED, RESERVED_BYTES, self.reserved))
        if seen:  # what a virtual machine reads from a real card, see stolen.c
            struct.pack_into("<H", c, 0x50, 3 << 6 | 2 << 8)
            struct.pack_into("<I", c, 0x5C, 0x8B800001 if seen == "host" else 0)
        self.config = c
        self.power_on()

    def power_on(self):
        """The firmware's picture lies in memory that only the card knows"""
        if self.reserved:  # the last 4 MiB belong to the power management
            self.registers.values[0x1082C0] = RESERVED + RESERVED_BYTES - 4 * MIB | 2 << 7 | 1
        self.registers.fault = self.fault
        if self.lit:
            self.registers.light(self.lit, self.joined)
            for page in range(16 * MIB // 4096):
                struct.pack_into("<Q", self.table, REGISTERS + 8 * page, RESERVED + 4096 * page | 1)
        if self.firmware is None:
            return
        self.registers.firmware(self.firmware)
        if self.panel and self.lit is None:
            self.registers.firmware_panel(self.joined)
        self.registers.values |= self.as_found
        if self.stolen is None:
            self.stolen = mmap.mmap(self.shared[2], 4 * MIB)
            self.ram.append((STOLEN, 4 * MIB, self.stolen))
        for page in range(768):
            struct.pack_into("<Q", self.table, REGISTERS + 8 * page, STOLEN + 4096 * page | 1)

    def reset(self):
        """The power was gone. Only what the model counts for its report stays."""
        old = self.registers
        counted = len(old.values) > 20  # preserve the existing summary heuristic
        self.resets += counted
        # Same stream as completed GuC copies, before discarding the old engines.
        print(f"device reset: counted={int(counted)}, total={self.resets}", flush=True)
        self.registers = Registers(self.panel, self.unplugged)
        self.registers.reads = old.reads
        self.registers.engines = {base: Engine(self, base) for base in ENGINES}
        for base, engine in old.engines.items():
            new = self.registers.engines[base]
            new.done, new.skipped = engine.done, engine.skipped
        self.table[REGISTERS:] = bytes(GTT)
        self.config[4:6] = bytes(2)
        self.config[0x42:0x4E] = struct.pack("<HIIH", 0x80, 0, 0, 0)
        self.config[0xD4:0xD6] = struct.pack("<H", 8)
        self.config_write(0x10, bytes(0x14))
        self.power_on()
        self.raised = False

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
        if region == 2 and self.reserved:
            part = self.window(at, size)
            return bytes(size) if part is None else bytes(part)
        if region != 0:
            return bytes(size)
        data = b"".join(self.registers.read(a).to_bytes(4, "little") for a in range(at & ~3, at + size, 4))
        if self.trace:
            print(f"r {at:06x} {data[at & 3:][:size][::-1].hex()}", file=self.trace)
        return data[at & 3:][:size]

    def region_write(self, region, at, data):
        if region == CONFIG:
            self.config_write(at, data)
        elif region == 2 and self.reserved:
            part = self.window(at, len(data))
            if part is not None:
                part[:] = data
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

    def update(self):
        """Raises the interrupt for new causes. A message is sent once."""
        self.registers.tick()
        if self.registers.guc:
            self.registers.guc.poll(self.registers.engines)
        for engine in self.registers.engines.values():
            engine.run()
        on = self.registers.values.get(0x44200, 0) >> 31 and self.registers.pending()
        if on and not self.raised and self.irq is not None:
            os.write(self.irq, struct.pack("<Q", 1))
        self.raised = bool(on)

    def memory(self, address, size):
        for start, length, view in self.ram:
            if start <= address and address + size <= start + length:
                return memoryview(view)[address - start:address - start + size]
        return None

    def window(self, at, size):
        """The large window shows what the address table names"""
        entry = struct.unpack_from("<Q", self.table, REGISTERS + 8 * (at >> 12))[0]
        self.through += 1
        part = self.memory((entry & 0x7FFFFFF000) + (at & 0xFFF), size) if entry & 1 else None
        self.lost += part is None
        return part

    @staticmethod
    def clock():
        return time.monotonic_ns() * 12 // 1000

    def busy(self):
        guc = self.registers.guc
        return ((guc and guc.bell and not guc.failed) or self.registers.started
                or any(e.queue for e in self.registers.engines.values()))

    def on_screen(self, physical):
        """Bytes from the start of the first active screen, None elsewhere"""
        v = self.registers.values
        for pipe in PIPES:
            if pipe in self.registers.started and v.get(pipe + 0x180, 0) >> 31:
                start = v.get(pipe + 0x1AC, 0) >> 12
                bytes_ = v.get(pipe + 0x188, 0) * 64 * ((v.get(pipe + 0x190, 0) >> 16) + 1)
                for page in range((bytes_ + 4095) >> 12):
                    entry = struct.unpack_from("<Q", self.table, REGISTERS + 8 * (start + page))[0]
                    if entry & 0x7FFFFFF000 == physical & ~4095:
                        return page << 12 | physical & 4095
                return None
        return None

    def compare(self, data, stride, width, height):
        """The screen with the frame that the compositor has finished"""
        engine = next(e for e in self.registers.engines.values() if e.name == "copy")
        context, source, place = engine.frame or (None, None, None)

        def load(address, size):
            data = b""
            while size:
                part = min(size, engine.place(context, address)[1])
                data += engine.view(context, address, part, False)
                address, size = address + part, size - part
            return data
        try:
            compare(data, stride, width, height, engine.frame and (source, place), load)
        except Fault as fault:
            print(f"desktop: the finished frame is gone, {fault}")

    def picture(self, path):
        """What the first plane of the first active screen shows"""
        v = self.registers.values
        for pipe in PIPES:
            control = v.get(pipe + 0x180, 0)
            if pipe not in self.registers.started or not control >> 31:
                continue
            size, stride = v.get(pipe + 0x190, 0), v.get(pipe + 0x188, 0)
            width, height = (size & 0xFFFF) + 1, (size >> 16) + 1
            if control >> 10 & 7 and self.firmware is None:  # the guest drew plain rows anyway
                return print("picture: tiled, not read")
            stride *= 64
            start = v.get(pipe + 0x1AC, 0) & ~0xFFF
            data = bytearray()
            for page in range(start >> 12, (start + stride * height + 0xFFF) >> 12):
                entry = struct.unpack_from("<Q", self.table, REGISTERS + 8 * page)[0]
                part = self.memory(entry & 0x7FFFFFF000, 4096) if entry & 1 else None
                if part is None:
                    return print(f"picture: page {page:x} is not in memory, entry {entry:x}")
                data += part
            self.compare(data, stride, width, height)
            self.pointer(pipe, data, stride, width, height)
            save(path, data, stride, width, height)
            colours = len(set(struct.unpack(f"<{len(data) // 4}I", data)))
            entry = struct.unpack_from("<Q", self.table, REGISTERS + 8 * (start >> 12))[0] & 0x7FFFFFF000
            whose = ", of the firmware" if self.reserved and RESERVED <= entry < RESERVED + RESERVED_BYTES else ""
            return print(f"picture: {width}x{height}, {colours} colours{whose}")
        print("picture: no screen is on")

    def pointer(self, pipe, data, stride, width, height):
        """Lays the 64x64 pointer over the picture, if the display could fetch it"""
        v = self.registers.values
        if v.get(pipe + 0x80, 0) & 0x27 != 0x27:
            return print("pointer: off")

        def blocks(at):
            value = v.get(pipe + at, 0)
            return value & 0xFFF, (value >> 16 & 0xFFF) + 1
        (first, last), (start, end) = blocks(0x17C), blocks(0x27C)
        level = v.get(pipe + 0x140, 0)
        if first < end and start < last or last > 892 or not level >> 31 or (level & 0xFFF) >= last - first:
            return print(f"pointer: display buffer {first}-{last} against {start}-{end}, level {level:x}")
        at, shape = v.get(pipe + 0xAC, 0), b""
        for page in range(at >> 12, (at >> 12) + 4):
            entry = struct.unpack_from("<Q", self.table, REGISTERS + 8 * page)[0]
            part = self.memory(entry & 0x7FFFFFF000, 4096) if entry & 1 else None
            if part is None:
                return print(f"pointer: page {page:x} is not in memory, entry {entry:x}")
            shape += bytes(part)
        where = v.get(pipe + 0x88, 0)
        left, top = ((n & 0x7FFF) * (-1 if n & 0x8000 else 1) for n in (where, where >> 16))
        drawn = 0
        for i in range(64 * 64):
            x, y = left + i % 64, top + i // 64
            b, g, r, a = shape[4 * i:4 * i + 4]
            if not a or not (0 <= x < width and 0 <= y < height):
                continue
            if max(b, g, r) > a:
                return print("pointer: colours are not multiplied with alpha")
            under = y * stride + 4 * x
            for n, value in enumerate((b, g, r)):  # premultiplied
                data[under + n] = value + data[under + n] * (255 - a) // 255
            drawn += 1
        print(f"pointer: {drawn} pixels at {left},{top}")

    def message(self, command, body, fds):
        if command == VERSION:
            caps = {"capabilities": {"max_msg_fds": 8, "max_data_xfer_size": MIB}}
            return struct.pack("<HH", 0, 0) + json.dumps(caps).encode() + b"\0"
        if command == INFO:
            return struct.pack("<IIII", 16, 3, 9, 5)
        if command == REGION:
            index = struct.unpack_from("<I", body, 8)[0]
            size = {**BARS, CONFIG: 4096}.get(index, 0)
            if index == 2 and self.firmware is not None:  # the guest draws there itself
                return struct.pack("<IIIIQQ", 32, 7, index, 0, size, 0), self.shared[2]
            return struct.pack("<IIIIQQ", 32, 3 if size else 0, index, 0, size, 0)
        if command == IRQ:
            index = struct.unpack_from("<I", body, 8)[0]
            return struct.pack("<IIII", 16, 7 if index == 0 else 1, index, int(index < 2))
        if command == SET_IRQS:
            _, flags, index, _, count = struct.unpack_from("<IIIII", body)
            if index == 1 and flags & 0x20:
                self.irq = fds[0] if flags & 4 and fds else None
            return b""
        if command == RESET:
            self.reset()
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
    p.add_argument("--picture", help="save the picture on the screen at the end")
    p.add_argument("--panel", action="store_true", help="built-in display instead of a monitor")
    p.add_argument("--unplugged", action="store_true", help="no monitor at all")
    p.add_argument("--plug-after", type=float, metavar="SECONDS", help="with --unplugged: then somebody connects one")
    p.add_argument("--firmware", type=lambda v: int(v, 16), metavar="CONTROL", nargs="?", const=0x84000000,
                   help="start with a picture, whose plane has this control word")
    p.add_argument("--notebook", action="store_true", help="with --firmware: memory types, blitter policy, scaler"
                   " and self refresh as a ThinkPad P15s starts")
    p.add_argument("--reserved", action="store_true", help="64 MiB set aside by the firmware, as on real machines")
    p.add_argument("--seen", choices=("host", "none"), help="this memory is out of reach, as in a virtual machine with"
                   " a real card: its address is the one of the host, or 0")
    p.add_argument("--save", help="write the registers to this file at the end")
    p.add_argument("--lit", help="the screen is on from the start, with the registers of such a file")
    p.add_argument("--fault", choices=("hang", "lose", "gone", "deaf", "slow"),
                   help="the copy engine never finishes, or stops after 50 jobs; all registers read as ones;"
                        " the display does not answer; its first answers take 40 s")
    p.add_argument("--trace", type=argparse.FileType("w"))
    args = p.parse_args()
    if os.path.exists(args.socket):
        os.unlink(args.socket)
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(args.socket)
    listener.listen(1)
    print("ready", flush=True)
    device = Graphics(args.id, args.trace, args.panel, args.firmware, args.fault, args.reserved,
                      args.lit and {int(at): v for at, v in json.loads(open(args.lit).read()).items()}, args.seen, args.unplugged)
    if args.notebook:
        device.as_found = {0x40E0: 0x03030303, 0x40E4: 0x03030303, 0xCC00: 0x30, 0x68180: 0x90800000,
                           0x6F800: 0x00100001, 0x6F900: 0x00002811}
        device.registers.values |= device.as_found
    signal.signal(signal.SIGUSR1, lambda *_: args.picture and device.picture(args.picture))
    capture = None
    if args.picture and os.path.exists(os.path.join(os.path.dirname(args.picture), "check-panel")):
        from intel_panel import Capture
        capture = Capture(args.picture)
    connection = listener.accept()[0]
    plug = args.plug_after and time.monotonic() + args.plug_after
    try:
        while True:
            wait = .002 if device.busy() else .05 if capture else .5 if plug else None
            if plug and time.monotonic() > plug:
                plug = None
                device.registers.plug()
                print("the monitor is plugged in", flush=True)
            if select.select([connection], [], [], wait)[0] and not answer(connection, device):
                break
            device.update()
            if capture:
                capture.poll(time.monotonic(), device, PIPES, REGISTERS, brightness, save)
    except (EOFError, ConnectionError):
        pass
    if args.trace:
        args.trace.close()
    if args.picture:
        device.picture(args.picture)
    if args.save:
        with open(args.save, "w") as f:
            json.dump(device.registers.values, f)
    if device.lit:
        print(f"screen: switched off {device.registers.dark} times")
    v = device.registers.values
    most, level = brightness(v, device.joined)
    if device.lit and args.panel:
        off = [name for name, at, bit in (("pipe", 0x7F008, 31), ("port", 0x64000, 31), ("panel", 0xC7204, 0))
               if not v.get(at, 0) >> bit & 1]
        if not (backlight_enabled(v) and most and level):
            off.append("backlight")
        print(f"built-in display: {', '.join(off) + ' off' if off else 'on'}")
    if device.reserved:
        print(f"window: {device.through} accesses, {device.lost} without memory")
    if device.resets:
        print(f"lost its state {device.resets} times")
    if most and (backlight_enabled(v) if args.panel else v.get(0xC8250, 0) >> 31):
        print(f"backlight: {100 * level / most:.0f}%")
    elif args.panel:
        print("backlight: off")
    for engine in device.registers.engines.values():
        skipped = ", ".join(f"{code} ({n})" for code, n in engine.skipped.most_common(8))
        print(f"{engine.name}: {engine.done} contexts finished, {engine.frames} copies to the screen, skipped: {skipped or 'nothing'}")
    print("most read:", ", ".join(f"{at:x} ({n})" for at, n in device.registers.reads.most_common(12)))


if __name__ == "__main__":
    sys.exit(main())
