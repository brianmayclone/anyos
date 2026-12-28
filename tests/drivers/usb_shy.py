#!/usr/bin/env python3
"""USB 2 devices that are slow or particular when a host first speaks to them.

    usb_shy.py --disk anyos-uefi.img --log shy.log slow|windows|short|whole

slow      gives no answer to the first two questions after every reset of the port
windows   answers only hosts that asked for 64 bytes of the device descriptor
          before they reset the port and gave it an address
short     gives no answer to a question for only 8 bytes, which Windows never asks
whole     a full speed device that sends its whole description to any question

The device passes the test when anyOS chooses its configuration. QEMU itself
takes the address, so the pause after it cannot be measured here.
"""
import argparse
import socket
import struct
import subprocess
import tempfile
import time
from pathlib import Path

HELLO, CONNECT, RESET, IFACES, EPS, SET_CONFIG, CONFIG = 0, 1, 3, 4, 5, 6, 8
CONTROL = 100
IO_ERROR = 3
DEVICE = bytes.fromhex("12 01 0002 00 00 00 40 0912 0100 0100 000000 01")
CONFIGURATION = bytes([9, 2, 32, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 2, 255, 255, 0, 0,
                       7, 5, 129, 2, 0, 2, 0, 7, 5, 2, 2, 0, 2, 0])


def device_configuration(kind):
    if kind != "whole":
        return CONFIGURATION
    return CONFIGURATION.replace(bytes([0, 2, 0, 7]), bytes([64, 0, 0, 7])).removesuffix(bytes([0, 2, 0])) + bytes([64, 0, 0])


class Device:
    def __init__(self, kind):
        self.kind = kind
        self.asked = self.known = False
        self.silent = 2
        self.resets = self.refused = 0

    def reset(self):
        self.resets += 1
        self.silent = 2
        self.known |= self.asked

    def descriptor(self, value, size):
        """None: no answer"""
        if self.kind == "slow" and self.silent:
            self.silent -= 1
            self.refused += 1
            return None
        if self.kind == "windows" and not self.known:
            if value == 0x100 and size == 64:
                self.asked = True
                return DEVICE
            self.refused += 1
            return None
        if self.kind == "short" and size <= 8:
            self.refused += 1
            return None
        if self.kind == "whole" and value == 0x100:
            self.refused += size < 18
            return DEVICE
        return {0x100: DEVICE, 0x200: device_configuration(self.kind)}.get(value, b"")[:size]


def serve(sock, device, until):
    """True once the host has chosen the configuration."""
    def send(kind, data, ident=0, wide=True):
        sock.sendall((struct.pack("<IIQ", kind, len(data), ident) if wide else struct.pack("<III", kind, len(data), ident)) + data)

    def endpoints():
        send(IFACES, struct.pack("<I32s32s32s32s", 1, b"\0", b"\xff", b"\xff", b"\0"))
        bulk = 64 if device.kind == "whole" else 512
        types, packets = bytearray([255] * 32), [0] * 32
        for at, kind, size in ((0, 0, 64), (16, 0, 64), (2, 2, bulk), (17, 2, bulk)):
            types[at], packets[at] = kind, size
        send(EPS, types + bytes(64) + struct.pack("<32H", *packets))

    # Without 64 bit identities, as nothing was agreed yet
    send(HELLO, struct.pack("<64sI", b"shy device", 0x72), wide=False)
    wide = False
    while time.monotonic() < until:
        sock.settimeout(max(.1, until - time.monotonic()))
        try:
            header = sock.recv(16 if wide else 12, socket.MSG_WAITALL)
        except TimeoutError:
            break
        if not header:
            break
        kind, length, ident = struct.unpack("<IIQ" if wide else "<III", header)
        data = sock.recv(length, socket.MSG_WAITALL) if length else b""
        if kind == HELLO:
            wide = True
            endpoints()
            send(CONNECT, bytes([1 if device.kind == "whole" else 2]) + DEVICE[4:7] + DEVICE[8:14])
        elif kind == RESET:
            device.reset()
        elif kind == SET_CONFIG:
            endpoints()
            send(CONFIG, b"\0" + data, ident)
            return True
        elif kind == CONTROL:
            ep, req, bm, _, value, index, size = struct.unpack("<4B3H", data[:10])
            answer = device.descriptor(value, size) if (req, bm) == (6, 128) else b""
            status = IO_ERROR if answer is None else 0
            answer = answer or b""
            send(CONTROL, struct.pack("<4B3H", ep, req, bm, status, value, index, len(answer)) + answer, ident)
    return False


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("kind", choices=("slow", "windows", "short", "whole"))
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--log", type=Path, required=True)
    parser.add_argument("--firmware", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--seconds", type=int, default=50)
    args = parser.parse_args()
    device = Device(args.kind)
    with tempfile.TemporaryDirectory() as work, socket.socket(socket.AF_UNIX) as listener:
        path = Path(work) / "device"
        listener.bind(str(path))
        listener.listen()
        listener.settimeout(20)
        with args.disk.open("rb") as image:
            fmt = "qcow2" if image.read(4) == b"QFI\xfb" else "raw"
        vm = subprocess.Popen([
            args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "1200", "-display", "none",
            "-vga", "std", "-no-reboot", "-nic", "none", "-serial", f"file:{args.log.absolute()}", "-monitor", "none",
            "-drive", f"if=pflash,readonly=on,format=raw,file={args.firmware}",
            "-drive", f"if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}",
            "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
            "-device", "qemu-xhci,id=xhci", "-chardev", f"socket,id=red,path={path}",
            "-device", "usb-redir,chardev=red,bus=xhci.0"])
        try:
            with listener.accept()[0] as sock:
                found = serve(sock, device, time.monotonic() + args.seconds)
        finally:
            vm.terminate()
            vm.wait(timeout=10)
    print(f"{'PASS' if found else 'FAIL'} {args.kind}: {device.resets} resets, {device.refused} questions without an answer")
    return not found


if __name__ == "__main__":
    raise SystemExit(main())
