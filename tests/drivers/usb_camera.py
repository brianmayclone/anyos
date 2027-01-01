#!/usr/bin/env python3
"""Emulated isochronous laptop camera, attached to QEMU over usbredir.

    usb_camera.py [--port 18091] [--lose N]
    qemu ... -device qemu-xhci,id=xh -chardev socket,id=cam,host=127.0.0.1,port=18091 \\
             -device usb-redir,chardev=cam,bus=xh.0

It sends 320 x 240 YUY2 images at 30 per second with a pattern that
tests/media/camera_usb.rs checks byte by byte. --lose drops every Nth packet.
"""
import argparse
import select
import socket
import struct
import time

from bt_radio import (ALT, CONFIG, CONNECT, CONTROL, EPS, GET_ALT, GET_CONFIG, HELLO,
                      IFACES, SET_ALT, SET_CONFIG, log)

START_ISO, STOP_ISO, ISO_STATUS, ISO = 12, 13, 14, 102
WIDTH, HEIGHT, RATE = 320, 240, 30
SIZE = WIDTH * HEIGHT * 2
PAYLOAD = 1024
# Setting: packet size, with the number of further packets in bits 11 and 12
SETTINGS = {1: 192, 2: 512, 3: 1024, 4: 0x0800 | 1024}
YUY2 = b"YUY2\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71"


def descriptors():
    device = struct.pack("<BBHBBBBHHHBBBB", 18, 1, 0x200, 0xEF, 2, 1, 64, 0x1209, 0x0001, 0x100, 0, 0, 0, 1)
    interval = 10_000_000 // RATE
    streaming = struct.pack("<BBBBHBBBBBBBB", 14, 0x24, 1, 1, 14 + 27 + 30, 0x81, 0, 1, 0, 0, 0, 1, 0)
    streaming += struct.pack("<BBBBB16sBBBBBB", 27, 0x24, 4, 1, 1, YUY2, 16, 1, 0, 0, 0, 0)
    streaming += struct.pack("<BBBBBHHIIIIBI", 30, 0x24, 5, 1, 0, WIDTH, HEIGHT, SIZE * 8 * RATE,
                             SIZE * 8 * RATE, SIZE, interval, 1, interval)
    body = bytes([8, 11, 0, 2, 14, 3, 0, 0])
    body += bytes([9, 4, 0, 0, 0, 14, 1, 0, 0])
    body += struct.pack("<BBBHHIBB", 13, 0x24, 1, 0x100, 13, 48_000_000, 1, 1)
    body += bytes([9, 4, 1, 0, 0, 14, 2, 0, 0]) + streaming
    for number, size in SETTINGS.items():
        body += bytes([9, 4, 1, number, 1, 14, 2, 0, 0]) + struct.pack("<BBBBHB", 7, 5, 0x81, 5, size, 1)
    return device, struct.pack("<BBHBBBBB", 9, 2, 9 + len(body), 2, 1, 0, 0x80, 250) + body


class Camera:
    def __init__(self, sock, lose):
        self.sock, self.lose = sock, lose
        self.probe = bytearray(26)
        self.setting = 0
        self.running = False
        self.image = self.packets = self.offset = 0
        self.device, self.config = descriptors()

    def send(self, kind, body, number=0):
        head = "<III" if kind == HELLO else "<IIQ"
        self.sock.sendall(struct.pack(head, kind, len(body), number) + body)

    def endpoints(self):
        kinds, intervals, owners, sizes = [255] * 32, [0] * 32, [0] * 32, [0] * 32
        kinds[0] = kinds[16] = 0
        sizes[0] = sizes[16] = 64
        if self.setting:
            kinds[17], intervals[17], owners[17], sizes[17] = 1, 1, 1, SETTINGS[self.setting]
        self.send(EPS, bytes(kinds + intervals + owners) + struct.pack("<32H", *sizes))

    def attach(self):
        self.endpoints()
        pad = lambda *v: bytes(v).ljust(32, b"\0")
        self.send(IFACES, struct.pack("<I", 2) + pad(0, 1) + pad(14, 14) + pad(1, 2) + pad(0, 0))
        self.send(CONNECT, struct.pack("<BBBBHHH", 2, 0xEF, 2, 1, 0x1209, 0x0001, 0x100))
        log("camera attached")

    def control(self, number, body):
        ep, request, kind, _, value, index, length = struct.unpack_from("<BBBBHHH", body)
        data, answer = body[10:], b""
        if kind == 0x80 and request == 6:
            answer = {1: self.device, 2: self.config}.get(value >> 8, b"")[:length]
        elif kind == 0xA1 and request == 0x85:
            answer = struct.pack("<H", 26)
        elif kind == 0xA1:
            answer = bytes(self.probe)[:length]
        elif kind == 0x21 and value in (0x100, 0x200):
            self.probe[:len(data)] = data
            self.probe[18:26] = struct.pack("<II", SIZE, PAYLOAD)
            log("probe" if value == 0x100 else "commit", data.hex(" "))
        elif kind & 0x80:
            answer = bytes(length)
        size = len(answer) if kind & 0x80 else len(data)
        self.send(CONTROL, struct.pack("<BBBBHHH", ep, request, kind, 0, value, index, size) + answer, number)

    def message(self, kind, number, body):
        if kind == HELLO:
            self.attach()
        elif kind == SET_CONFIG:
            self.send(CONFIG, bytes([0, body[0]]), number)
        elif kind == GET_CONFIG:
            self.send(CONFIG, bytes([0, 1]), number)
        elif kind == SET_ALT:
            if body[0] == 1:
                self.setting, self.running = body[1], False
                self.endpoints()
            log("setting", *body[:2])
            self.send(ALT, bytes([0, body[0], body[1]]), number)
        elif kind == GET_ALT:
            self.send(ALT, bytes([0, body[0], self.setting if body[0] else 0]), number)
        elif kind in (START_ISO, STOP_ISO):
            self.running = kind == START_ISO
            log("stream", "on" if self.running else "off", "after", self.image, "images")
            self.begin = time.monotonic()
            self.image = self.offset = 0
            self.send(ISO_STATUS, bytes([0, body[0]]), number)
        elif kind == CONTROL:
            self.control(number, body)

    def picture(self):
        row = bytes(v for x in range(WIDTH) for v in ((x + self.image) & 255, 128))
        return b"".join(bytes([y & 255, self.image & 255]) + row[2:] for y in range(HEIGHT))

    def stream(self):
        """Everything that is due by now. The image starts on its own tick."""
        out = b""
        for _ in range(64):
            due = self.begin + self.image / RATE + self.offset / (PAYLOAD - 2) / 8000
            if time.monotonic() < due:
                break
            if not self.offset:
                self.data = self.picture()
            part = self.data[self.offset:self.offset + PAYLOAD - 2]
            self.offset += len(part)
            last = self.offset == SIZE
            part = bytes([2, 0x80 | self.image & 1 | last << 1]) + part
            self.packets += 1
            if last:
                self.image, self.offset = self.image + 1, 0
            if self.lose and self.packets % self.lose == 0:
                continue
            out += struct.pack("<IIQBBH", ISO, 4 + len(part), self.packets, 0x81, 0, len(part)) + part
        if out:
            self.sock.sendall(out)

    def serve(self):
        caps = 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6
        self.send(HELLO, b"anyOS test camera".ljust(64, b"\0") + struct.pack("<I", caps))
        buf = b""
        while True:
            if select.select([self.sock], [], [], 0.0005 if self.running else None)[0]:
                part = self.sock.recv(65536)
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
            if self.running:
                self.stream()


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--port", type=int, default=18091)
    cli.add_argument("--lose", type=int, default=0, metavar="N", help="drop every Nth packet")
    args = cli.parse_args()
    with socket.create_server(("127.0.0.1", args.port)) as server:
        while True:
            sock, _ = server.accept()
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            try:
                Camera(sock, args.lose).serve()
            except ConnectionError:
                pass
            log("camera detached")


if __name__ == "__main__":
    main()
