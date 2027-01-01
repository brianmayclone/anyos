# SPDX-License-Identifier: MIT
"""Command execution for the register model in intel_gpu.py: Intel Gen9 engines
with execution lists. A submitted context runs at once, up to the end of its
ring or a semaphore that is not met. Memory, register and jump commands work,
the copy engine fills and copies linear pictures with 32 bits per pixel,
GuC contexts handle unscaled rectangle copies. Other drawing commands
are skipped and counted."""
import collections
import struct

import intel_rect

# Engine: name, interrupt register and shift
ENGINES = {0x2000: ("render", 0x44300, 0), 0x22000: ("copy", 0x44300, 16),
           0x12000: ("video", 0x44310, 0), 0x1A000: ("enhance", 0x44330, 0)}
USER, SWITCH = 1, 1 << 8
IDLE_ACTIVE, PREEMPTED, ELEMENT_SWITCH, ACTIVE_IDLE, COMPLETE, LITE_RESTORE = 1, 2, 4, 8, 16, 1 << 15
RING_HEAD, RING_TAIL, RING_START, RING_CTL, PML4_HIGH, PML4_LOW = 5, 7, 9, 11, 0x31, 0x33


class Fault(Exception):
    pass


class Context:
    def __init__(self, engine, descriptor):
        self.guc = None
        self.descriptor, self.image = descriptor, descriptor & 0xFFFFF000
        self.state = self.image + 4096
        word = [engine.global_dword(self.state + 4 * i) for i in range(0x34)]
        self.head, self.tail, self.start = word[RING_HEAD] & 0x1FFFFC, word[RING_TAIL] & 0x1FFFF8, word[RING_START]
        self.size = (word[RING_CTL] & 0x1FF000) + 4096
        self.top = word[PML4_HIGH] << 32 | word[PML4_LOW]
        self.batch = []  # addresses in batch buffers, innermost last


class Engine:
    def __init__(self, device, base):
        self.device, self.base = device, base
        self.name, self.interrupt, self.shift = ENGINES[base]
        self.reset()
        self.done, self.skipped = 0, collections.Counter()
        self.frame, self.frames = None, 0

    # Memory

    def global_view(self, address, size):
        if address < 0 or address + size > 1 << 32 or (address & 4095) + size > 4096:
            raise Fault(f"invalid global range {address:x} size {size}")
        entry = struct.unpack_from("<Q", self.device.table, (8 << 20) + (address >> 12) * 8)[0]
        view = self.device.memory((entry & 0x7FFFFFF000) + (address & 4095), size) if entry & 1 else None
        if view is None:
            raise Fault(f"global address {address:x}, entry {entry:x}")
        return view

    def place(self, context, address):
        """Physical address and the bytes that follow it in one piece"""
        # A single retained translation is enough to expose page reuse
        # without an invalidate. Key by hardware context, not table address.
        key = context.descriptor >> 32, address >> 12
        if self.translation and self.translation[0] == key:
            return self.translation[1] + (address & 4095), 4096 - (address & 4095)
        table = context.top
        for shift in (39, 30, 21, 12):
            at = self.device.memory((table & 0x7FFFFFF000) + (address >> shift & 511) * 8, 8)
            table = struct.unpack("<Q", at)[0] if at is not None else 0
            if not table & 1:
                raise Fault(f"address {address:x} is not mapped at level {shift}")
            if shift == 21 and table & 0x80:
                break
        inside = address & (1 << shift) - 1
        physical = (table & 0x7FFFFFF000 & -(1 << shift)) + inside
        self.translation = key, physical & ~4095
        return physical, (1 << shift) - inside

    def view(self, context, address, size, everywhere):
        if everywhere:
            return self.global_view(address & 0xFFFFFFFF, size)
        at, rest = self.place(context, address)
        view = self.device.memory(at, size) if size <= rest else None
        if view is None:
            raise Fault(f"address {address:x} points to {at:x}, {size} bytes")
        return view

    def global_dword(self, address):
        return struct.unpack("<I", self.global_view(address, 4))[0]

    def store(self, context, address, data, everywhere):
        while data:  # neighbouring pages may lie anywhere
            part = min(len(data), 4096 - address % 4096)
            self.view(context, address, part, everywhere)[:] = data[:part]
            address, data = address + part, data[part:]

    # Events

    def raise_interrupt(self, cause):
        v = self.device.registers.values
        if cause == USER and v.get(self.base + 0xA8, 0) & USER:
            return
        bit = cause << self.shift
        bit &= ~v.get(self.interrupt + 4, 0)
        at, again = self.interrupt + 8, self.device.registers.again
        again[at] = again.get(at, 0) | v.get(at, 0) & bit  # the card keeps a second one
        v[at] = v.get(at, 0) | bit

    def event(self, status, context):
        """Entry in the ring of context events, behind it its write index"""
        page = self.device.registers.values.get(self.base + 0x80, 0)
        self.write_index = 0 if self.write_index >= 5 else self.write_index + 1
        words = status, context.descriptor >> 32 if context else 0
        self.global_view(page + 0x40 + 8 * self.write_index, 8)[:] = struct.pack("<II", *words)
        for i, word in enumerate(words):  # the same as registers
            self.device.registers.values[self.base + 0x370 + 8 * self.write_index + 4 * i] = word
        self.global_view(page + 0x7C, 4)[:] = struct.pack("<I", self.write_index)
        self.raise_interrupt(SWITCH)

    def submit(self, value):
        """Four writes: second context high, low, first context high, low"""
        self.port.append(value)
        if len(self.port) < 4:
            return
        high2, low2, high1, low1 = self.port
        self.port = []
        new = [Context(self, high << 32 | low) for high, low in ((high1, low1), (high2, low2)) if low & 1]
        if self.queue:
            old = self.queue[0]
            self.save(old)
            same = new and new[0].image == old.image
            if same:  # only the tail is taken over
                old.tail, new[0] = new[0].tail, old
            self.event(PREEMPTED | (LITE_RESTORE if same else 0), old)
        else:
            self.event(IDLE_ACTIVE, None)
        if self.name == "copy" and (self.device.fault == "hang" or self.device.fault == "lose" and self.done >= 50):
            return  # it never says a word again
        self.queue = new
        self.run()

    def save(self, context):
        self.global_view(context.state + 4 * RING_HEAD, 4)[:] = struct.pack("<I", context.head)

    def run(self):
        while self.queue:
            context = self.queue[0]
            try:
                if not self.execute(context):
                    return
            except Fault as fault:
                print(f"{self.name}: {fault}, stopped", flush=True)
                if context.guc:
                    context.guc.failed = True
                self.queue = []
                return
            self.save(context)
            self.done += 1
            self.queue.pop(0)
            if not context.guc:
                self.event(COMPLETE | (ELEMENT_SWITCH if self.queue else ACTIVE_IDLE), context)

    def reset(self):
        # All bits of the write index are set after a reset, the first event is entry 0.
        self.translation = None
        self.port, self.queue, self.write_index, self.read_index = [], [], 7, 0

    # Commands

    def execute(self, context):
        """Runs to the end of the ring. False: waits for a semaphore."""
        for _ in range(200000):
            if context.batch:
                position = context.batch[-1]
                fetch = lambda n: struct.unpack("<I", self.view(context, position[0] + 4 * n, 4, position[1]))[0]
            elif context.head == context.tail:
                return True
            else:
                fetch = lambda n: self.global_dword(context.start + (context.head + 4 * n) % context.size)
            first = fetch(0)
            kind, code = first >> 29, first >> 23 & 63
            if kind == 0:
                size = 1 if code < 0x10 else (first & {0x20: 0x3FF, 0x26: 0x3F}.get(code, 0xFF)) + 2
            elif kind == 3 and first >> 27 & 3 == 1:
                size = 1
            else:
                size = (first & 0xFF) + 2
            if context.guc and not context.batch and size * 4 > (context.tail - context.head) % context.size:
                raise Fault("command crosses the submitted ring tail")
            words = [first] + [fetch(n) for n in range(1, size)]
            if kind == 0 and code == 0x1C and not self.met(context, words):
                return False
            if context.batch:
                context.batch[-1][0] += 4 * size
            else:
                context.head = (context.head + 4 * size) % context.size
            if kind == 0:
                self.memory_interface(context, code, words)
            elif first >> 16 == 0x7A00:
                self.pipe_control(context, words)
            elif context.guc and first >> 16 == 0x6101:
                if len(words) < 6:
                    raise Fault("short state base command")
                context.surface = (words[4] & ~4095) | words[5] << 32
            elif context.guc and first >> 16 == 0x7808:
                if len(words) < 5:
                    raise Fault("short vertex command")
                context.vertex = words[2] | words[3] << 32, words[1] & 4095
            elif context.guc and first >> 16 == 0x782a:
                context.binding = words[1] & 0xffe0
            elif context.guc and first >> 16 == 0x7b00:
                if not intel_rect.copy(self, context, words):
                    raise Fault("unsupported rectangle")
                print(f"GuC copied {words[2] // 3} rectangle(s)", flush=True)
            elif kind == 2 and first & {0x42: 0x306000, 0x50: 0x800, 0x53: 0x8800}.get(first >> 22 & 127, first) == 0:
                self.blit(context, words)
            else:
                self.skipped[f"{first >> 16:04x}"] += 1
        raise Fault("endless commands")

    def met(self, context, words):
        value = struct.unpack("<I", self.view(context, words[2] | words[3] << 32, 4, words[0] >> 22 & 1))[0]
        data = words[1]
        return (value > data, value >= data, value < data, value <= data, value == data,
                value != data)[words[0] >> 12 & 7]

    def blit(self, context, words):
        """Fills a rectangle or copies one"""
        copy = words[0] >> 22 & 127 in (0x42, 0x53)
        if words[1] >> 24 & 3 != 3:
            raise Fault("picture without 32 bits per pixel")
        left, top, right, bottom = words[2] & 0xFFFF, words[2] >> 16, words[3] & 0xFFFF, words[3] >> 16
        target, size = words[4] | words[5] << 32, 4 * (right - left)
        for y in range(bottom - top):
            to = target + (top + y) * (words[1] & 0xFFFF) + 4 * left
            if copy:
                start = (words[8] | words[9] << 32) + ((words[6] >> 16) + y) * (words[7] & 0xFFFF) + 4 * (words[6] & 0xFFFF)
                place = self.device.on_screen(self.place(context, to)[0]) if y == 0 else None
                if place is not None:
                    self.frame, self.frames = (context, start, place), self.frames + 1
            n = 0
            while n < size:
                part = min(size - n, 4096 - (to + n) % 4096, 4096 - (start + n) % 4096 if copy else 4096)
                if copy:
                    data = self.view(context, start + n, part, False)
                else:
                    data = struct.pack("<I", words[6]) * (part // 4)
                self.view(context, to + n, part, False)[:] = data
                n += part

    def pipe_control(self, context, words):
        flags, address = words[1], words[2] & ~3 | words[3] << 32
        if flags & (1 << 18):  # PIPE_CONTROL TLB invalidate
            self.translation = None
        everywhere = flags >> 24 & 1
        if flags >> 21 & 1:  # index into the context's status page
            address, everywhere = context.image + (address & 0xFFF), 1
        if flags >> 14 & 3 == 1:
            self.store(context, address, struct.pack("<II", *words[4:6]), everywhere)
        elif flags >> 14 & 3:
            self.store(context, address, struct.pack("<Q", self.device.clock()), everywhere)

        if flags & (1 << 8):
            self.raise_interrupt(1 << 4)

    def memory_interface(self, context, code, words):
        first, registers = words[0], self.device.registers
        everywhere = first >> 22 & 1
        if code == 0x02:
            self.raise_interrupt(USER)
        elif code == 0x0A:
            if not context.batch:
                raise Fault("end of a batch outside of one")
            context.batch.pop()
        elif code == 0x20:
            self.store(context, words[1] | words[2] << 32, struct.pack(f"<{len(words) - 3}I", *words[3:]), everywhere)
        elif code == 0x22:
            for at, value in zip(words[1::2], words[2::2]):
                registers.write(at & 0x7FFFFC, value)
        elif code == 0x24:
            self.store(context, words[2] | words[3] << 32, struct.pack("<I", registers.read(words[1] & 0x7FFFFC)), everywhere)
        elif code == 0x26:
            if first & (1 << 18):  # MI_FLUSH_DW invalidate
                self.translation = None
            if first >> 14 & 3 == 1:
                address, everywhere = words[1] & ~7 | words[2] << 32, words[1] >> 2 & 1
                if first >> 21 & 1:
                    address, everywhere = context.image + (address & 0xFFF), 1
                self.store(context, address, struct.pack("<I", words[3]), everywhere)
        elif code == 0x29:
            value = struct.unpack("<I", self.view(context, words[2] | words[3] << 32, 4, everywhere))[0]
            registers.write(words[1] & 0x7FFFFC, value)
        elif code == 0x2A:
            registers.write(words[2] & 0x7FFFFC, registers.read(words[1] & 0x7FFFFC))
        elif code == 0x31:
            target = [words[1] & ~3 | words[2] << 32, not first >> 8 & 1]
            if context.batch and not everywhere:  # a jump, not a call
                context.batch[-1] = target
            else:
                context.batch.append(target)
        elif code not in (0x00, 0x05, 0x08, 0x1C):
            self.skipped[f"mi {code:02x}"] += 1
