#!/usr/bin/env python3
"""Emulated Intel Volume Management Device with an NVMe drive behind it.

    vmd.py --socket /tmp/vmd.sock --disk disk.raw [--bus 224] [--id 9a0b]
    qemu ... -device '{"driver":"vfio-user-pci","addr":"e.0",
              "socket":{"type":"unix","path":"/tmp/vmd.sock"}}'

Use --smart increasing with nvme_pair.rs or --smart reject-first or late-first with
nvme_recovery.rs. With --smart reset-first, nvme_reset.rs reads sector zero
on a private 128 MiB model disk to trigger a controller restart. SMART completions take at least 50 ms. Without the option
the controller continues to reject Get Log Page immediately.

The function is served over the vfio-user protocol. Its hidden bus has an empty
root port and one with the drive. Nothing has addresses at the start. The drive
answers only through a window that its bridge forwards, and reaches memory only
if every function on the way may. It proves nothing about real hardware.
"""
import argparse
import collections
import json
import mmap
import os
import select
import socket
import struct
import sys
import time

from i2c_pad import CONFIG, DMA_MAP, INFO, IRQ, READ, REGION, RESET, SET_IRQS, VERSION, WRITE, answer

MIB = 1 << 20
BARS = {0: 32 * MIB, 2: 32 * MIB, 4: MIB}
FLAGS = {0: 4, 2: 0, 4: 4}
MEMORY, MASTER = 2, 4


def log(*a):
    print(*a, flush=True)


class Header:
    """Configuration space of one function"""
    def __init__(self, vendor, device, code, writable, kind=0):
        self.data = bytearray(4096)
        struct.pack_into("<HH", self.data, 0, vendor, device)
        struct.pack_into("<I", self.data, 8, code << 8)
        self.data[14] = kind
        self.writable = {a for start, end in writable for a in range(start, end)}

    def get(self, at, form="<I"):
        return struct.unpack_from(form, self.data, at)[0]

    def write(self, at, data):
        for i, v in enumerate(data):
            if at + i in self.writable:
                self.data[at + i] = v

    def allows(self, bit):
        return self.get(4, "<H") & bit


class Port(Header):
    def __init__(self, child=None):
        super().__init__(0x8086, 0x9A09, 0x060400, [(4, 6), (0x18, 0x1B), (0x1C, 0x1E), (0x20, 0x30), (0x3E, 0x40)], 1)
        self.child = child
        struct.pack_into("<HH", self.data, 0x24, 0xFFF1, 1)  # leftovers of the firmware

    def forwards(self, address):
        base, end = self.get(0x20, "<H") & 0xFFF0, self.get(0x22, "<H") & 0xFFF0
        return self.allows(MEMORY) and base << 16 <= address < (end + 16 << 16)


class Drive(Header):
    SIZE = 0x4000

    def __init__(self, path, reach):
        super().__init__(0x144D, 0xA80A, 0x010802, [(4, 6), (0x10, 0x18)])
        self.data[0x10] = 4
        self.file = os.open(path, os.O_RDWR)
        self.sectors = os.fstat(self.file).st_size // 512
        self.reach = reach  # address, size -> memory of the computer
        self.smart = None
        self.stats = collections.Counter()
        self.reset()

    def reset(self):
        self.registers = {0x00: 63 | 1 << 16 | 20 << 24, 0x04: 0x20, 0x08: 0x10400}
        self.queues, self.done = {}, {}
        self.pending = None

    def write(self, at, data):
        super().write(at, data)
        low = self.get(0x10) & ~(self.SIZE - 1) | 4
        struct.pack_into("<I", self.data, 0x10, low)

    def base(self):
        return self.get(0x10, "<Q") & ~15

    def register(self, at, value=None):
        if value is None:
            return self.registers.get(at, 0)
        if at >= 0x1000:
            number = (at - 0x1000) // 4
            if number % 2 == 0:
                self.ring(number // 2, value)
            return 0
        if at not in (0x00, 0x04, 0x08, 0x1C):
            self.registers[at] = value
        if at == 0x14:
            if value & 1:
                sizes = self.registers.get(0x24, 0)
                address = lambda a: self.registers.get(a, 0) | self.registers.get(a + 4, 0) << 32
                self.queues[0] = [address(0x28), (sizes & 0xFFF) + 1, 0, 0]
                self.done[0] = [address(0x30), (sizes >> 16 & 0xFFF) + 1, 0, 1]
                self.registers[0x1C] = 1
                log("drive enabled")
            else:
                if self.smart == "reset-first" and self.pending and self.pending[3] is not None:
                    address, expected = self.pending[3]
                    if bytes(self.reach(address, 512)) != expected:
                        raise RuntimeError("SMART buffer changed before halt")
                    log("SMART buffer unchanged at halt", time.monotonic())
                self.reset()
        return 0

    def ring(self, number, tail):
        queue = self.queues.get(number)
        while queue and queue[2] != tail:
            command = bytes(self.reach(queue[0] + queue[2] * 64, 64))
            queue[2] = (queue[2] + 1) % queue[1]
            if (self.smart == "reset-first" and self.pending and number != 0
                    and command[0] == 2 and struct.unpack_from("<Q", command, 40)[0] == 0
                    and self.stats["smart"] == 1 and not self.stats["stalled"]):
                self.stats["stalled"] += 1
                log("Withholding first sector read during SMART", time.monotonic())
                continue
            status, result = self.run(number, command)
            done = self.done[queue[3]]
            entry = struct.pack("<IIHHHH", result, 0, queue[2], number, struct.unpack_from("<H", command, 2)[0],
                                status << 1 | done[3])
            slot = done[0] + done[2] * 16
            if self.smart and number == 0 and command[0] == 2:
                assert self.pending is None
                delay = 0.05
                if self.stats["smart"] == 1:
                    delay = {"late-first": 14, "reset-first": 90}.get(self.smart, delay)
                buffer = None
                if delay > 1:
                    address = struct.unpack_from("<Q", command, 24)[0]
                    buffer = (address, bytes(self.reach(address, 512)))
                self.pending = (time.monotonic() + delay, slot, entry, buffer)
            else:
                self.reach(slot, 16)[:] = entry
            done[2] = (done[2] + 1) % done[1]
            done[3] ^= done[2] == 0

    def pages(self, first, second, size):
        head = min(size, 4096 - first % 4096)
        out, left = [self.reach(first, head)], size - head
        if left > 4096:
            entries = struct.unpack(f"<{(left + 4095) // 4096}Q", self.reach(second, (left + 4095) // 4096 * 8))
        else:
            entries = [second] if left else []
        for page in entries:
            out.append(self.reach(page, min(left, 4096)))
            left -= 4096
        return out

    def run(self, queue, c):
        code = c[0]
        first, second = struct.unpack_from("<QQ", c, 24)
        words = struct.unpack_from("<6I", c, 40)
        if queue == 0:
            if self.smart and code == 2 and words[0] == 0x7f8002:
                assert struct.unpack_from("<I", c, 4)[0] == 0xffffffff
                self.stats["smart"] += 1
                kelvin = 299 + self.stats["smart"]
                # Even a plausible DMA payload must be ignored on error.
                refused = self.smart == "reject-first" and self.stats["smart"] == 1
                log("SMART", kelvin, "K", "refused" if refused else "ok", time.monotonic())
                page = bytearray(512)
                struct.pack_into("<H", page, 1, kelvin)
                self.reach(first, 512)[:] = page
                return (2 if refused else 0), 0
            elif code == 6:
                page = bytearray(4096)
                if words[0] & 255 == 1:
                    page[4:24] = b"TEST0001".ljust(20)
                    page[24:64] = b"VMD test drive".ljust(40)
                    page[77], page[525] = 5, 1
                else:
                    struct.pack_into("<Q", page, 0, self.sectors)
                    struct.pack_into("<I", page, 128, 9 << 16)
                self.reach(first, 4096)[:] = page
            elif code == 5:
                self.done[words[0] & 0xFFFF] = [first, (words[0] >> 16) + 1, 0, 1]
            elif code == 1:
                self.queues[words[0] & 0xFFFF] = [first, (words[0] >> 16) + 1, 0, words[1] >> 16]
            else:
                return 1, 0
            return 0, 0
        if code == 0:
            self.stats["flush"] += 1
            return 0, 0
        at, count = words[0] | words[1] << 32, (words[2] & 0xFFFF) + 1
        if code not in (1, 2) or at + count > self.sectors:
            log("bad command", code, at, count)
            return 0x80, 0
        views = self.pages(first, second, count * 512)
        if code == 1:
            os.pwritev(self.file, views, at * 512)
            self.stats["write"] += count
        else:
            os.preadv(self.file, views, at * 512)
            self.stats["read"] += count
        return 0, 0


class Vmd(Header):
    def __init__(self, ident, bus, path):
        super().__init__(0x8086, ident, 0x010400, [(4, 6), *((0x10 + b * 4, 0x18 + b * 4) for b in (0, 4)), (0x18, 0x1C)])
        self.first = bus
        for bar, flag in FLAGS.items():
            struct.pack_into("<I", self.data, 0x10 + bar * 4, flag)
        struct.pack_into("<HHHH", self.data, 0x40, 1, 0, {0: 0, 128: 1, 224: 2}[bus] << 8, 0)
        self.ram = []
        self.drive = Drive(path, self.reach)
        self.ports = {6 << 3: Port(), 6 << 3 | 1: Port(self.drive)}
        self.refused = collections.Counter()

    def write(self, at, data):
        super().write(at, data)
        for bar, flag in FLAGS.items():
            low = self.get(0x10 + bar * 4) & ~(BARS[bar] - 1) | flag
            struct.pack_into("<I", self.data, 0x10 + bar * 4, low)

    def reach(self, address, size):
        port = self.ports[6 << 3 | 1]
        if not all(f.allows(MASTER) for f in (self, port, self.drive)):
            raise RuntimeError("the drive may not reach memory")
        for start, length, view in self.ram:
            if start <= address and address + size <= start + length:
                return view[address - start:address - start + size]
        raise RuntimeError(f"no memory at {address:x}")

    def hidden(self, at):
        bus, function, register = self.first + (at >> 20), at >> 12 & 255, at & 4095
        if bus == self.first:
            return self.ports.get(function), register
        for port in self.ports.values():
            if port.data[0x19] == bus and function == 0 and port.data[0x18] == self.first:
                return port.child, register
        return None, register

    def registers(self, region, at, size, data=None):
        if region == 0:
            function, register = self.hidden(at)
            if function is None:
                return b"\xff" * size
            if data is None:
                return bytes(function.data[register:register + size])
            function.write(register, data)
            return None
        if region == 2:
            address = (self.get(0x18) & ~15) + at
            offset = address - self.drive.base()
            port = self.ports[6 << 3 | 1]
            if port.forwards(address) and self.drive.allows(MEMORY) and 0 <= offset < Drive.SIZE:
                for i in range(0, size, 4):
                    if data is not None:
                        self.drive.register(offset + i, int.from_bytes(data[i:i + 4], "little"))
                if data is None:
                    return b"".join(self.drive.register(offset + i).to_bytes(4, "little") for i in range(0, size, 4))
                return None
            self.refused[address & ~0xFFF] += 1
        return b"\xff" * size

    def message(self, command, body, fds):
        if command == VERSION:
            caps = {"capabilities": {"max_msg_fds": 8, "max_data_xfer_size": MIB}}
            return struct.pack("<HH", 0, 0) + json.dumps(caps).encode() + b"\0"
        if command == INFO:
            return struct.pack("<IIII", 16, 3, 9, 5)
        if command == REGION:
            index = struct.unpack_from("<I", body, 8)[0]
            size = {**BARS, CONFIG: 256}.get(index, 0)
            return struct.pack("<IIIIQQ", 32, 3 if size else 0, index, 0, size, 0)
        if command == IRQ:
            return struct.pack("<IIII", 16, 1, struct.unpack_from("<I", body, 8)[0], 0)
        if command == DMA_MAP:
            _, _, offset, address, size = struct.unpack_from("<IIQQQ", body)
            if fds:
                self.ram.append((address, size, memoryview(mmap.mmap(fds[0], size, offset=offset))))
            return b""
        if command == RESET:
            self.drive.reset()
            return b""
        if command in (READ, WRITE):
            at, region, size = struct.unpack_from("<QII", body)
            data = body[16:16 + size] if command == WRITE else None
            if region == CONFIG:
                if data is None:
                    return body[:16] + bytes(self.data[at:at + size])
                self.write(at, data)
                return body[:16]
            answered = self.registers(region, at, size, data)
            return body[:16] + (answered or b"" if data is None else b"")
        return b""


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--id", type=lambda v: int(v, 16), default=0x9A0B)
    p.add_argument("--bus", type=int, choices=(0, 128, 224), default=224)
    p.add_argument("--socket", required=True)
    p.add_argument("--disk", required=True)
    p.add_argument("--smart", choices=("increasing", "reject-first", "late-first", "reset-first"))
    args = p.parse_args()
    if os.path.exists(args.socket):
        os.unlink(args.socket)
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(args.socket)
    listener.listen(1)
    log("ready")
    device = Vmd(args.id, args.bus, args.disk)
    device.drive.smart = args.smart
    connection = listener.accept()[0]
    try:
        while True:
            pending = device.drive.pending
            timeout = None
            if pending:
                due, slot, entry, buffer = pending
                timeout = due - time.monotonic()
                if timeout <= 0:
                    if buffer is not None:
                        address, expected = buffer
                        if bytes(device.reach(address, 512)) != expected:
                            raise RuntimeError("SMART buffer changed before completion")
                        log("Delayed SMART buffer unchanged")
                    device.reach(slot, 16)[:] = entry
                    device.drive.pending = None
                    log("SMART completion", time.monotonic())
                    continue
            if select.select([connection], [], [], timeout)[0] and not answer(connection, device):
                break
    except (EOFError, ConnectionError):
        pass
    log("sectors:", dict(device.drive.stats), "refused:", dict(device.refused))


if __name__ == "__main__":
    sys.exit(main())
