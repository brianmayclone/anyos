#!/usr/bin/env python3
"""Emulated Bluetooth radio for vendor drivers, attached to QEMU over usbredir.

    bt_radio.py [--port 18090] [--operational] [--slow MS] intel|mediatek|qualcomm|broadcom
    qemu ... -device qemu-xhci,id=xh -chardev socket,id=red,host=127.0.0.1,port=18090 \\
             -device usb-redir,chardev=red,bus=xh.0

It shows whether a driver reaches the firmware load and hands requests through.
It accepts any firmware and proves nothing about a physical radio. The commands
follow the public Linux drivers.
"""
import argparse
import socket
import struct
import sys
import time

HELLO, CONNECT, DISCONNECT, RESET, IFACES, EPS = 0, 1, 2, 3, 4, 5
SET_CONFIG, GET_CONFIG, CONFIG, SET_ALT, GET_ALT, ALT = 6, 7, 8, 9, 10, 11
START_INT, STOP_INT, INT_STATUS, CANCEL = 15, 16, 17, 21
CONTROL, BULK, INTERRUPT = 100, 101, 103


def log(*a):
    print(f"{time.monotonic() % 1000:8.3f}", *a, flush=True)


class Intel:
    """Wireless-AC 201: HCI commands in operation, sealed firmware before"""
    # Tells on its own that the last piece has arrived
    CONFIRMS = True
    vendor, product, release = 0x8087, 0x0026, 0x0002
    ADDRESS = bytes.fromhex("0605040302a0")

    def __init__(self, operational):
        self.running = operational
        self.received = 0
        self.kinds = {}

    def version(self):
        # Platform, chip, its revision, then loader 0.4 of week 30 in 2018
        if self.running:
            return bytes([0, 0x37, 0x13, 0x00, 0x23, 0x04, 100, 20, 22, 0])
        return bytes([0, 0x37, 0x13, 0x00, 0x06, 0x04, 0, 30, 18, 0])

    def command(self, op, data, bulk):
        """Answers as (packet, over bulk)"""
        if op == 0xFC05:
            return [(self.version(), False)]
        if op == 0xFC0D:  # boot parameters
            # Device revision, then locks and the oldest firmware it takes
            body = bytes([0, 0, 0, 0]) + struct.pack("<H", 2) + bytes([1, 0, 0, 1, 1, 0])
            return [(body + self.ADDRESS + bytes([1, 10, 14, 0, 0]), False)]
        if op == 0xFC09:  # a piece of the firmware
            self.received += len(data) - 1
            kind = data[0]
            self.kinds[kind] = self.kinds.get(kind, 0) + 1
            return [(b"\0", bulk)]
        if op == 0xFC01:  # start the firmware
            # Fourth byte: 1 starts the loaded firmware, others the loader.
            self.running = data[3:4] == b"\1"
            log("start", "firmware" if self.running else "loader", self.received, "bytes,", self.kinds)
            self.received, self.kinds = 0, {}
            if not self.running:
                return [("again", None)]  # leaves the bus and comes back
            # Started: free commands, source of the start, kind, reason, settings
            return [("event", bytes([0xFF, 7, 0x02, 0, 1, 1, 0, 0, 0]))]
        return None


class MediaTek:
    """MT7921: registers over vendor requests, firmware in WMT packets whose
    answers the driver fetches itself"""
    CONFIRMS = False
    vendor, product, release = 0x0E8D, 0x7961, 0x0100
    ADDRESS = bytes.fromhex("0605040302b0")
    # The last one says that the reset is done.
    REGISTERS = {0x70002510: 0x100, 0x70010200: 0x7961, 0x80021004: 0x8A00, 0x70010204: 0x8A10,
                 0x70010208: 1}

    def __init__(self, operational):
        self.running = True
        self.received = 0
        self.kinds = {}
        self.loaded = operational
        self.sections = 0
        self.answers = []

    def control(self, kind, request, value, index, data, length):
        if kind & 0x80 and request == 0x01 and value == 0x30:
            return self.answers.pop(0)[:length] if self.answers else b""
        if kind & 0x80 and length == 4:
            register = value << 16 | index
            found = self.REGISTERS.get(register, 0)
            log("read", hex(kind), hex(request), hex(register), "->", hex(found))
            return struct.pack("<I", found)
        log("vendor", hex(kind), hex(request), hex(value), hex(index), data[:16].hex(" "), length)
        return bytes(length) if kind & 0x80 else b""

    def command(self, op, data, bulk):
        if op != 0xFC6F:
            return None
        # Direction, operation and length, then the content
        _, code, size = struct.unpack_from("<BBH", data)
        body = data[4:4 + size]
        self.kinds[code] = self.kinds.get(code, 0) + 1
        status = 0
        if code == 1:
            # A section: 0 asks for its state. Then come 1 first, 2 more, 3 last.
            self.sections += body[0] == 3
            self.received += len(body) - 1 if body[0] else 0
        elif code == 6:
            # Switch the radio on. The question afterwards says that it is.
            self.loaded |= self.sections > 0
            log("firmware complete", self.received, "bytes,", self.sections, "sections")
        self.answers.append(bytes([0xE4, 5, 2, code, 1, 0, status]))
        return []

    def packet(self, data):
        """Firmware on the data pipe: a command with 16 bits for its length"""
        # Only the first piece of a section has a head, the others are plain.
        if data[:2] == b"\x6f\xfc":
            self.command(0xFC6F, data[4:], True)
        elif self.kinds.get(1):
            self.received += len(data)
        else:
            return False
        return True


class Qualcomm:
    """QCA6174: takes a patch and a table with settings on the data pipe"""
    CONFIRMS = False
    vendor, product, release = 0x0CF3, 0xE360, 0x0001
    ADDRESS = bytes.fromhex("060504030201")
    ROM = 0x00000302
    CLOCK = 7  # 48 MHz

    def __init__(self, operational):
        self.running = True
        self.received = 0
        self.kinds = {}
        self.state = 0xC0 if operational else 0
        self.left = 0

    def control(self, kind, request, value, index, data, length):
        log("vendor", hex(kind), hex(request), hex(value), hex(index), data[:24].hex(" "), length)
        if kind & 0x80 and request == 5:
            return bytes([self.state])[:length]
        if kind & 0x80 and request == 9:
            # Versions of the chip, the patch and the running code, then the clock
            patch = 0x0111 if self.state & 0x80 else 0
            return (struct.pack("<IIIB", self.ROM, patch, 0, self.CLOCK) + bytes(16))[:length]
        if request == 1 and data:
            # The head of a file. The first one is the patch.
            self.kind = 0x40 if self.state & 0x80 else 0x80
            self.left = -1
            self.kinds[self.kind] = len(data)
        return bytes(length) if kind & 0x80 else b""

    def command(self, op, data, bulk):
        return None

    def packet(self, data):
        if not self.left:
            return False
        self.received += len(data)
        self.kinds[self.kind] += len(data)
        self.state |= self.kind
        return True


class Broadcom:
    """BCM20702A1: a small loader takes records of a hex file as commands"""
    CONFIRMS = False
    vendor, product, release = 0x0B05, 0x17CB, 0x0112
    ADDRESS = bytes.fromhex("0605040302c0")

    def __init__(self, operational):
        self.running = True
        self.received = 0
        self.kinds = {}
        self.build = 0x1000 if not operational else 0x16D7

    def command(self, op, data, bulk):
        self.kinds[op] = self.kinds.get(op, 0) + 1
        if op == 0x1001:
            # Version 4.0, the build of the firmware, Broadcom, sub version
            return [(struct.pack("<BBHBHH", 0, 6, self.build, 6, 15, 0x220E), False)]
        if op == 0xFC2E:  # wait for firmware
            self.running = False
        elif op == 0xFC4C:  # write memory
            self.received += len(data) - 4
        elif op == 0xFC4E:  # start what was written
            log("firmware complete", self.received, "bytes")
            self.build = 0x16D7
            self.running = True
            # The firmware reports itself after the answer.
            return [(b"\0", False), ("event", bytes([0xFF, 2, 0x1E, 0]))]
        elif op == 0xFC79:  # type of the chip
            return [(bytes([0, 63, 0, 0, 0, 0, 0]), False)]
        else:
            return None
        return [(b"\0", False)]


class Radio:
    # Endpoint: address, kind (1 iso, 2 bulk, 3 interrupt), interval, interface, size
    ENDPOINTS = [(0x81, 3, 1, 0, 64), (0x02, 2, 1, 0, 64), (0x82, 2, 1, 0, 64),
                 (0x03, 1, 1, 1, 0), (0x83, 1, 1, 1, 0)]
    SIZES = [0, 9, 17, 25, 33, 49, 63]

    def __init__(self, chip, sock):
        self.chip, self.sock = chip, sock
        self.reading, self.events, self.waiting, self.bulk = False, [], [], []
        self.sequence = 0
        self.announced = False

    def descriptors(self):
        c = self.chip
        device = struct.pack("<BBHBBBBHHHBBBB", 18, 1, 0x201, 0xE0, 1, 1, 64,
                             c.vendor, c.product, c.release, 0, 0, 0, 1)
        body = bytes([9, 4, 0, 0, 3, 0xE0, 1, 1, 0])
        for a, k, i, _, s in self.ENDPOINTS[:3]:
            body += struct.pack("<BBBBHB", 7, 5, a, k, s, i)
        for alt, size in enumerate(self.SIZES):
            body += bytes([9, 4, 1, alt, 2, 0xE0, 1, 1, 0])
            for a in (0x03, 0x83):
                body += struct.pack("<BBBBHB", 7, 5, a, 1, size, 1)
        return device, struct.pack("<BBHBBBBB", 9, 2, 9 + len(body), 2, 1, 0, 0xE0, 50) + body

    def send(self, kind, body, number=0):
        # Only the greeting has a short number.
        head = "<III" if kind == HELLO else "<IIQ"
        self.sock.sendall(struct.pack(head, kind, len(body), number) + body)

    def hello(self):
        # Device release, endpoint sizes, long numbers and long bulk transfers
        caps = 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6
        self.send(HELLO, b"anyOS test radio".ljust(64, b"\0") + struct.pack("<I", caps))

    def attach(self):
        kinds, intervals, owners, sizes = [255] * 32, [0] * 32, [0] * 32, [0] * 32
        kinds[0] = kinds[16] = 0
        sizes[0] = sizes[16] = 64
        for a, k, i, n, s in self.ENDPOINTS:
            e = (a & 15) + (16 if a & 0x80 else 0)
            kinds[e], intervals[e], owners[e], sizes[e] = k, i, n, s
        self.send(EPS, bytes(kinds + intervals + owners) + struct.pack("<32H", *sizes))
        pad = lambda *v: bytes(v).ljust(32, b"\0")
        self.send(IFACES, struct.pack("<I", 2) + pad(0, 1) + pad(0xE0, 0xE0) + pad(1, 1) + pad(1, 1))
        c = self.chip
        self.send(CONNECT, struct.pack("<BBBBHHH", 1, 0xE0, 1, 1, c.vendor, c.product, c.release))
        log("radio attached")

    def event(self, packet):
        log("event", packet[:40].hex(" "))
        for i in range(0, len(packet), 64):
            self.events.append(packet[i:i + 64])
        if len(packet) % 64 == 0:
            self.events.append(b"")
        self.flush()

    def flush(self):
        while self.reading and self.events:
            data = self.events.pop(0)
            self.sequence += 1
            self.send(INTERRUPT, struct.pack("<BBH", 0x81, 0, len(data)) + data, self.sequence)
        while self.waiting and self.bulk:
            number, room = self.waiting.pop(0)
            data = self.bulk.pop(0)[:room]
            self.send(BULK, struct.pack("<BBHIH", 0x82, 0, len(data), 0, 0) + data, number)

    def command(self, packet, bulk=False):
        op, size = struct.unpack_from("<HB", packet)
        data = packet[3:3 + size]
        if op not in (0xFC09, 0xFC4C) or self.chip.received % 65536 < 252:
            log("command", hex(op), data[:24].hex(" "), "over bulk" if bulk else "")
        answers = self.chip.command(op, data, bulk)
        if answers is None:
            answers = [(self.standard(op, data), False)]
        for body, over in answers:
            if body == "again":
                self.send(DISCONNECT, b"")
                self.reading, self.waiting, self.events, self.bulk = False, [], [], []
                log("radio leaves the bus")
                time.sleep(0.5)
                self.attach()
                continue
            if body == "event":
                self.event(over)
                continue
            packet = bytes([0x0E, 3 + len(body), 1]) + struct.pack("<H", op) + body
            if over:
                self.bulk.append(packet)
                self.flush()
            else:
                self.event(packet)

    def standard(self, op, data):
        return {
            0x1001: bytes([0, 0x0B, 0, 0, 0x0B, 2, 0, 0, 0]),
            0x1003: bytes([0]) + bytes.fromhex("bffe8ffedbff7b87"),
            0x1005: bytes([0, 0xFD, 3, 0x40, 4, 0, 1, 0]),
            0x1009: bytes([0]) + getattr(self.chip, "ADDRESS", bytes(6)),
        }.get(op, b"\0")

    def control(self, number, body):
        ep, request, kind, _, value, index, length = struct.unpack_from("<BBBBHHH", body)
        data = body[10:]
        answer = b""
        device, config = self.descriptors()
        if kind & 0x80:
            if request == 6:
                answer = {1: device, 2: config}.get(value >> 8, b"")[:length]
            elif kind & 0x60 == 0x40 and hasattr(self.chip, "control"):
                answer = self.chip.control(kind, request, value, index, b"", length)
            elif request in (0, 8, 10):
                answer = bytes(length)
        elif kind & 0x60 == 0x40 and hasattr(self.chip, "control"):
            self.chip.control(kind, request, value, index, data, len(data))
        size = len(answer) if kind & 0x80 else len(data)
        self.send(CONTROL, struct.pack("<BBBBHHH", ep, request, kind, 0, value, index, size) + answer, number)
        # MediaTek's own commands have the request number 1, Qualcomm's 0xe0.
        if kind & 0x60 == 0x20 and data and (request in (0, 0xE0) or (request, value) == (1, 0x30)):
            self.command(data)
        elif kind & 0x60 == 0x20:
            log("class", hex(kind), hex(request), hex(value), hex(index), data[:16].hex(" "), length)

    def message(self, kind, number, body):
        if kind == HELLO and not self.announced:
            self.announced = True
            self.attach()
        elif kind == SET_CONFIG:
            self.send(CONFIG, bytes([0, body[0]]), number)
        elif kind == GET_CONFIG:
            self.send(CONFIG, bytes([0, 1]), number)
        elif kind == SET_ALT:
            self.send(ALT, bytes([0, body[0], body[1]]), number)
        elif kind == GET_ALT:
            self.send(ALT, bytes([0, body[0], 0]), number)
        elif kind in (START_INT, STOP_INT):
            self.reading = kind == START_INT
            self.send(INT_STATUS, bytes([0, body[0]]), number)
            self.flush()
        elif kind == CANCEL:
            for w in [w for w in self.waiting if w[0] == number]:
                self.waiting.remove(w)
                self.send(BULK, struct.pack("<BBHIH", 0x82, 1, 0, 0, 0), number)
        elif kind == CONTROL:
            self.control(number, body)
        elif kind == BULK:
            ep, _, size, _, high = struct.unpack_from("<BBHIH", body)
            if ep & 0x80:
                self.waiting.append((number, size))
                self.flush()
            else:
                time.sleep(self.slow)
                self.send(BULK, struct.pack("<BBHIH", ep, 0, size, 0, high), number)
                data = body[10:]
                # Before the firmware runs, commands arrive here.
                if not self.chip.running and data[1:2] == b"\xfc" and len(data) == 3 + data[2]:
                    self.command(data, True)
                elif not (hasattr(self.chip, "packet") and self.chip.packet(data)):
                    log("data", data[:32].hex(" "))
        elif kind == RESET:
            log("port reset")

    def serve(self):
        self.hello()
        buf = b""
        while True:
            # A busy computer pauses for up to a second in the middle.
            self.sock.settimeout(2 if self.chip.received and self.chip.CONFIRMS else None)
            try:
                part = self.sock.recv(65536)
            except TimeoutError:
                # The last piece has arrived: the signature is good.
                log("firmware complete", self.chip.received, "bytes,", self.chip.kinds)
                self.chip.received = 0
                self.event(bytes([0xFF, 5, 6, 0, 9, 0xFC, 0]))
                continue
            if not part:
                return
            buf += part
            while len(buf) >= 12:
                kind, size = struct.unpack_from("<II", buf)
                head = 12 if kind == HELLO else 16
                if len(buf) < head + size:
                    break
                number = int.from_bytes(buf[8:head], "little")
                body, buf = buf[head:head + size], buf[head + size:]
                self.message(kind, number, body)


CHIPS = {"intel": Intel, "mediatek": MediaTek, "qualcomm": Qualcomm, "broadcom": Broadcom}


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("chip", choices=CHIPS)
    cli.add_argument("--port", type=int, default=18090)
    cli.add_argument("--operational", action="store_true", help="firmware runs already")
    cli.add_argument("--slow", type=int, default=0, metavar="MS",
                     help="accept each packet after this time, as a chip that writes its firmware")
    args = cli.parse_args()
    Radio.slow = args.slow / 1000
    with socket.create_server(("127.0.0.1", args.port)) as server:
        while True:
            sock, _ = server.accept()
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            try:
                Radio(CHIPS[args.chip](args.operational), sock).serve()
            except ConnectionError:
                pass
            log("radio detached")


if __name__ == "__main__":
    sys.exit(main())
