# SPDX-License-Identifier: MIT
"""Gen9 GuC submission for the register model.

The transport follows i915's GuC 33 intel_guc_fwif.h. The stage offsets,
engine stride and ring tail encoding below describe the observed 9B41
interface. Only stage zero and completion via the inbound descriptor are modeled.
"""
import struct

from intel_commands import Context, Fault, RING_TAIL

PROCESS, QUEUE, SIZE = 0x5a7c, 0x5a80, 0x5a84
ENGINES = (0x2000, 0x12000, 0x22000, 0x1a000)


class GuC:
    def __init__(self, config):
        self.pool = config & ~4095
        self.send = self.bell = None
        self.failed = False

    def request(self, engine, words):
        if words[0] == 0x4505:
            if words[3] == 0:
                if words[2] != 64 or words[1] & 63:
                    raise Fault("invalid GuC transport descriptor")
                self.send = words[1]
        elif self.send:
            self.receive(engine)

    def receive(self, engine):
        read = engine.global_dword
        desc = self.send
        base, length, head, tail = (read(desc + i) for i in (0, 12, 16, 20))
        if (max(head, tail) >= length or length > 4096 or
                (base | length | head | tail) & 3 or base + length > 1 << 32):
            raise Fault("invalid GuC message buffer")
        while head != tail:
            header = read(base + head)
            count = 1 + (header & 31)
            if count * 4 > (tail - head) % length or count < 2:
                raise Fault("truncated GuC message")
            action = header >> 16
            if action in (0x10, 0x20):
                if count != 3 or read(base + (head + 8) % length) != 0:
                    raise Fault("unsupported GuC stage")
                self.bell = read(self.pool + 24) if action == 0x10 else None
            elif action not in (0x4000, 0x3003):
                raise Fault(f"unsupported GuC action {action:x}")
            # These messages use the shared descriptor for completion.
            # Publish the status before the fence and consumer offset.
            fence = read(base + (head + 4) % length)
            engine.global_view(desc + 32, 4)[:] = struct.pack("<I", 0xf0000000)
            engine.global_view(desc + 28, 4)[:] = struct.pack("<I", fence)
            head = (head + count * 4) % length
            engine.global_view(desc + 16, 4)[:] = struct.pack("<I", head)

    def poll(self, engines):
        # The producer changes guest RAM without sending a register write.
        # Check the published tail even when the doorbell cookie stays zero.
        if not self.bell or self.failed:
            return
        engine = engines[0x2000]
        read = engine.global_dword
        try:
            if not read(self.bell) & 1:
                return
            process, queue, length = (read(self.pool + i) for i in (PROCESS, QUEUE, SIZE))
            if not process or not queue or read(process + 36) != 1:
                return
            head, tail = read(process + 12), read(process + 16)
            if (max(head, tail) >= length or length > 65536 or
                    (head | tail | queue | length) & 15 or length != read(process + 32)):
                raise Fault("invalid GuC work queue")
            if head != tail:
                item = struct.unpack('<4I', engine.global_view(queue + head, 16))
                if self.dispatch(engines, item):
                    engine.global_view(process + 12, 4)[:] = struct.pack("<I", (head + 16) % length)
        except Fault as fault:
            self.failed = True
            print(f"GuC stopped: {fault}", flush=True)

    def dispatch(self, engines, item):
        header, low, info, _ = item
        kind = header & 0x3ff
        if kind not in (3, 4) or (header >> 16 & 0x7ff) != 3:
            raise Fault(f"unsupported GuC work item {header:x}")
        if kind == 4:
            return True
        index = (header >> 10) & 63
        if index >= len(ENGINES) or ENGINES[index] not in engines or not low & 1:
            raise Fault(f"invalid GuC context {low:x} or engine {index}")
        engine = engines[ENGINES[index]]
        if engine.queue:
            return False
        # Each engine has 64 context records of 72 bytes. Only one runs
        # at a time. The work item supplies its image and tail in qwords.
        high = engine.global_dword(self.pool + 0x2c + 0x1200 * index)
        tail = ((info >> 18) & 0x1fff) * 8
        context = Context(engine, high << 32 | low)
        if tail >= context.size or context.head >= context.size:
            raise Fault(f"GuC ring out of bounds {context.head:x}..{tail:x}")
        context.tail = tail
        engine.global_view(context.state + 4 * RING_TAIL, 4)[:] = struct.pack("<I", tail)
        print(f"GuC {engine.name} ring {context.head} to {tail}", flush=True)
        context.guc = self
        engine.queue.append(context)
        return True
