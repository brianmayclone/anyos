# SPDX-License-Identifier: MIT
"""The copy engine and the interrupts of AMD's built-in graphics, for amd_raphael.py.

The engine is the one of amd_copy.py. Its registers lie at the same places here, by the
headers of the open driver of Linux. Only addresses differ: page tables name memory of
the card with the address that the memory controller gives it. Without the headers there
is no engine, and its work never ends.
"""
import os
import struct
from pathlib import Path

import amd_copy
import amd_tables

OFFSET = 0x1A8D7  # where the memory of the card starts, in steps of 16 MiB
TILED = 0x501  # a copy of a part, between lines and blocks
BLOCKS = (9, 10, 11, 25, 26, 27)  # the forms with blocks of 64 KiB: S, D and R, also with _X
PART = 0x401  # the same between lines and lines
ON = 0x20001  # the ring for interrupts, and that they are sent
REARM = 0x200000  # IH_RB_CNTL: one message, and the next after the driver has read
BELL_ON = 1 << 28
INCLUDE = os.environ.get("AMD_INCLUDE") or \
    Path(__file__).resolve().parents[2] / "build/amdgpu/drm-kmod/drivers/gpu/drm/amd/include"


# Both parts that translate addresses have these. The driver sets them in the one for the picture.
SAME = {"GCMC_VM_FB_LOCATION_BASE": 0x1A8EC, "GCMC_VM_FB_LOCATION_TOP": 0x1A8ED}


class Seen:
    """The card as the engine wants it: registers by name"""
    def __init__(self, card):
        self.card = card

    def __getattr__(self, name):
        return getattr(self.card, name)

    def get(self, name):
        if name == "GCMC_VM_AGP_BOT":  # above the end, so there is no such range
            return self.card.v.get(self.card.n.at[name], 1)
        return self.card.v.get(SAME.get(name) or self.card.n.at[name], 0)


class Engine(amd_copy.Engine):
    def physical(self, place, system, size):
        start = self.card.v.get(OFFSET, 0) << 24
        return super().physical(place - start if not system and start <= place else place, system, size)

    told = 0

    def __init__(self, *args, **kw):
        super().__init__(*args, **kw)
        # The copy of a program, counted from 1, at which the engine hangs once. 0: never
        self.hang = int(os.environ.get("AMD_HANG_AT", 0))
        self.skipped = {}

    def restart(self, at, value):
        """The driver freezes and halts an engine that hangs. After that it begins anew."""
        super().restart(at, value)
        if at == self.at["F32_CNTL"] and value & 1 and self.stopped:
            print(f"copy engine {self.number} was halted, so it can start again", flush=True)
            self.stopped = None

    def report(self):
        left = ", ".join(f"{form:x} {n}" for form, n in self.skipped.items())
        return super().report() + (f"; texture copies only counted, by form: {left}" if left else "")

    def tell(self, text):
        """The first pages that are not there, and the work of programs, for whoever looks for a fault"""
        self.told += 1
        if self.told <= 200:
            print(f"copy engine: {text}", flush=True)

    def page(self, address, vmid):
        try:
            return super().page(address, vmid)
        except amd_copy.Missing as why:
            self.tell(why)
            raise

    def buffer(self, address, size, vmid):
        if vmid:
            self.tell(f"buffer of {size} words at {address:x} in space {vmid}")
        super().buffer(address, size, vmid)

    def packet(self, words, vmid):
        if vmid and words[0] & 0xFF not in (amd_copy.TABLE, amd_copy.NOP):
            self.tell(f"space {vmid}: " + " ".join(f"{w:x}" for w in words[:8]))
        if vmid and self.hang and words[0] & 0xFF == amd_copy.COPY:
            self.hang -= 1
            if not self.hang:
                raise amd_copy.Fault("it hangs as ordered")
        if words[0] & 0xFFFF == TILED and len(words) >= 14:
            return self.tiled(words, vmid)
        if words[0] & 0xFFFF == PART and len(words) >= 13:
            return self.part(words, vmid)
        return super().packet(words, vmid)

    def part(self, words, vmid):
        """A part of a picture that lies line by line, to another one like that"""
        unit, low, high = 1 << (words[0] >> 29), lambda w: w & 0x3FFF, lambda w: w >> 16 & 0x3FFF

        def place(at, layer, row):
            spot, deep = words[at + 2], words[at + 3]
            lines = ((deep & 0x1FFF) + layer) * ((words[at + 4] & 0x0FFFFFFF) + 1) + (high(spot) + row) * ((deep >> 13) + 1)
            return (words[at + 1] << 32 | words[at]) + unit * (lines + low(spot))

        size = unit * (low(words[11]) + 1)
        for layer in range((words[12] & 0x1FFF) + 1):
            for row in range(high(words[11]) + 1):
                self.store(place(6, layer, row), self.load(place(1, layer, row), size, vmid), vmid)
                self.bytes += size
        return 13

    def tiled(self, words, vmid):
        """A part of a picture between lines and blocks of 64 KiB, in either direction.

        How the points lie within a block is made up here: line by line. So this shows that
        the driver copies the right points to and fro, not that an output reads them right."""
        head, form = words[0], words[6]
        if head & 0x7FFC0000 or form & 7 != 2 or form >> 3 & 31 not in BLOCKS or form >> 9 & 3 != 1 or form >> 16 \
                or words[4] & 0x1FFF or words[5] >> 16 or words[10] & 0x1FFF:
            # Small textures and steps of them. Nothing here computes with them, so they are only counted.
            self.skipped[form] = self.skipped.get(form, 0) + 1
            return 14
        low, high = lambda w: w & 0x3FFF, lambda w: w >> 16 & 0x3FFF
        tiles, lines = words[2] << 32 | words[1], words[8] << 32 | words[7]
        across, pitch = (high(words[4]) + 128) // 128, high(words[10]) + 1  # blocks, points
        x, y, left, top = low(words[3]), high(words[3]), low(words[9]), high(words[9])
        width, height = low(words[12]) + 1, high(words[12]) + 1
        for row in range(height):
            line, done = lines + 4 * ((top + row) * pitch + left), 0
            data = b"" if head >> 31 else self.load(line, 4 * width, vmid)
            parts = []
            while done < width:
                at, down = x + done, y + row
                n = min(128 - at % 128, width - done)
                place = tiles + ((down // 128 * across + at // 128) << 16) + (down % 128) * 512 + at % 128 * 4
                if head >> 31:
                    parts.append(self.load(place, 4 * n, vmid))
                else:
                    self.store(place, data[4 * done:4 * (done + n)], vmid)
                done += n
            if head >> 31:
                self.store(line, b"".join(parts), vmid)
        self.bytes += 4 * width * height
        return 14


class Copies:
    """Needs the registers `v`, the memory `memory` and `ram` of the computer, and `irq`"""
    engine = None
    sent = 0
    told = False  # a message is out, and the driver has not read since

    def add_engine(self):
        if (Path(INCLUDE) / "sienna_cichlid_ip_offset.h").exists():
            self.n = amd_tables.Names(INCLUDE)
            self.engine = Engine(Seen(self), 0)
        else:
            print("no copy engine without the headers of the driver", flush=True)

    def named(self, name):
        return self.v.get(self.n.at[name], 0)

    def guest(self, address, size):
        for start, length, view in self.ram:
            if start <= address and address + size <= start + length:
                return memoryview(view)[address - start:address - start + size]
        return None

    def on_screen(self, _):
        return None

    def copy_written(self, at, value):
        """After a register has been written"""
        if at in (self.n.at["IH_RB_RPTR"], self.n.at["IH_RB_CNTL"]):
            self.read_on()
        if self.engine:
            self.engine.restart(at, value)
            if at in self.engine.starts:
                self.engine.run()

    def copy_bell(self, at, value):
        self.read_bell(at, value)
        if self.engine:
            self.engine.ring_bell(at, value)

    def interrupt(self, source, client, space=0, *data, sender=0):
        """An entry in the ring, the place of the next one, and a message"""
        control = self.named("IH_RB_CNTL")
        self.note("irq", client << 8 | source, control)
        if control & ON != ON:
            return
        ring, size = self.named("IH_RB_BASE") << 8 | self.named("IH_RB_BASE_HI") << 40, 4 << (control >> 1 & 31)
        entry = struct.pack("<8I", client | source << 8 | sender << 16 | space << 24, 0, 0, 0, *(*data, 0, 0, 0, 0)[:4])
        at = self.named("IH_RB_WPTR") % size
        place = self.named("IH_RB_WPTR_ADDR_HI") << 32 | self.named("IH_RB_WPTR_ADDR_LO")
        after = (at + len(entry)) % size
        try:
            self.engine.store(ring + at, entry, 0)
            self.engine.store(place, struct.pack("<I", after), 0)
        except amd_copy.Fault as fault:
            self.note("no", 0, source)
            print(f"no interrupt: {fault}", flush=True)
            return
        self.v[self.n.at["IH_RB_WPTR"]] = after
        self.sent += 1
        self.message_out()

    def message_out(self):
        """With IH_RB_CNTL.RPTR_REARM the next message comes only once the driver has read, and then
        at once if it has left something. It takes what it saw first, and counts on that."""
        control = self.named("IH_RB_CNTL")
        left = self.named("IH_RB_RPTR") != self.named("IH_RB_WPTR")
        if control & ON != ON or not left or control & REARM and self.told:
            return
        self.told = True
        if self.irq is not None:
            os.write(self.irq, struct.pack("<Q", 1))

    def read_bell(self, at, value):
        """The driver says how far it has read the ring for interrupts"""
        bell = self.named("IH_DOORBELL_RPTR")
        if bell & BELL_ON and at == (bell & 0x03FFFFFF) * 4:
            self.v[self.n.at["IH_RB_RPTR"]] = value & 0xFFFFFFFF
            self.read_on()

    def read_on(self):
        self.told = False
        self.message_out()
