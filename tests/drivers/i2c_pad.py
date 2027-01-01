#!/usr/bin/env python3
"""Emulated Intel serial IO controller (I2C) with a precision touchpad.

    i2c_pad.py [--id 02e8] [--socket /tmp/pad.sock] [--control 18391]
    qemu ... -device '{"driver":"vfio-user-pci","addr":"15.0",
              "socket":{"type":"unix","path":"/tmp/pad.sock"}}'
             -device '{"driver":"vfio-user-pci","addr":"5.0",
              "socket":{"type":"unix","path":"/tmp/pad.sock.line"}}'

The devices are PCI functions served over the vfio-user protocol. The controller
follows the public DesignWare register layout and has a shared interrupt pin.
The second function has no registers, its pin is the line of the touchpad.
The control port takes lines such as "touch 1000 1000", "move 200 50" (in
steps), "palm 2000 2000" (tip without confidence), "press", "release", "lift", "fail 1" (transfers without an answer) and
"slow 100" (milliseconds for the next read). After "stall" the controller ends no
transfer until its registers are switched off and on. It proves nothing about real hardware.
"""
import argparse
import array
import json
import os
from pathlib import Path
import select
import socket
import struct
import sys
import time

VERSION, DMA_MAP, DMA_UNMAP, INFO, REGION, IRQ, SET_IRQS = 1, 2, 3, 4, 5, 7, 8
READ, WRITE, DMA_READ, DMA_WRITE, RESET = 9, 10, 11, 12, 13
CONFIG = 7
BAR = 0x1000


def log(*a):
    print("%8.3f" % (time.monotonic() % 1000), *a, flush=True)


class Pad:
    """HID over I2C, protocol 1.0"""
    ADDRESS, DESCRIPTOR = 0x2C, int(os.environ.get("PADREG", "0x20"), 16)
    REPORT = bytes.fromhex(Path(__file__).with_name("precision.hex").read_text())
    ROOM = 64
    IDS = (0x06CB, 0xCE00)

    def __init__(self):
        self.queue = []
        self.precision = self.awake = False
        self.x = self.y = 2000
        self.down = self.button = False
        self.fail = self.slow = 0

    @property
    def attention(self):
        return bool(self.queue)

    def write(self, data):
        """One write; returns what a read after a repeated start gives."""
        if not data:
            return b""
        register = int.from_bytes(data[:2], "little")
        if register == self.DESCRIPTOR:
            return struct.pack("<13HI", 30, 0x100, len(self.REPORT), 0x21, 0x24, self.ROOM,
                               0, 0, 0x22, 0x23, *self.IDS, 1, 0)
        if register == 0x21:
            return self.REPORT
        if register == 0x22 and len(data) >= 4:
            low, code = data[2], data[3] & 15
            if code == 8:
                self.awake = low & 1 == 0
                log("pad", "on" if self.awake else "asleep")
            elif code == 1:
                log("pad reset")
                self.queue, self.precision = [b"\0\0"], False
            elif code == 3:  # set a report: register, length, number, value
                self.set_report(data)
                log("pad report", data.hex(" "), "precision" if self.precision else "")
            elif code == 2:
                return struct.pack("<HBB", 4, low & 15, 3 if self.precision else 0)
        return b""

    def set_report(self, data):
        self.precision = data == bytes.fromhex("22 00 3f 03 11 23 00 04 00 11 03")

    def read(self, size):
        if self.slow:
            time.sleep(self.slow / 1000)
            self.slow = 0
        if not self.queue:
            return bytes(size)
        return self.queue.pop(0).ljust(size, b"\0")

    def finger(self, confident=True):
        if not self.precision:
            log("pad has no precision mode, nothing sent")
            return
        body = self.contact(confident)
        self.queue.append(struct.pack("<H", len(body) + 2) + body)

    def contact(self, confident):
        bits = (1 | int(confident) << 1 if self.down else 0) | 1 << 2
        one = struct.pack("<BHH", bits, self.x & 0xFFF, self.y & 0xFFF)
        return bytes([4]) + one + bytes(5) + bytes([int(self.down) | int(self.button) << 4])

    def order(self, words):
        name, *rest = words
        numbers = [int(w) for w in rest]
        if name in ("touch", "palm"):
            self.x, self.y = numbers
            self.down = True
            self.finger(confident=name == "touch")
        elif name in ("palm-cycle", "finger-cycle"):
            # Queue the whole sequence before the next controller read.
            for pos in (100, 1100, 2100):
                self.x = self.y = pos
                self.down = True
                self.finger(confident=pos != 1100 or name == "finger-cycle")
        elif name == "move":
            for _ in range(20):
                self.x += numbers[0] // 20
                self.y += numbers[1] // 20
                self.finger()
        elif name in ("press", "release"):
            self.button = name == "press"
            self.finger()
        elif name == "fail":  # so many transfers get no answer
            self.fail = numbers[0]
            self.finger()
        elif name == "slow":  # milliseconds that the next read takes
            self.slow = numbers[0]
            self.finger()
        elif name == "lift":
            self.down = False
            self.finger()


class ElanPad(Pad):
    """Existing 04F3:313A HID fixture with synthetic single-contact input."""
    IDS = (0x04F3, 0x313A)
    REPORT = bytes.fromhex(Path(__file__).with_name("elan_touchpad.hex").read_text())

    def set_report(self, data):
        if data == bytes.fromhex("22 00 33 03 23 00 05 00 03 03 00"):
            self.precision = True
        elif data != bytes.fromhex("22 00 35 03 23 00 05 00 05 03 00"):
            raise ValueError(f"unexpected ELAN feature report {data.hex()}")

    def contact(self, confident):
        # Confidence precedes tip. The contact ID occupies the high nibble.
        flags = int(self.down and confident) | int(self.down) << 1 | int(self.button) << 2 | 0x10
        x, y = self.x * 3799 // 4095, self.y * 1771 // 4095
        return struct.pack("<BBHH2xB3x", 4, flags, x, y, int(self.down))


class ElanOwnPad(Pad):
    """A touchpad with the protocol of ELAN instead of HID: product 0x31, chip 7,
    3200 x 1800 units, old report format"""
    REGISTERS = {0x100: b"\0\1", 0x101: b"\x31\0", 0x103: b"\0\7", 0x104: b"\x10\0",
                 0x106: struct.pack("<H", 3200), 0x107: struct.pack("<H", 1800)}

    def write(self, data):
        register = int.from_bytes(data[:2], "little")
        if len(data) == 2:
            if register in (1, 2):
                return bytes([30 if register == 1 else 158]) + bytes(157)
            return self.REGISTERS[register]
        value = int.from_bytes(data[2:4], "little")
        if (register, value) == (5, 0x100):
            log("pad reset")
            self.queue, self.precision, self.awake = [b"\0\0"], False, False
        elif (register, value) in ((5, 0x800), (5, 0x801)):
            self.awake = value == 0x800
            log("pad", "on" if self.awake else "asleep")
        elif (register, value) == (0x300, 1):
            self.precision = True
            log("pad absolute")
        else:
            raise ValueError(f"unexpected ELAN write {data.hex()}")
        return b""

    def finger(self, confident=True):
        if not self.precision or not self.awake:
            log("pad is not started, nothing sent")
            return
        x, y = self.x * 3200 // 4095, 1800 - self.y * 1800 // 4095
        info = int(self.button) | (8 if self.down else 0)
        place = bytes([x >> 8 << 4 | y >> 8, x & 255, y & 255, 0x22, 40]) if self.down else b""
        self.queue.append((b"\x22\0\x5d" + bytes([info]) + place).ljust(34, b"\0"))


class Controller:
    """DesignWare core with its FIFOs"""
    DEPTH = 64

    def __init__(self, pad):
        self.pad = pad
        self.registers = {0x00: 0x7F, 0x04: 0x55, 0x14: 0x190, 0x18: 0x1D6, 0x1C: 0x3C, 0x20: 0x82,
                          0x30: 0x8FF, 0x204: 0, 0x2FC: 0x200,
                          0x208: 0x05000000}  # both lines of the bus are high
        self.raw = 0
        self.sent, self.answer, self.input = b"", None, []
        self.source = 0
        self.hold = False
        self.stalled = False  # until its registers are switched off once
        self.taken = self.given = 0  # bytes that the pad has taken and given
        self.log = os.environ.get("PADLOG")

    def status(self):
        on = self.registers.get(0x6C, 0) & 1
        # The transmit FIFO drains at once, so it is always empty.
        state = self.raw & ~0x14
        if on and self.registers.get(0x3C, 0) >= 0:
            state |= 0x10
        if self.hold:  # sent everything, and no stop yet
            state |= 0x2000
        if len(self.input) > self.registers.get(0x38, 0):
            state |= 4
        return state

    def read(self, at):
        if at == 0x10:
            return self.input.pop(0) if self.input else 0
        if at in (0x2C, 0x34):
            state = self.status()
            if at == 0x34 and state & 0x40 and self.source == 1:
                log("abort observed", hex(self.registers[0x04] & 0x3FF))
            return state & self.registers.get(0x30, 0) if at == 0x2C else state
        if at in (0x218, 0x21C):  # counters that a read clears
            name = "taken" if at == 0x218 else "given"
            count = getattr(self, name)
            setattr(self, name, 0)
            return count
        clears = {0x40: 0xFEB, 0x44: 1, 0x48: 2, 0x4C: 8, 0x50: 0x20, 0x54: 0x40, 0x58: 0x80,
                  0x5C: 0x100, 0x60: 0x200, 0x64: 0x400, 0x68: 0x800}
        if at in clears:
            hit = bool(self.raw & clears[at])
            self.raw &= ~clears[at]
            if at in (0x40, 0x54):
                self.source = 0
            return int(hit)
        fixed = {0x70: 6 | (8 if self.input else 0), 0x74: 0, 0x78: len(self.input), 0x80: self.source,
                 0x9C: self.registers.get(0x6C, 0) & 1, 0xF4: 0x3F3FEE, 0xF8: 0x3132322A, 0xFC: 0x44570140}
        return fixed.get(at, self.registers.get(at, 0))

    def write(self, at, value):
        if at == 0x10:
            return self.push(value)
        self.registers[at] = value
        if at == 0x6C and not value & 1:
            self.sent, self.answer, self.input, self.raw = b"", None, [], 0
            self.hold = False
        if at == 0x6C and value & 2:  # abort
            self.registers[at] = value & ~2
            self.raw |= 0x40

    def push(self, value):
        if self.stalled:
            return
        if self.registers.get(0x04, 0) & 0x3FF != self.pad.ADDRESS:
            self.raw |= 0x240  # nobody answers: abort and stop
            self.source = 1
            return
        if self.pad.fail:
            log("injected abort", hex(self.pad.ADDRESS))
            self.pad.fail -= 1
            self.raw |= 0x240
            self.source = 1
            return
        self.raw |= 0x500
        self.hold = not value & 0x200
        if value & 0x100:
            if self.answer is None:
                before = self.pad.write(self.sent) if self.sent else None
                self.answer = before if before is not None else self.pad.read(self.pad.ROOM)
                self.sent = b""
            self.given += 1
            self.input.append(self.answer[0] if self.answer else 0)
            self.answer = self.answer[1:]
        else:
            if value & 0x400 and self.sent:
                self.pad.write(self.sent)
                self.sent = b""
            self.sent += bytes([value & 255])
            self.taken += 1
        if value & 0x200:
            if self.sent:
                self.pad.write(self.sent)
            self.sent, self.answer = b"", None
            self.raw |= 0x200


class Function:
    """PCI function behind the vfio-user socket"""
    def __init__(self, ident, controller, line, plain=False):
        self.plain = plain  # a bare block of registers for ACPI
        self.controller = controller
        self.line = line
        c = bytearray(256)
        struct.pack_into("<HHHHI", c, 0, 0x8086, ident, 0, 0x10, 0x0C8000 << 8 | 0x10)
        if line:
            struct.pack_into("<HHHHI", c, 0, 0x1234, 0x5678, 0, 0x10, 0xFF0000 << 8)
        if plain:
            struct.pack_into("<HHHHI", c, 0, 0x1234, 0x5679, 0, 0x10, 0xFF0000 << 8)
        struct.pack_into("<I", c, 0x10, 0 if line or plain else 4)
        struct.pack_into("<HH", c, 0x2C, 0x17AA, 0x22B1)
        c[0x34] = 0x80
        c[0x3D] = 1
        c[0x80:0x88] = struct.pack("<BBHHH", 1, 0x90, 3, 8, 0)  # power management
        c[0x90:0xA4] = bytes([9, 0, 0x14, 0xF0]) + bytes(16)
        self.config = c
        self.irq = self.again = None
        self.masked = False

    def config_write(self, at, data):
        if at == 4 and not data[0] & 2 and self.controller.stalled:
            log('controller works again')
            self.controller.stalled = False
        for i, v in enumerate(data):
            a = at + i
            if a in (4, 5, 0x3C, 0x84, 0x85) or 0x10 <= a < 0x18:
                self.config[a] = v
        base = struct.unpack_from("<I", self.config, 0x10)[0] & ~(BAR - 1) | (0 if self.plain else 4)
        if self.line:
            self.config[4] &= ~4  # It never writes to memory, so the bit stays off.
            struct.pack_into("<Q", self.config, 0x10, 0)
        else:
            struct.pack_into("<I", self.config, 0x10, base)
            if self.plain:
                struct.pack_into("<I", self.config, 0x14, 0)

    def region_read(self, region, at, size):
        if region == CONFIG:
            return bytes(self.config[at:at + size]).ljust(size, b"\0")
        value = self.controller.read(at & ~3) if at < 0x800 else 0
        if self.controller.log:
            log("r %03x -> %x" % (at, value))
        return (value & 0xFFFFFFFF).to_bytes(4, "little")[at & 3:][:size].ljust(size, b"\0")

    def region_write(self, region, at, data):
        if region == CONFIG:
            return self.config_write(at, data)
        value = int.from_bytes(data[:4], "little")
        if self.controller.log or at >= 0x800:
            log("w %03x = %x" % (at, value))
        self.controller.write(at, value)

    def update(self):
        """The line is level triggered and masks itself when it fires."""
        c = self.controller
        asserted = c.pad.attention if self.line else bool(c.read(0x2C))
        if self.irq is not None and not self.masked and asserted:
            self.masked = True
            os.write(self.irq, struct.pack("<Q", 1))

    def message(self, command, body, fds):
        if command == VERSION:
            caps = {"capabilities": {"max_msg_fds": 8, "max_data_xfer_size": 1048576}}
            return struct.pack("<HH", 0, 0) + json.dumps(caps).encode() + b"\0"
        if command == INFO:
            return struct.pack("<IIII", 16, 3, 9, 5)
        if command == REGION:
            index = struct.unpack_from("<I", body, 8)[0]
            size = {0: 0 if self.line else BAR, CONFIG: 256}.get(index, 0)
            return struct.pack("<IIIIQQ", 32, 3 if size else 0, index, 0, size, 0)
        if command == IRQ:
            index = struct.unpack_from("<I", body, 8)[0]
            return struct.pack("<IIII", 16, 7 if index == 0 else 1, index, int(index == 0))
        if command == SET_IRQS:
            _, flags, index, _, count = struct.unpack_from("<IIIII", body)
            if index == 0:
                if flags & 0x20 and flags & 4 and fds:
                    self.irq, self.masked = fds[0], False
                elif flags & 0x20 and not count:
                    self.irq = None
                elif flags & 8:
                    self.masked = True
                elif flags & 0x14 == 0x14 and fds:
                    self.again = fds[0]
                elif flags & 0x10:
                    self.masked = False
            return b""
        if command == READ:
            at, region, size = struct.unpack_from("<QII", body)
            return body[:16] + self.region_read(region, at, size)
        if command == WRITE:
            at, region, size = struct.unpack_from("<QII", body)
            self.region_write(region, at, body[16:16 + size])
            return body[:16]
        return b""


def receive(sock, size):
    data = b""
    while len(data) < size:
        part = sock.recv(size - len(data))
        if not part:
            raise EOFError
        data += part
    return data


def answer(sock, function):
    """Handle one message. False when the computer is gone."""
    head, extra, _, _ = sock.recvmsg(16, socket.CMSG_SPACE(8 * 4))
    if not head:
        return False
    fds = array.array("i")
    for _, _, data in extra:
        fds.frombytes(data[:len(data) // 4 * 4])
    head += receive(sock, 16 - len(head))
    number, command, size, flags, _ = struct.unpack("<HHIII", head)
    body = function.message(command, receive(sock, size - 16), fds)
    body, *files = body if isinstance(body, tuple) else (body,)
    if not flags & 16:
        reply = struct.pack("<HHIII", number, command, 16 + len(body), 1, 0) + body
        if files:
            socket.send_fds(sock, [reply], files)
        else:
            sock.sendall(reply)
    return True


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--id", type=lambda v: int(v, 16), default=0x02E8)
    p.add_argument("--socket", default="/tmp/anyos-pad.sock")
    controls = p.add_mutually_exclusive_group()
    controls.add_argument("--control", type=int, default=18391)
    controls.add_argument("--control-socket", help="private Unix socket for model commands")
    p.add_argument("--stalled", action="store_true", help="begin as after the order stall")
    p.add_argument("--plain", action="store_true", help="registers for a controller in ACPI")
    p.add_argument("--elan", action="store_true", help="use the 04F3:313A HID descriptor")
    p.add_argument("--elan-own", action="store_true", help="speak the protocol of ELAN instead of HID")
    args = p.parse_args()
    pad_type = ElanOwnPad if args.elan_own else ElanPad if args.elan else Pad
    listeners = {}
    for line in (False, True):
        path = args.socket + ".line" * line
        if os.path.exists(path):
            os.unlink(path)
        listener = socket.socket(socket.AF_UNIX)
        listener.bind(path)
        listener.listen(1)
        listeners[listener] = line
    if args.control_socket:
        control = socket.socket(socket.AF_UNIX)
        control.bind(args.control_socket)
        control.listen(1)
    else:
        control = socket.create_server(("127.0.0.1", args.control))
    controller, functions, clients = Controller(pad_type()), {}, []
    while True:
        for f in functions.values():
            f.update()
        again = {f.again: f for f in functions.values() if f.again is not None}
        waiting = [*listeners, control, *functions, *clients, *again]
        for ready in select.select(waiting, [], [])[0]:
            if ready in again:
                # The computer has handled the interrupt.
                os.read(ready, 8)
                again[ready].masked = False
            elif ready in listeners:
                if not functions:
                    controller = Controller(pad_type())
                    controller.stalled = args.stalled
                functions[ready.accept()[0]] = Function(args.id, controller, listeners[ready], args.plain)
                log("line" if listeners[ready] else "controller", "attached")
            elif ready is control:
                clients.append(control.accept()[0])
            elif ready in clients:
                text = ready.recv(4096).decode()
                if not text:
                    clients.remove(ready)
                for line in text.splitlines():
                    log("order", line)
                    if line == "stall":
                        controller.stalled = True
                    else:
                        controller.pad.order(line.split())
            else:
                try:
                    alive = answer(ready, functions[ready])
                except (EOFError, ConnectionError):
                    alive = False
                if not alive:
                    log("computer gone")
                    del functions[ready]


if __name__ == "__main__":
    sys.exit(main())
