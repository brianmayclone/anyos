#!/usr/bin/env python3
"""A Radeon of the RX 6000 series (RDNA 2, 1002:73bf) with one DisplayPort monitor.

    amd_gpu.py --socket /tmp/gpu.sock [--picture out.png] [--trace file]

Served over the vfio-user protocol. Modelled as far as the driver in
build/amdgpu/amdgpu.mod needs it to show a picture: the list of parts, a video
BIOS, memory, the interrupt ring and the display engine (DCN 3.0) with timing,
AUX channel and hot plug. The processor of the display (DMUB) accepts every
command and does nothing. The copy engine is in amd_copy.py. There is no 3D and
no power control, amd_boot.py leaves these parts of the driver out. It checks how the driver works
together with anyOS and proves nothing about real hardware.
"""
import argparse
import collections
import mmap
import os
import select
import signal
import socket
import struct
import sys
import time
from pathlib import Path

import amd_copy
import amd_tables
from dead_card import Card
from desktop_frame import compare
from i2c_pad import CONFIG, DMA_MAP, IRQ, READ, REGION, RESET, SET_IRQS, WRITE, answer
from intel_gpu import Monitor, edid, save

MIB = 1 << 20
MEMORY = 256 * MIB
BASE = 0x80_0000_0000  # address of the card's memory for its own parts
INCLUDE = Path(__file__).resolve().parents[2] / "build/amdgpu/drm-kmod/drivers/gpu/drm/amd/include"
SCREENS = 6
CLOCKS = 0x16274  # answer of the processor for the clocks, its number stands before it
MEMORY_CLOCK = 2
DISPLAY, STARTUP, UPDATE, FLIP = 4, 0x3C, 0x57, 0x4F  # who interrupts, and why


class Radeon(Card):
    def __init__(self, include, trace=None, fault=None):
        super().__init__(0x1002, 0x73BF, 0)
        self.n, self.trace = amd_tables.Names(include), trace
        self.fd = os.memfd_create("memory")
        os.ftruncate(self.fd, MEMORY)
        self.memory = mmap.mmap(self.fd, MEMORY)
        table = amd_tables.discovery(self.n)
        rom = amd_tables.bios(self.n, MEMORY // MIB)
        self.memory[:len(rom)] = rom
        self.memory[MEMORY - 65536:MEMORY - 65536 + len(table)] = table
        at = self.n.at
        self.table, self.v, self.resets = table, {}, 0
        self.started_by_bios()
        self.counts, self.interrupts = collections.Counter(), collections.Counter()
        self.ram, self.irq, self.wptr = [], None, 0
        self.monitor, self.request, self.reply, self.index = Monitor(False), bytearray(20), b"", 0
        self.start, self.frame, self.flips = time.monotonic(), 0, set()
        self.special = {at[name]: function for name, function in {
            "DP_AUX0_AUX_SW_DATA": self.aux_data, "DP_AUX0_AUX_SW_CONTROL": self.aux_go}.items()}
        self.acks = {at[f"{hub}_INVALIDATE_ENG{n}_{what}"] for hub in ("GCVM", "MMVM") for n in range(18)
                     for what in ("ACK", "SEM")}
        self.screens = {at[f"OTG{n}_OTG_{name}"]: (n, name) for n in range(SCREENS)
                        for name in ("CONTROL", "CLOCK_CONTROL", "STATUS", "STATUS_POSITION", "STATUS_FRAME_COUNT",
                                     "NOM_VERT_POSITION")}
        self.addresses = {at[f"HUBPREQ{n}_DCSURF_PRIMARY_SURFACE_ADDRESS"]: n for n in range(SCREENS)}
        self.domains = {at[f"DOMAIN{n}_PG_STATUS"]: at[f"DOMAIN{n}_PG_CONFIG"] for n in range(22)
                        if f"DOMAIN{n}_PG_STATUS" in at}
        self.hubps = {at[f"HUBP{n}_DCHUBP_CNTL"] for n in range(SCREENS)}
        self.inuse = {at[f"HUBPREQ{n}_DCSURF_SURFACE_EARLIEST_INUSE{high}"]:
                      at[f"HUBPREQ{n}_DCSURF_PRIMARY_SURFACE_ADDRESS{high}"]
                      for n in range(SCREENS) for high in ("", "_HIGH")}
        self.fault, self.engines = fault, [amd_copy.Engine(self, n, fault) for n in range(2)]

    def started_by_bios(self):
        """What the card's BIOS has set up before a driver comes"""
        at = self.n.at
        first, last = BASE >> 24, (BASE + MEMORY - 1) >> 24
        self.v |= {0xDE3: MEMORY // MIB, 0x16061: 1 << 31, at["CC_DC_PIPE_DIS"]: 1 << 16,
                  7: 0x200, at["BIOS_SCRATCH_7"]: 0x200,  # the card has been started by its BIOS
                  at["GCMC_VM_FB_LOCATION_BASE"]: first, at["GCMC_VM_FB_LOCATION_TOP"]: last,
                  at["MMMC_VM_FB_LOCATION_BASE"]: first, at["MMMC_VM_FB_LOCATION_TOP"]: last,
                  at["DCN_VM_FB_LOCATION_BASE"]: first, at["DCN_VM_FB_LOCATION_TOP"]: last,
                  at["HPD0_DC_HPD_INT_STATUS"]: 0x12,  # a monitor is plugged in
                  at["DCHUBBUB_GLOBAL_TIMER_CNTL"]: 0x1002,  # half of 100 MHz
                  at["DMCUB_CNTL"]: 1 << 17, CLOCKS: 1}
        for n in range(SCREENS):
            self.v[at[f"HUBP{n}_DCHUBP_CNTL"]] = 0xF000B

    def reset(self):
        """The power was gone. Only what the model counts for its report stays."""
        if not self.counts:
            return  # the computer starts
        print("the power was gone", flush=True)
        self.resets += 1
        self.v, self.wptr, self.flips = {}, 0, set()
        self.memory[:] = b"\xc3\x5a\x96\x0f" * (MEMORY // 4)
        self.memory[MEMORY - 65536:MEMORY - 65536 + len(self.table)] = self.table
        old, self.engines = self.engines, [amd_copy.Engine(self, n, self.fault) for n in range(2)]
        for was, engine in zip(old, self.engines):
            engine.done, engine.bytes, engine.frames, engine.lost = was.done, was.bytes, was.frames, was.lost
        self.config[4:6] = bytes(2)
        self.config[0x42:0x4E] = struct.pack("<HIIH", 0x80, 0, 0, 0)
        self.config[0x54:0x56] = bytes(2)
        self.config_write(0x10, bytes(24))

    def get(self, name):
        return self.v.get(self.n.at[name], 0)

    # ---- monitor ----

    def plug(self):
        """Takes the monitor off, or connects the other one of two"""
        status = self.n.at["HPD0_DC_HPD_INT_STATUS"]
        there = self.v.get(status, 0) & 2
        if not there:
            self.small = not getattr(self, "small", False)
            self.monitor = Monitor(False)
            self.monitor.edid = edid(self.small)
        self.v[status] = 1 if there else 0x13
        self.interrupt(9)
        print("monitor: " + ("none" if there else "small" if self.small else "large"), flush=True)

    def aux_data(self, value):
        """The buffer of 20 bytes with its place, which moves on"""
        if value is None:
            byte = self.reply[self.index] if self.index < len(self.reply) else 0
            self.index += 1
            return byte << 8
        if value >> 31:
            self.index = value >> 16 & 31
        if not value & 1:
            self.request[self.index % 20] = value >> 8 & 255
            self.index += 1

    def aux_go(self, value):
        at = self.n.at["DP_AUX0_AUX_SW_CONTROL"]
        if value is None:
            return self.v.get(at, 0) & ~1
        self.v[at] = value
        if value & 1:
            self.reply = self.monitor.transfer(bytes(self.request[:value >> 16 & 31]))
            self.v[self.n.at["DP_AUX0_AUX_SW_STATUS"]] = len(self.reply) << 24 | 1

    # ---- registers, by number of the word ----

    def running(self, n):
        return self.get(f"OTG{n}_OTG_CONTROL") & 1

    def line(self, n):
        total = (self.get(f"OTG{n}_OTG_V_TOTAL") & 0x7FFF) + 1
        return int((time.monotonic() - self.start) * 60 % 1 * total)

    def read(self, at):
        self.counts[at] += 1
        name = self.n.names.get(at, "")
        if at in self.special:
            return self.special[at](None)
        if at in self.acks:
            return 0xFFFFFFFF
        if at == 1 or at == 0xF or at == 0xD:  # through a window: memory, or a register by address
            place = self.v.get(at - 1, 0)
            if at != 1:
                return self.read(place // 4) if place // 4 not in (1, 0xD, 0xF) else 0
            place = self.v.get(6, 0) << 31 | place & 0x7FFFFFFF
            return struct.unpack_from("<I", self.memory, place)[0] if place + 4 <= MEMORY else 0
        value = self.v.get(at, 0)
        if at in self.screens:
            n, what = self.screens[at]
            if what == "CONTROL":
                return value & ~(1 << 16) | (value & 1) << 16
            if what == "CLOCK_CONTROL":
                return value & ~(1 << 8 | 1 << 16) | (value & 1) << 8
            if not self.running(n):
                return 0
            line = self.line(n)
            if what == "STATUS_FRAME_COUNT":
                return self.frame
            if what == "STATUS":
                blank = self.get(f"OTG{n}_OTG_V_BLANK_START_END")
                dark = line >= blank & 0x7FFF or line < blank >> 16 & 0x7FFF
                return 1 if dark else 2
            return line
        if at in self.hubps:
            return value | 0xF0002 | (value & 1) << 3
        if at in self.domains:  # switched off, or on
            return 2 << 30 if self.v.get(self.domains[at], 0) & 0x100 else 0
        if at in self.inuse:
            return self.v.get(self.inuse[at], 0)
        if name == "DP_AUX0_AUX_ARB_CONTROL":
            return value & ~0xC | (value >> 16 & 1) << 2
        if name.startswith("DP_AUX") and name.endswith("_AUX_CONTROL"):
            return value & ~0x20 | (value & 0x10) << 1
        if name == "DENTIST_DISPCLK_CNTL":
            return value | self.n.fields["DENTIST_DISPCLK_CNTL__DENTIST_DISPCLK_CHG_DONE"] \
                | self.n.fields["DENTIST_DISPCLK_CNTL__DENTIST_DPPCLK_CHG_DONE"]
        if name.endswith("_OPTC_INPUT_CLOCK_CONTROL"):
            return value & ~4 | (value & 2) << 1
        if name.endswith("_OTG_MASTER_UPDATE_LOCK"):
            return value & ~0x100 | (value & 1) << 8
        if name.endswith("_MPCC_STATUS"):  # idle once nothing goes through it
            return self.get(name.replace("STATUS", "OPP_ID")) & 15 == 15
        if name == "DMCUB_SCRATCH0":
            return 3 if self.get("DMCUB_CNTL") >> 16 & 3 == 1 else 0
        if name == "DMCUB_SCRATCH7":
            return 0xDEADDEAD
        if name == "DMCUB_INBOX1_RPTR":
            return self.get("DMCUB_INBOX1_WPTR")
        return value

    def write(self, at, value):
        name = self.n.names.get(at, "")
        if at in self.special:
            return self.special[at](value)
        if at == 1 or at == 0xF or at == 0xD:
            place = self.v.get(at - 1, 0)
            if at != 1:
                return self.write(place // 4, value) if place // 4 not in (1, 0xD, 0xF) else None
            place = self.v.get(6, 0) << 31 | place & 0x7FFFFFFF
            if place + 4 <= MEMORY:
                struct.pack_into("<I", self.memory, place, value)
            return None
        if at == CLOCKS + 0x16:  # the processor for the clocks: how many levels, or the MHz of one
            wanted = self.v.get(CLOCKS - 1, 0)
            speeds = (97, 456, 673, 1000) if wanted >> 16 == MEMORY_CLOCK else (500, 800, 1000, 1200)
            level = wanted & 0xFF
            self.v[CLOCKS - 1] = len(speeds) if level == 0xFF else speeds[min(level, 3)]
            self.v[CLOCKS] = 1
        if name == "DP_AUX0_AUX_INTERRUPT_CONTROL" and value & 2:
            self.v[self.n.at["DP_AUX0_AUX_SW_STATUS"]] = 0
        if name == "DMCUB_GPINT_DATAIN1":
            value &= 0x0FFFFFFF  # taken
        if name == "HPD0_DC_HPD_INT_STATUS":
            return None
        if name == "BIOS_SCRATCH_7" and value & 0x200 and not self.v.get(at, 0) & 0x200:
            print("started by its BIOS again", flush=True)
            self.started_by_bios()
        if name == "IH_RB_WPTR":
            self.wptr = value
        self.v[at] = value
        if at in self.addresses:
            self.flips.add(self.addresses[at])
        for engine in self.engines:
            engine.restart(at, value)
            if at in engine.starts:
                engine.run()
        return None

    # ---- interrupts ----

    def guest(self, address, size):
        for start, length, view in self.ram:
            if start <= address and address + size <= start + length:
                return memoryview(view)[address - start:address - start + size]
        return None

    def interrupt(self, source, client=DISPLAY, space=0, *data):
        """An entry in the ring, the place of the next one, and a message"""
        control = self.get("IH_RB_CNTL")
        if control & 0x20001 != 0x20001:
            return
        ring = self.get("IH_RB_BASE") << 8 | self.get("IH_RB_BASE_HI") << 40
        size = 4 << (control >> 1 & 31)
        entry = self.guest(ring + self.wptr % size, 32)
        place = self.guest(self.get("IH_RB_WPTR_ADDR_HI") << 32 | self.get("IH_RB_WPTR_ADDR_LO"), 4)
        if entry is None or place is None:
            self.interrupts["without memory"] += 1
            return
        program = self.v.get(self.n.at["IH_VMID_0_LUT"] + space, 0) & 0xFFFF if space else 0
        entry[:] = struct.pack("<8I", client | source << 8 | space << 24, 0, 0, program, *(*data, 0, 0, 0, 0)[:4])
        self.wptr = (self.wptr + 32) % size
        self.v[self.n.at["IH_RB_WPTR"]] = self.wptr
        place[:] = struct.pack("<I", self.wptr)
        self.interrupts[client, source] += 1
        if self.irq is not None:
            os.write(self.irq, struct.pack("<Q", 1))

    def update(self):
        for engine in self.engines:
            engine.run()
        frame = int((time.monotonic() - self.start) * 60)
        if frame == self.frame:
            return
        self.frame = frame
        for n in range(SCREENS):
            if not self.running(n):
                continue
            wanted = self.get(f"OTG{n}_OTG_GLOBAL_SYNC_STATUS")
            if wanted & 1:
                self.interrupt(STARTUP + n)
            if wanted & 0x1000:
                self.interrupt(UPDATE + n)
            if n in self.flips and self.get(f"HUBPREQ{n}_DCSURF_SURFACE_FLIP_INTERRUPT") & 1:
                self.interrupt(FLIP + n)
            self.flips.discard(n)

    # ---- the PCI function ----

    def message(self, command, body, fds):
        if command == REGION and struct.unpack_from("<I", body, 8)[0] == 0:
            return struct.pack("<IIIIQQ", 32, 7, 0, 0, MEMORY, 0), self.fd
        if command == SET_IRQS:
            _, flags, index, _, _ = struct.unpack_from("<IIIII", body)
            if index == 1 and flags & 0x20:
                self.irq = fds[0] if flags & 4 and fds else None
            return b""
        if command == RESET:
            self.reset()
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
        if region == CONFIG:
            return super().message(command, body, fds)
        if region == 0:
            if command == READ:
                return body[:16] + self.memory[at:at + size]
            self.memory[at:at + size] = data
        elif region == 2 and command == WRITE:
            for engine in self.engines:
                engine.ring_bell(at, int.from_bytes(data, "little"))
        elif region == 5 and command == READ:
            words = b"".join(self.read(a // 4).to_bytes(4, "little") for a in range(at & ~3, at + size, 4))
            if self.trace:
                print(f"r {self.n.names.get(at // 4, hex(at // 4))} {words[::-1].hex()}", file=self.trace)
            return body[:16] + words[at & 3:][:size]
        elif region == 5 and not (at | size) & 3:
            for i in range(0, size, 4):
                value = int.from_bytes(data[i:i + 4], "little")
                if self.trace:
                    print(f"w {self.n.names.get((at + i) // 4, hex((at + i) // 4))} {value:08x}", file=self.trace)
                self.write((at + i) // 4, value)
        return body[:16] + (bytes(size) if command == READ else b"")

    def on_screen(self, address):
        """Bytes from the start of the first active screen, None elsewhere"""
        for n in range(SCREENS):
            if not self.get(f"HUBP{n}_DCHUBP_CNTL") & 1 and self.get(f"HUBPREQ{n}_DCSURF_SURFACE_PITCH"):
                start = self.get(f"HUBPREQ{n}_DCSURF_PRIMARY_SURFACE_ADDRESS_HIGH") << 32 \
                    | self.get(f"HUBPREQ{n}_DCSURF_PRIMARY_SURFACE_ADDRESS")
                size = 4 * ((self.get(f"HUBPREQ{n}_DCSURF_SURFACE_PITCH") & 0x3FFF) + 1) \
                    * (self.get(f"HUBP{n}_DCSURF_PRI_VIEWPORT_DIMENSION") >> 16 & 0x3FFF)
                if start <= address < start + size:
                    return address - start
        return None

    def picture(self, path):
        """What the first active screen shows. Several units may draw a part each."""
        parts = {}
        for n in range(SCREENS):
            control = self.get(f"HUBP{n}_DCHUBP_CNTL")
            screen = control >> 4 & 15
            if control & 1 or screen >= SCREENS or not self.running(screen):
                continue
            if self.get(f"HUBP{n}_DCSURF_TILING_CONFIG") & 0x1F:
                return print("picture: tiled, not read")
            address = self.get(f"HUBPREQ{n}_DCSURF_PRIMARY_SURFACE_ADDRESS_HIGH") << 32 \
                | self.get(f"HUBPREQ{n}_DCSURF_PRIMARY_SURFACE_ADDRESS")
            stride = 4 * ((self.get(f"HUBPREQ{n}_DCSURF_SURFACE_PITCH") & 0x3FFF) + 1)
            kind = self.get(f"HUBP{n}_DCSURF_SURFACE_CONFIG") & 0x7F
            corner, size = (self.get(f"HUBP{n}_DCSURF_PRI_VIEWPORT_{what}") for what in ("START", "DIMENSION"))
            parts.setdefault((screen, address, stride, kind), []).append(
                (corner & 0x3FFF, corner >> 16 & 0x3FFF, size & 0x3FFF, size >> 16 & 0x3FFF))
        if not parts:
            return print("picture: no screen is on")
        (_, address, stride, kind), areas = min(parts.items())
        width, height = max(x + w for x, _, w, _ in areas), max(y + h for _, y, _, h in areas)
        start = address - BASE
        if not 0 <= start <= MEMORY - stride * height:
            return print(f"picture: {address:x} is not in the card's memory")
        data = bytearray(stride * height)
        for x, y, w, h in areas:
            for row in range(y, y + h):
                at = row * stride + 4 * x
                data[at:at + 4 * w] = self.memory[start + at:start + at + 4 * w]
        engine = self.engines[0]
        try:  # at once, a text cursor blinks
            compare(data, stride, width, height, engine.frame, lambda at, size: engine.load(at, size, 0))
        except amd_copy.Fault as fault:
            print(f"desktop: the finished frame is gone, {fault}")
        save(path, data, stride, width, height)
        colours = len(set(struct.unpack(f"<{len(data) // 4}I", data)))
        return print(f"picture: {width}x{height}, format {kind}, {colours} colours, drawn by {len(areas)} units")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--socket", required=True)
    p.add_argument("--picture", help="save the picture on the screen at the end")
    p.add_argument("--include", default=INCLUDE, help="headers of the driver")
    p.add_argument("--fault", choices=("wrong", "stop", "dead"),
                   help="the copy engine loses the last word of each copy to the screen;"
                        " or stops on the way; or stops and cannot be reset")
    p.add_argument("--trace", type=argparse.FileType("w"))
    args = p.parse_args()
    if os.path.exists(args.socket):
        os.unlink(args.socket)
    card = Radeon(args.include, args.trace, args.fault)
    signal.signal(signal.SIGUSR1, lambda *_: args.picture and card.picture(args.picture))
    signal.signal(signal.SIGUSR2, lambda *_: card.plug())
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(args.socket)
    listener.listen(1)
    print("ready", flush=True)
    connection = listener.accept()[0]
    try:
        while True:
            if select.select([connection], [], [], .004)[0] and not answer(connection, card):
                break
            card.update()
    except (EOFError, ConnectionError):
        pass
    if args.trace:
        args.trace.close()
    if args.picture:
        card.picture(args.picture)
    for engine in card.engines:
        print(engine.report())
    print("interrupts:", dict(card.interrupts))
    print("most read:", ", ".join(f"{card.n.names.get(at, hex(at))} ({n})"
                                  for at, n in card.counts.most_common(15)))


if __name__ == "__main__":
    sys.exit(main())
