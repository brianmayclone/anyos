# SPDX-License-Identifier: MIT
"""A modelled PCI card for QEMU, with the numbers and registers of a real one.

QEMU connects to it with `-device vfio-user-pci` (QEMU 10.1 or later). Every
access of a driver to the card arrives here, and the card reads and writes the
memory of the guest as a real one does. The guest needs shared memory, see
`Server.arguments`. Nothing here touches a card of this computer.
"""
import array
import json
import mmap
import os
import socket
import struct
import threading
import time

VERSION, MAP, UNMAP, DEVICE, REGION, _, INTERRUPTS, SET_INTERRUPTS, READ, WRITE = range(1, 11)
RESET, WRITES = 13, 15
CONFIG, REGIONS = 7, 9
REPLY, NO_REPLY, ERROR = 1, 0x10, 0x20


def config_space(vendor, device, subsystem, revision, bars, kind=0x028000, size=4096,
                 power=0x40, msi=0x50, express=0x70, msix=None):
    """`bars`: index -> (size, flags of the low bits). `msix`: (place, vectors,
    table, pending) with both tables in BAR 0."""
    c = bytearray(size)
    struct.pack_into("<HHHHBBH", c, 0, vendor, device, 0, 0x10, revision, kind & 0xff, kind >> 8)
    for index, (_, flags) in bars.items():
        struct.pack_into("<I", c, 0x10 + 4 * index, flags)
    struct.pack_into("<HH", c, 0x2c, *subsystem)
    c[0x34], c[0x3d] = power, 1
    struct.pack_into("<BBHHH", c, power, 1, msi, 0x0003, 0x0008, 0)
    struct.pack_into("<BBH", c, msi, 5, express, 1 << 7)
    struct.pack_into("<BBHIHHI", c, express, 0x10, msix[0] if msix else 0, 2, 0x8001, 0x2810, 0, 0x00045c12)
    struct.pack_into("<H", c, express + 0x12, 0x1012)
    if msix:
        place, vectors, table, pending = msix
        struct.pack_into("<BBHII", c, place, 0x11, 0, vectors - 1, table, pending)
    return c


class Card:
    """Registers that keep what is written. A model overrides `written`,
    `reading` and `step`."""

    def __init__(self, config, bars, trace=None, vectors=0):
        self.config, self.bars, self.vectors = config, bars, vectors
        self.memory = {index: bytearray(size) for index, (size, _) in bars.items()}
        self.maps, self.events = [], {}
        self.interrupts = 0
        self.trace, self.last, self.times, self.start = trace, None, 0, time.monotonic()

    def log(self, text):
        if not self.trace:
            return
        if text == self.last:
            self.times += 1
            return
        if self.times:
            self.trace.write(f"           {self.times} more times\n")
        self.trace.write(f"{time.monotonic() - self.start:9.4f}  {text}\n")
        self.last, self.times = text, 0

    def reg(self, at, bar=0):
        return struct.unpack_from("<I", self.memory[bar], at)[0]

    def put(self, at, value, bar=0):
        struct.pack_into("<I", self.memory[bar], at, value & 0xffffffff)

    def reading(self, bar, at, size):
        pass

    def written(self, bar, at, size, old):
        pass

    def step(self):
        """Called after every access and about each millisecond."""

    def reset(self):
        for memory in self.memory.values():
            memory[:] = bytes(len(memory))

    def _place(self, address, size):
        for start, length, memory in self.maps:
            if start <= address and address + size <= start + length:
                return memory, address - start
        known = ", ".join(f"{start:#x}+{length:#x}" for start, length, _ in self.maps)
        raise LookupError(f"the card would reach {address:#x}, {size} bytes, known: {known}")

    def dma_read(self, address, size):
        memory, at = self._place(address, size)
        return bytes(memory[at:at + size])

    def dma_write(self, address, data):
        memory, at = self._place(address, len(data))
        memory[at:at + len(data)] = data

    def interrupt(self, vector=0):
        """MSI-X if the guest uses it, then MSI, then the line."""
        for index in (2, 1, 0):
            if self.events.get(index):
                fd = self.events[index].get(vector if index == 2 else 0)
                self.log(f"INTERRUPT kind {index} vector {vector}{'' if fd else ' without a receiver'}")
                if fd:
                    self.interrupts += 1
                    os.write(fd, struct.pack("<Q", 1))
                return


class Server:
    def __init__(self, card, path):
        self.card, self.path, self.lock, self.failure = card, str(path), threading.RLock(), None
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(self.path)
        self.listener.listen(1)
        self.ended = False
        threading.Thread(target=self._serve, daemon=True).start()

    def arguments(self, memory_mib):
        address = json.dumps({"driver": "vfio-user-pci", "id": "card0",
                              "socket": {"type": "unix", "path": self.path}})
        return ["-object", f"memory-backend-memfd,id=shared,size={memory_mib}M,share=on",
                "-machine", "memory-backend=shared", "-device", address]

    def _tick(self):
        while not self.ended:
            time.sleep(.001)
            with self.lock:
                self._guard(self.card.step)

    def _guard(self, work, *args):
        try:
            return work(*args)
        except Exception as error:  # noqa: BLE001 - the guest must not hang because of a model
            self.failure = self.failure or repr(error)
            self.card.log(f"MODEL {error!r}")

    def _serve(self):
        connection, _ = self.listener.accept()
        threading.Thread(target=self._tick, daemon=True).start()
        fds = []

        def take(size):
            """Exactly this much: what comes along as descriptors belongs to this message."""
            data = b""
            while len(data) < size:
                part, extra, _, _ = connection.recvmsg(size - len(data), socket.CMSG_SPACE(64 * 4))
                if not part:
                    raise EOFError
                data += part
                for level, kind, value in extra:
                    if (level, kind) == (socket.SOL_SOCKET, socket.SCM_RIGHTS):
                        fds.extend(array.array("i", value[:len(value) // 4 * 4]))
            return data

        try:
            while True:
                number, command, size, flags, _ = struct.unpack("<HHIII", take(16))
                body = take(size - 16)
                with self.lock:
                    answer = self._answer(command, body, fds)
                while fds:
                    os.close(fds.pop())
                if flags & NO_REPLY:
                    continue
                failed = answer is None
                answer = answer or b""
                connection.sendall(struct.pack("<HHIII", number, command, 16 + len(answer),
                                               REPLY | (ERROR if failed else 0), 22 if failed else 0) + answer)
        except (EOFError, ConnectionError):
            pass
        finally:
            self.ended = True
            connection.close()

    def _answer(self, command, body, fds):
        card = self.card
        if command == VERSION:
            return body[:4] + json.dumps({"capabilities": {
                "max_msg_fds": 8, "max_data_xfer_size": 1 << 20, "pgsizes": 4096}}).encode() + b"\0"
        if command == MAP:
            _, _, offset, address, size = struct.unpack_from("<IIQQQ", body)
            if fds:
                fd = fds.pop(0)
                try:
                    card.maps.append((address, size, mmap.mmap(fd, size, offset=offset)))
                except OSError as error:  # registers of another device, not memory
                    card.log(f"not memory: {address:#x}, {size:#x} bytes, {error.strerror}")
                finally:
                    os.close(fd)
            return b""
        if command == UNMAP:
            _, _, address, size = struct.unpack_from("<IIQQ", body)
            card.maps = [m for m in card.maps if not address <= m[0] < address + size]
            return body
        if command == DEVICE:
            return struct.pack("<IIII", 16, 3, REGIONS, 5)
        if command == REGION:
            index = struct.unpack_from("<I", body, 8)[0]
            size = len(card.config) if index == CONFIG else card.bars.get(index, (0, 0))[0]
            return struct.pack("<IIIIQQ", 32, 3 if size else 0, index, 0, size, 0)
        if command == INTERRUPTS:
            index = struct.unpack_from("<I", body, 8)[0]
            return struct.pack("<IIII", 16, 1 | (6 if index == 0 else 0), index,
                               card.vectors if index == 2 else 1 if index < 2 else 0)
        if command == SET_INTERRUPTS:
            _, flags, index, start, count = struct.unpack_from("<IIIII", body)
            held = card.events.setdefault(index, {})
            if flags & 32:
                for vector in range(start, start + count) if count else list(held):
                    if vector in held:
                        os.close(held.pop(vector))
                    if flags & 4 and fds:
                        held[vector] = fds.pop(0)
                card.log(f"interrupts of kind {index}: vectors {sorted(held)}")
            return b""
        if command in (READ, WRITE):
            at, region, size = struct.unpack_from("<QII", body)
            memory = card.config if region == CONFIG else card.memory.get(region)
            if memory is None or at + size > len(memory):
                return None
            if command == READ:
                if region != CONFIG:
                    self._guard(card.reading, region, at, size)
                data = bytes(memory[at:at + size])
                if region != CONFIG:
                    card.log(f"R{region} {at:05x} {int.from_bytes(data, 'little'):0{size * 2}x}")
                    self._guard(card.step)
                return body[:16] + data
            self._write(region, at, body[16:16 + size])
            return body[:16]
        if command == WRITES:
            count = struct.unpack_from("<Q", body)[0]
            for i in range(count):
                at, region, size = struct.unpack_from("<QII", body, 8 + 24 * i)
                self._write(region, at, body[24 + 24 * i:24 + 24 * i + size])
            return struct.pack("<Q", count)
        if command == RESET:
            card.log("RESET")
            card.reset()
            return b""
        return None

    def _write(self, region, at, data):
        card = self.card
        if region == CONFIG:
            card.config[at:at + len(data)] = data
            return
        memory = card.memory[region]
        old = bytes(memory[at:at + len(data)])
        memory[at:at + len(data)] = data
        card.log(f"W{region} {at:05x} {int.from_bytes(data, 'little'):0{len(data) * 2}x}")
        self._guard(card.written, region, at, len(data), int.from_bytes(old, "little"))
        self._guard(card.step)
