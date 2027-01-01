"""The copy engine (SDMA 5.2) of the modelled Radeon in amd_gpu.py.

It carries out the commands of the kernel's ring and of the buffers the ring
calls, through the address tables that the driver has written. What it does not
know stops the engine with a message instead of being skipped."""
import collections
import struct

NOP, COPY, WRITE, INDIRECT, FENCE, TRAP, POLL, CONDITION = 0, 1, 2, 4, 5, 6, 8, 9
FILL, TABLE, REGISTER, CACHE = 11, 12, 14, 17
LENGTH = {COPY: 7, INDIRECT: 6, FENCE: 4, TRAP: 2, CONDITION: 5, FILL: 5, TABLE: 10, REGISTER: 3, CACHE: 5}
VALID, SYSTEM, LEAF = 1, 2, 1 << 54
FURTHER = 1 << 56  # an entry of the last table names a table of small pages instead of memory
ADDRESS = 0xFFFFFFFFF000
WANTS_MISSING = 0x8000  # GCVM_CONTEXT1_CNTL: an interrupt for a page that is not there
TABLES = 0x1B  # the unit for addresses, as the sender of an interrupt
COMPARE = [lambda a, b: True, lambda a, b: a < b, lambda a, b: a <= b, lambda a, b: a == b,
           lambda a, b: a != b, lambda a, b: a >= b, lambda a, b: a > b]


class Fault(Exception):
    pass


class Missing(Fault):
    """A program's address that leads nowhere"""


class Wait(Exception):
    """A condition is not met yet"""


class Engine:
    def __init__(self, card, number, fault=None):
        self.fault, self.frames, self.frame, self.lost = fault, 0, None, 0
        self.card, self.number, self.shift = card, number, 0x600 * number
        self.done, self.bytes, self.stopped, self.busy = collections.Counter(), 0, None, False
        self.at = {name: card.n.at[f"SDMA0_{name}"] + self.shift for name in (
            "GFX_RB_CNTL", "GFX_RB_BASE", "GFX_RB_BASE_HI", "GFX_RB_RPTR", "GFX_RB_RPTR_HI", "GFX_RB_WPTR",
            "GFX_RB_WPTR_HI", "GFX_RB_RPTR_ADDR_HI", "GFX_RB_RPTR_ADDR_LO", "GFX_IB_CNTL", "F32_CNTL", "CNTL",
            "GFX_DOORBELL", "GFX_DOORBELL_OFFSET", "STATUS_REG", "FREEZE")}
        card.v[self.at["STATUS_REG"]] = 1  # idle
        card.v[self.at["F32_CNTL"]] = 1  # halted until the driver starts it
        self.starts = {self.at[name] for name in ("GFX_RB_CNTL", "GFX_RB_WPTR", "GFX_RB_WPTR_HI", "F32_CNTL")}

    def get(self, name):
        return self.card.v.get(self.at[name], 0)

    def pair(self, low, high):
        return self.get(high) << 32 | self.get(low)

    def put(self, low, high, value):
        self.card.v[self.at[low]], self.card.v[self.at[high]] = value & 0xFFFFFFFF, value >> 32

    # ---- memory ----

    def physical(self, place, system, size):
        if system:
            view = self.card.guest(place, size)
        else:
            view = memoryview(self.card.memory)[place:place + size] if place + size <= len(self.card.memory) else None
        if view is None:
            raise Fault(f"no {'computer' if system else 'card'} memory at {place:x}")
        return view

    def page(self, address, vmid):
        """Place, whether it is the computer's memory, and how far it reaches"""
        card, rest = self.card, 4096 - (address & 4095)
        if not vmid:
            for kind in ("FB_LOCATION", "AGP"):
                names = ("BASE", "TOP") if kind == "FB_LOCATION" else ("BOT", "TOP")
                first, last = (card.get(f"GCMC_VM_{kind}_{name}") & 0xFFFFFF for name in names)
                if first <= address >> 24 <= last:
                    start = 0 if kind == "FB_LOCATION" else card.get("GCMC_VM_AGP_BASE") << 24
                    return start + address - (first << 24), kind == "AGP", rest
        distance = card.n.at["GCVM_CONTEXT1_PAGE_TABLE_BASE_ADDR_LO32"] - card.n.at["GCVM_CONTEXT0_PAGE_TABLE_BASE_ADDR_LO32"]

        def context(name):
            at = card.n.at[f"GCVM_CONTEXT0_PAGE_TABLE_{name}_ADDR_LO32"] + distance * vmid
            return card.v.get(at + 1, 0) << 32 | card.v.get(at, 0)

        table, number = context("BASE"), (address >> 12) - context("START")
        if not 0 <= number <= context("END") - context("START"):
            raise Missing(f"address {address:x} is outside the range of space {vmid}")
        control, block = card.v.get(card.n.at["GCVM_CONTEXT0_CNTL"] + vmid, 0), 0
        for level in range(control >> 1 & 3, -1, -1):
            index = number >> 9 * level
            if level != control >> 1 & 3:
                index &= 511
            if not level:
                index >>= block  # each entry stands for that many pages, as a power of two
            if not table & VALID:
                raise Missing(f"address {address:x} of space {vmid} has no table at level {level}")
            entry = self.physical((table & 0xFFFFFFFFFFC0) + 8 * index, table & SYSTEM, 8)
            table = int.from_bytes(entry, "little")
            if level and table & LEAF:
                break
            if level == 1:
                block = table >> 59
        if not table & VALID:
            raise Missing(f"address {address:x} of space {vmid} is not mapped")
        size = 4096 << (9 * level or block)
        if not level and table & FURTHER:
            index, size = number & (1 << block) - 1, 4096
            entry = self.physical((table & 0xFFFFFFFFFFC0) + 8 * index, table & SYSTEM, 8)
            table = int.from_bytes(entry, "little")
            if not table & VALID:
                raise Missing(f"address {address:x} of space {vmid} is not mapped")
        within = address & size - 1
        # Blocks begin at any page, those of 2 MiB as well: the driver of Windows makes them from
        # whatever lies together. That the card adds here and does not round is taken from that.
        return (table & ADDRESS & -4096) + within, bool(table & SYSTEM), rest

    def pieces(self, address, size, vmid, write=False):
        while size:
            n = min(4096 - (address & 4095), size)
            try:
                place, system, _ = self.page(address, vmid)
                view = self.physical(place, system, n)
            except Missing:
                if not vmid:
                    raise
                # Reads as zeros, writes are lost, and the engine goes on.
                view = memoryview(bytearray(n))
                self.missing(address, vmid, write)
            yield view
            address, size = address + n, size - n

    def missing(self, address, vmid, write):
        """Tells the driver, if it wants to know"""
        card = self.card
        self.lost += 1
        if card.v.get(card.n.at["GCVM_CONTEXT0_CNTL"] + vmid, 0) \
                & WANTS_MISSING:
            card.v[card.n.at["GCVM_L2_PROTECTION_FAULT_STATUS"]] = 1 << 4 | write << 18 | vmid << 20
            card.interrupt(0, TABLES, vmid, address >> 12 & 0xFFFFFFFF, address >> 44 & 15 | write << 5)

    def load(self, address, size, vmid):
        return b"".join(self.pieces(address, size, vmid))

    def store(self, address, data, vmid):
        at = 0
        for view in self.pieces(address, len(data), vmid, True):
            view[:] = data[at:at + len(view)]
            at += len(view)

    # ---- commands ----

    def packet(self, words, vmid):
        """Carries out the first command and returns how many words it had"""
        head = words[0]
        op, sub = head & 0xFF, head >> 8 & 0xFF
        if op == NOP:
            return 1 + (head >> 16 & 0x3FFF)
        if op == WRITE and sub == 0:
            size = (words[3] & 0xFFFFF) + 1
            data = words[4:4 + size]
            if len(data) != size:
                raise Fault("data beyond the end of the commands")
            self.store(words[2] << 32 | words[1], struct.pack(f"<{size}I", *data), vmid)
            return 4 + size
        if op == POLL:
            if sub == 4:
                return 4  # addresses are looked up anew each time
            if sub:
                raise Fault(f"command {head:08x}")
            if not head >> 26 & 1:  # else a flush of the host's writes, which arrive at once
                if head >> 31:
                    value = int.from_bytes(self.load(words[2] << 32 | words[1], 4, vmid), "little")
                else:
                    value = self.card.read(words[1] >> 2)
                if not COMPARE[head >> 28 & 7](value & words[4], words[3]):
                    raise Wait
            return 6
        size = LENGTH.get(op)
        if size is None or len(words) < size or sub:
            raise Fault(f"command {head:08x}")
        address = words[2] << 32 | words[1]
        if op == COPY:
            count = (words[1] & 0x3FFFFF) + 1
            source, target = words[4] << 32 | words[3], words[6] << 32 | words[5]
            data = self.load(source, count, vmid)
            place = self.card.on_screen(target) if not vmid else None
            if place is not None and self.page(source, 0)[1]:  # from the computer to the screen
                self.frame, self.frames = (source, place), self.frames + 1
                if self.fault == "wrong":
                    data = data[:-4]
                if self.fault in ("stop", "dead") and self.frames > 6000:
                    raise Fault("as asked for")
            self.store(target, data, vmid)
            self.bytes += count
        elif op == FILL:
            count, kind = (words[4] & 0x3FFFFF) + 1, head >> 30
            unit = words[3].to_bytes(4, "little")[:1 << kind]
            self.store(address, (unit * (count // len(unit) + 1))[:count], vmid)
            self.bytes += count
        elif op == TABLE:
            count, flags = (words[9] & 0x7FFFF) + 1, words[4] << 32 | words[3]
            value, step = words[6] << 32 | words[5], words[8] << 32 | words[7]
            self.store(address, b"".join((value + i * step | flags).to_bytes(8, "little") for i in range(count)), vmid)
        elif op == FENCE:
            self.store(address, words[3].to_bytes(4, "little"), vmid)
        elif op == CONDITION:
            value = int.from_bytes(self.load(address, 4, vmid), "little")
            return size if value == words[3] else size + (words[4] & 0x3FFF)
        elif op == REGISTER and not vmid:
            self.card.write(words[1] & 0x3FFFF, words[2])
        elif op == TRAP and not vmid:
            if self.get("CNTL") & 1:
                self.card.interrupt(224, 8 + self.number)
        elif op == INDIRECT and not vmid:
            self.buffer(address, words[3] & 0xFFFFF, head >> 16 & 15)
        elif op != CACHE:
            raise Fault(f"command {head:08x} is not for a program")
        return size

    def buffer(self, address, size, vmid):
        if not self.get("GFX_IB_CNTL") & 1:
            raise Fault("a buffer of commands, but they are switched off")
        words = struct.unpack(f"<{size}I", self.load(address, 4 * size, vmid))
        at = 0
        while at < size:
            op = words[at] & 0xFF
            if op == INDIRECT:
                raise Fault("a buffer calls another one")
            try:
                at += self.packet(words[at:], vmid)
            except Wait:
                raise Fault("a buffer waits") from None
            self.done["program" if vmid else "buffer", op] += 1

    def run(self):
        """Up to the write pointer, or a condition that is not met"""
        control = self.get("GFX_RB_CNTL")
        if self.stopped or self.busy or self.get("F32_CNTL") & 1 or not control & 1:
            return
        self.busy = True
        size = 4 << (control >> 1 & 31)
        ring = self.get("GFX_RB_BASE") << 8 | self.get("GFX_RB_BASE_HI") << 40
        at, end = self.pair("GFX_RB_RPTR", "GFX_RB_RPTR_HI"), self.pair("GFX_RB_WPTR", "GFX_RB_WPTR_HI")
        start = at
        try:
            words = ()
            if at < end:
                if end - at > size:
                    raise Fault(f"write pointer {end:x} is too far from {at:x}")
                first = min(end - at, size - at % size)
                data = self.load(ring + at % size, first, 0) + self.load(ring, end - at - first, 0)
                words = struct.unpack(f"<{len(data) // 4}I", data)
            while at < end:
                op = words[(at - start) // 4] & 0xFF
                at += 4 * self.packet(words[(at - start) // 4:], 0)
                self.done["ring", op] += 1
        except Wait:
            pass
        except Fault as fault:
            self.stopped = str(fault)
            print(f"copy engine {self.number} stopped: {fault}", flush=True)
        finally:
            self.busy = False
        if at != start:
            self.put("GFX_RB_RPTR", "GFX_RB_RPTR_HI", at)
            if control & 0x1000:
                self.store(self.pair("GFX_RB_RPTR_ADDR_LO", "GFX_RB_RPTR_ADDR_HI") & ~3, at.to_bytes(8, "little"), 0)

    def restart(self, at, value):
        """The driver holds an engine that hangs and resets it. A dead one does not even hold."""
        if at == self.at["FREEZE"]:
            held = value & 0x10 and self.fault != "dead"
            self.card.v[at] = value & ~0x20 | (0x20 if held else 0)
        elif at == self.card.n.at["GRBM_SOFT_RESET"] and value >> 23 + self.number & 1:
            if self.stopped:
                print(f"copy engine {self.number} was reset", flush=True)
            self.stopped = None

    def ring_bell(self, at, value):
        if self.get("GFX_DOORBELL") >> 28 & 1 and at == self.get("GFX_DOORBELL_OFFSET") & 0x0FFFFFFC:
            self.put("GFX_RB_WPTR", "GFX_RB_WPTR_HI", value)
            self.run()

    def report(self):
        names = {NOP: "nop", COPY: "copy", WRITE: "write", INDIRECT: "buffer", FENCE: "fence", TRAP: "trap",
                 POLL: "wait", CONDITION: "condition", FILL: "fill", TABLE: "table", REGISTER: "register", CACHE: "cache"}
        did = ", ".join(f"{who} {names[op]} {n}" for (who, op), n in sorted(self.done.items()) if op != NOP)
        return f"copy engine {self.number}: {self.bytes >> 10} KiB, {self.frames} times to the screen; {did or 'nothing'}" \
            + (f"; {self.lost} pages that are not there" if self.lost else "") \
            + (f"; stopped: {self.stopped}" if self.stopped else "")
