#!/usr/bin/env python3
"""End a program while it sends to a slow USB printer, again and again. The next
one must be able to print, and every block must arrive as it was sent.

    python3 tests/drivers/usb_ended.py [--build build] [--kernel anyos_kernel.elf]
"""
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / "tests/compat"), str(REPO / "tests/network")]
from bt_radio import (BULK, CONFIG, CONNECT, CONTROL, EPS, HELLO, IFACES, SET_CONFIG)
from download import guest_parser
from probe_disk import make_disk
from run import Guest

DEVICE = struct.pack("<BBHBBBBHHHBBBB", 18, 1, 0x200, 0, 0, 0, 64, 0x1209, 0x0002, 0x100, 0, 0, 0, 1)
BODY = bytes([9, 4, 0, 0, 2, 7, 1, 2, 0, 7, 5, 2, 2, 0, 2, 0, 7, 5, 0x81, 2, 0, 2, 0])
SETUP = struct.pack("<BBHBBBBB", 9, 2, 9 + len(BODY), 1, 1, 0, 0x80, 50) + BODY
# The kernel waits for a second.
SLOW = .6


class Printer(threading.Thread):
    def __init__(self, listener):
        super().__init__(daemon=True)
        self.listener, self.blocks, self.wrong = listener, 0, []

    def run(self):
        sock = self.listener.accept()[0]
        stream = sock.makefile("rb")

        def send(kind, data, ident=0):
            sock.sendall(struct.pack("<IIQ" if kind else "<III", kind, len(data), ident) + data)

        def endpoints():
            send(IFACES, struct.pack("<I32s32s32s32s", 1, b"\0", b"\x07", b"\x01", b"\x02"))
            kinds, packets = bytearray([255] * 32), [0] * 32
            for at, kind, size in ((0, 0, 64), (16, 0, 64), (2, 2, 512), (17, 2, 512)):
                kinds[at], packets[at] = kind, size
            send(EPS, kinds + bytes(64) + struct.pack("<32H", *packets))

        send(HELLO, struct.pack("<64sI", b"slow printer", 0x72))
        head = 12
        while header := stream.read(head):
            kind, length, ident = struct.unpack("<III" if head == 12 else "<IIQ", header)
            head = 16
            data = stream.read(length)
            if kind == HELLO:
                endpoints()
                send(CONNECT, bytes([2]) + DEVICE[4:7] + DEVICE[8:14])
            elif kind == SET_CONFIG:
                endpoints()
                send(CONFIG, b"\0" + data, ident)
            elif kind == CONTROL:
                ep, req, bm, _, value, index, size = struct.unpack("<4B3H", data[:10])
                answer = {0x100: DEVICE, 0x200: SETUP}.get(value, b"")[:size] if (req, bm) == (6, 128) else b""
                send(CONTROL, struct.pack("<4B3H", ep, req, bm, 0, value, index, len(answer)) + answer, ident)
            elif kind == BULK:
                ep, _, low, streams, high = struct.unpack("<BBHIH", data[:10])
                block = data[10:]
                self.blocks += 1
                if len(block) != 4096 or len(set(block)) != 1:
                    self.wrong.append((len(block), sorted(set(block))[:4]))
                time.sleep(SLOW)
                send(BULK, struct.pack("<BBHIH", ep, 0, low, streams, high), ident)


def main():
    parser = guest_parser(__doc__)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--work", type=Path, default=REPO / "build")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="usb-ended-", dir=args.work))
    print("Logs in", work, flush=True)
    disk = make_disk(args, work, Path(__file__).with_suffix(".c"), "spoold", PRINTER="0x12090002")
    log = work / "guest.serial"
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener, \
            socket.socket(socket.AF_UNIX) as monitor:
        listener.bind(f"{tmp}/printer")
        listener.listen()
        printer = Printer(listener)
        printer.start()
        vm = subprocess.Popen([
            args.qemu, "-enable-kvm", "-cpu", "host", "-m", "1200", "-smp", "2", "-display", "none", "-vga", "std",
            "-drive", f"if=pflash,format=raw,readonly=on,file={args.ovmf}",
            "-drive", f"id=os,if=none,format=raw,file={disk},snapshot=on,cache=unsafe",
            "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0", "-nic", "none", "-no-reboot",
            "-device", "qemu-xhci,id=usb", "-chardev", f"socket,id=red,path={tmp}/printer",
            "-device", "usb-redir,chardev=red,bus=usb.0",
            "-serial", f"file:{log}", "-monitor", f"unix:{tmp}/monitor,server=on,wait=off"])
        try:
            for _ in range(100):
                if Path(f"{tmp}/monitor").exists():
                    break
                time.sleep(.1)
            monitor.settimeout(8)
            monitor.connect(f"{tmp}/monitor")
            guest = Guest(vm, monitor, log, False)
            guest.start_preview()
            guest.login(False)
            guest.wait(rb"PRINT sent", 60)
            for n in range(1, args.rounds + 1):
                guest.command("killall spoold")
                guest.enter("/System/bin/spoold &")
                try:
                    guest.wait(rb"PRINT sent", 15)
                except TimeoutError:
                    refused = log.read_bytes().count(b"PRINT refused")
                    print(f"FAIL round {n}: nobody can print any more, refused {refused} times")
                    return 1
                print(f"round {n}: prints again", flush=True)
        finally:
            vm.terminate()
            vm.wait(10)
            disk.unlink()
    if printer.wrong:
        print("FAIL: damaged blocks", printer.wrong[:3])
        return 1
    print(f"PASS: {args.rounds} programs ended, {printer.blocks} blocks arrived whole")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
