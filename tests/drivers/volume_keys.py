#!/usr/bin/env python3
"""Emulated USB interface with the volume keys of a keyboard, over usbredir.

    volume_keys.py [--port 18092]
    qemu ... -device qemu-xhci,id=xh -chardev socket,id=red,host=127.0.0.1,port=18092 \\
             -device usb-redir,chardev=red,bus=xh.0

Each line on standard input is a key: up, down or mute.
"""
import argparse
import socket
import struct
import sys
import threading
import time

import bt_radio as usb

REPORT = bytes([5, 12, 9, 1, 0xA1, 1, 0x85, 2, 0x19, 0, 0x2A, 0x3C, 2, 0x15, 0, 0x26, 0x3C, 2,
                0x95, 1, 0x75, 16, 0x81, 0, 0xC0])
USAGES = {"up": 0xE9, "down": 0xEA, "mute": 0xE2}


class Chip:
    """Only what the USB side of bt_radio.py asks for"""
    running, CONFIRMS = True, False
    vendor, product, release, received, kinds = 0xCAFE, 0x0003, 0x0100, 0, {}


class Keys(usb.Radio):
    ENDPOINTS = [(0x81, 3, 10, 0, 8)]

    def __init__(self, chip, sock):
        super().__init__(chip, sock)
        self.lock = threading.RLock()

    def send(self, *a):
        with self.lock:
            super().send(*a)

    def flush(self):
        with self.lock:
            super().flush()

    def attach(self):
        kinds, intervals, sizes = [255] * 32, [0] * 32, [0] * 32
        kinds[0] = kinds[16] = 0
        sizes[0] = sizes[16] = 64
        kinds[17], intervals[17], sizes[17] = 3, 10, 8
        self.send(usb.EPS, bytes(kinds + intervals + [0] * 32) + struct.pack("<32H", *sizes))
        pad = lambda v: bytes([v]).ljust(32, b"\0")
        self.send(usb.IFACES, struct.pack("<I", 1) + pad(0) + pad(3) + pad(0) + pad(0))
        self.send(usb.CONNECT, struct.pack("<BBBBHHH", 1, 0, 0, 0, 0xCAFE, 3, 0x100))

    def descriptors(self):
        device = struct.pack("<BBHBBBBHHHBBBB", 18, 1, 0x200, 0, 0, 0, 64, 0xCAFE, 3, 0x100, 0, 0, 0, 1)
        config = bytes([9, 4, 0, 0, 1, 3, 0, 0, 0, 9, 33, 17, 1, 0, 1, 34, len(REPORT), 0,
                        7, 5, 0x81, 3, 8, 0, 10])
        return device, struct.pack("<BBHBBBBB", 9, 2, 9 + len(config), 1, 1, 0, 0x80, 50) + config

    def control(self, number, body):
        ep, request, kind, _, value, index, length = struct.unpack_from("<BBBBHHH", body)
        if (kind, request, value >> 8) == (0x81, 6, 0x22):
            data = REPORT[:length]
            head = struct.pack("<BBBBHHH", ep, request, kind, 0, value, index, len(data))
            return self.send(usb.CONTROL, head + data, number)
        super().control(number, body)

    def press(self, name):
        for usage in (USAGES[name], 0):
            self.events.append(struct.pack("<BH", 2, usage))
            self.flush()
            time.sleep(0.05)

    def listen(self):
        for line in sys.stdin:
            if line.strip() in USAGES:
                print("press", line.strip(), flush=True)
                self.press(line.strip())


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--port", type=int, default=18092)
    args = p.parse_args()
    listener = socket.create_server(("127.0.0.1", args.port))
    keys = Keys(Chip(), listener.accept()[0])
    print("attached", flush=True)
    threading.Thread(target=keys.listen, daemon=True).start()
    keys.serve()


if __name__ == "__main__":
    sys.exit(main())
