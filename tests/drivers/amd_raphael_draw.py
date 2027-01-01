# SPDX-License-Identifier: MIT
"""The queues of the graphics unit of AMD's built-in graphics, for amd_raphael.py.

Written after the open driver of Linux (amdgpu, MIT: nvd.h, gfx_v10_0.c, v10_structs.h).
One queue that the driver sets up through registers makes the others known. Fences,
interrupts, waits, and copies by the command processor are carried out. Nothing is drawn
or computed: such commands are only counted. So this shows that work arrives and that
programs go on, not that a picture is right.
"""
import collections
import struct
import time

import amd_copy

NOP, COND_EXEC, WRITE_DATA, WAIT_REG_MEM = 0x10, 0x22, 0x37, 0x3C
BUFFER, BUFFER_CNST, COPY_DATA, RELEASE_MEM, DMA_DATA = 0x3F, 0x33, 0x40, 0x49, 0x50
MAP_QUEUES, UNMAP_QUEUES, QUERY_STATUS = 0xA2, 0xA3, 0xA4
DRAWS = {0x15: "compute", 0x16: "compute", 0x24: "draw", 0x25: "draw", 0x27: "draw", 0x2C: "draw", 0x2D: "draw",
         0x35: "draw", 0x36: "draw", 0x38: "draw"}
END_OF_PIPE, FROM_COMMANDS = 181, 20  # source and client of the interrupt
GRAPHICS, KEEP = 4, 3
DEEP, LONG = 4, 1 << 20  # buffers within buffers, and words of one
# Places in the description of a queue, in words. They are the same for both kinds.
BASE, REPORT, CONTROL, SPACE, AT = 136, 139, 145, 131, 138


class Queue:
    """Work of `words` in a ring at `base`. The driver tells its end with a doorbell."""
    def __init__(self, base, words, report, number, space=0, at=0):
        self.base, self.words, self.report, self.number, self.space = base, words, report, number, space
        self.at = self.end = at
        self.work = self.stopped = self.last = None


class Drawing:
    """Needs the registers, the addresses and the interrupts of amd_raphael_copy.py"""
    def add_queues(self):
        self.queues, self.did, self.first = {}, collections.Counter(), None

    def queue_written(self, at, value):
        """The first queue is made of registers"""
        if not self.engine or at != self.n.at["CP_HQD_ACTIVE"] or not value & 1:
            return
        own = self.named("RLC_CP_SCHEDULERS")
        pair = lambda name: self.named(name + "_HI") << 32 | self.named(name)
        self.first = self.named("CP_HQD_PQ_DOORBELL_CONTROL") & 0x0FFFFFFC
        self.queues = {self.first: Queue(
            pair("CP_HQD_PQ_BASE") << 8, 2 << (self.named("CP_HQD_PQ_CONTROL") & 63),
            pair("CP_HQD_PQ_RPTR_REPORT_ADDR"), own >> 3 & 3 | (own >> 5 & 3) << 2 | (own & 7) << 4)}

    def queue_bell(self, at, value):
        queue = self.queues.get(at)
        if queue:
            print(f"queue {queue.number:x}: bell {value:x} after {queue.at:x}", flush=True)
            queue.end = value
        self.go_on()

    def go_on(self):
        """Every queue until its end, or until it waits for something"""
        for queue in list(self.queues.values()):
            while not queue.stopped and (queue.work or queue.at != queue.end):
                try:
                    if not queue.work:
                        queue.work = self.ring_work(queue, queue.end)
                    next(queue.work)
                    break  # it waits
                except StopIteration:
                    queue.work = None
                except (amd_copy.Fault, IndexError, struct.error) as fault:
                    queue.work, queue.stopped = None, f"{fault}, {queue.last}"
                    print(f"queue {queue.number:x} stopped: {queue.stopped}", flush=True)

    def waiting(self):
        return any(q.work for q in self.queues.values())

    def ring_work(self, queue, end):
        count = end - queue.at
        if not 0 < count <= queue.words:
            raise amd_copy.Fault(f"end {end:x} does not fit to {queue.at:x}")
        start = queue.at % queue.words
        first = min(count, queue.words - start)
        data = self.engine.load(queue.base + 4 * start, 4 * first, queue.space) \
            + self.engine.load(queue.base, 4 * (count - first), queue.space)
        yield from self.carry_out(struct.unpack(f"<{count}I", data), queue.space, queue, 0)
        queue.at = end
        if queue.report:
            self.engine.store(queue.report & ~3, struct.pack("<I", end & 0xFFFFFFFF), queue.space)

    def carry_out(self, words, space, queue, depth):
        at = 0
        while at < len(words):
            head = words[at]
            if head >> 30 == 2:
                at += 1
                continue
            if head >> 30 != 3:
                raise amd_copy.Fault(f"no command: {head:08x} in space {space}, word {at} of {len(words)}")
            op, size = head >> 8 & 0xFF, (head >> 16 & 0x3FFF) + 1
            if op == NOP and size == 0x4000:
                at += 1
                continue
            body = words[at + 1:at + 1 + size]
            if len(body) != size:
                raise amd_copy.Fault(f"command {op:x} beyond the end")
            at += 1 + size
            self.did[DRAWS.get(op, op)] += 1
            queue.last = f"command {op:x} " + " ".join(f"{w:x}" for w in body[:8])
            if op == WAIT_REG_MEM:
                met, said = self.met(body, space), False
                while not met:
                    if not said:
                        said = print(f"queue {queue.number:x}, space {space}, waits: {queue.last}", flush=True) is None
                    yield
                    met = self.met(body, space)
            elif op == COND_EXEC:
                if not int.from_bytes(self.engine.load(body[1] << 32 | body[0] & ~3, 4, space), "little"):
                    at += body[3] & 0x3FFF
            elif op in (BUFFER, BUFFER_CNST):
                inner, count = body[2] >> 24 & 15 or space, body[2] & 0xFFFFF
                if depth >= DEEP or count > LONG:
                    raise amd_copy.Fault("buffers of commands without an end")
                data = self.engine.load(body[1] << 32 | body[0] & ~3, 4 * count, inner)
                further = body[2] >> 20 & 1  # the rest of this buffer is over there
                yield from self.carry_out(struct.unpack(f"<{count}I", data), inner, queue, depth if further else depth + 1)
                if further:
                    return
            else:
                self.command(op, body, space, queue)

    def met(self, body, space):
        if body[0] >> 6 & 3 == 1:  # asks with one register and waits for the answer in another
            self.write(body[1] & 0x3FFFF, body[3])
            return True
        value = int.from_bytes(self.engine.load(body[2] << 32 | body[1] & ~3, 4, space), "little") if body[0] >> 4 & 1 \
            else self.read(body[1] & 0x3FFFF)
        return amd_copy.COMPARE[min(body[0] & 7, 6)](value & body[4], body[3])

    def command(self, op, body, space, queue):
        store, load = self.engine.store, self.engine.load
        clock = lambda: int(time.monotonic() * 1e8)
        if op in (RELEASE_MEM, QUERY_STATUS, UNMAP_QUEUES, 0x46, 0x8B):
            print(f"queue {queue.number:x}, space {space}: {op:x} " + " ".join(f"{w:x}" for w in body[:8]), flush=True)
        if op == RELEASE_MEM:
            kind, place = body[1] >> 29, body[3] << 32 | body[2]
            data = body[5] << 32 | body[4] if kind < 3 else clock()
            if kind:
                store(place, data.to_bytes(8, "little")[:4 if kind == 1 else 8], space)
            if body[1] >> 24 & 7 in (1, 2):
                self.interrupt(END_OF_PIPE, FROM_COMMANDS, space, body[6] if len(body) > 6 else 0, sender=queue.number)
        elif op == WRITE_DATA:
            target = body[0] >> 8 & 15
            if target in (1, 2, 5):
                store(body[2] << 32 | body[1], struct.pack(f"<{len(body) - 3}I", *body[3:]), space)
            elif not target and not space:  # the rest is memory within the unit
                for i, value in enumerate(body[3:]):
                    self.write((body[1] & 0x3FFFF) + (0 if body[0] >> 16 & 1 else i), value)
        elif op == COPY_DATA:
            source, target, size = body[0] & 15, body[0] >> 8 & 15, 8 if body[0] >> 16 & 1 else 4
            place = body[2] << 32 | body[1]
            data = load(place, size, space) if source in (1, 2) else place.to_bytes(8, "little") if source == 5 \
                else clock().to_bytes(8, "little") if source == 9 else self.read(body[1] & 0x3FFFF).to_bytes(8, "little")
            if target in (1, 2, 5):
                store(body[4] << 32 | body[3], data[:size], space)
        elif op == DMA_DATA:
            source, target, count = body[0] >> 29 & 3, body[0] >> 20 & 3, body[5] & 0x3FFFFFF
            if target in (0, 3) and source in (0, 2, 3):
                data = (body[1].to_bytes(4, "little") * (count // 4 + 1))[:count] if source == 2 \
                    else load(body[2] << 32 | body[1], count, space)
                store(body[4] << 32 | body[3], data, space)
        elif op == QUERY_STATUS and not space:
            store(body[3] << 32 | body[2], struct.pack("<II", *body[4:6]), 0)
        elif op == MAP_QUEUES and not space:
            self.add_queue(body)
        elif op == UNMAP_QUEUES and not space:
            if body[0] & 3 != KEEP:
                self.queues.pop(body[1] & 0x0FFFFFFC if body[1] & 0x0FFFFFFC != self.first else None, None)
            elif body[3] << 32 | body[2]:
                store(body[3] << 32 | body[2], struct.pack("<I", body[4]), 0)

    def add_queue(self, body):
        told = struct.unpack("<512I", self.engine.load(body[3] << 32 | body[2], 2048, 0))
        pair = lambda at: told[at + 1] << 32 | told[at]
        graphics = body[0] >> 26 & 7 == GRAPHICS
        number = body[0] >> 16 & 3 | (0 if graphics else (body[0] >> 18 & 3) + 1) << 2 | (body[0] >> 13 & 7) << 4
        queue = Queue(pair(BASE) << 8, 2 << (told[CONTROL] & 63), pair(REPORT), number, told[SPACE] & 15, told[AT])
        self.queues[body[1] & 0x0FFFFFFC] = queue
        print(f"queue {number:x} for {'graphics' if graphics else 'computing'}: {queue.words} words, "
              f"doorbell {body[1] & 0x0FFFFFFC:x}, space {queue.space}", flush=True)

    def queues_report(self):
        did = ", ".join(f"{op if isinstance(op, str) else format(op, 'x')} {n}" for op, n in sorted(self.did.items(), key=str))
        return f"graphics unit: {len(self.queues)} queues; {did or 'nothing'}" + "".join(
            f"; {q.number:x} " + (f"stopped: {q.stopped}" if q.stopped else "waits") for q in self.queues.values() if q.stopped or q.work)
