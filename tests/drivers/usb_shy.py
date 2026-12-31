#!/usr/bin/env python3
"""USB devices that are slow or particular when a host first speaks to them.

    usb_shy.py --disk anyos-uefi.img --log shy.log [--controller ehci] slow

slow      gives no answer to the first two questions after every reset of the port
windows   answers only hosts that asked for 64 bytes of the device descriptor
          before they reset the port and gave it an address
short     gives no answer to a question for only 8 bytes, which Windows never asks
whole     a full speed device that sends its whole description to any question
busy      gives no answer to the first two questions for its configuration after
          every reset of the port
long      tells its configuration only to hosts that ask for 255 bytes, as Windows does
broken    never tells its configuration. The log has to name it
mute      never ends its first two transfers, so the host has to give them up
gone      never ends any transfer. A keyboard beside it has to work all the same

The device passes the test when anyOS chooses its configuration, "gone" when the
keyboard is found and the controller was not given up. QEMU itself
takes the address, so the pause after it cannot be measured here.
"""
import argparse
import re
import select
import socket
import struct
import subprocess
import tempfile
import time
from pathlib import Path

HELLO, CONNECT, RESET, IFACES, EPS, SET_CONFIG, CONFIG = 0, 1, 3, 4, 5, 6, 8
CANCEL, CONTROL = 21, 100
CANCELLED, IO_ERROR = 1, 3
HANGS = object()
DEVICE = bytes.fromhex("12 01 0002 00 00 00 40 0912 0100 0100 000000 01")
CONFIGURATION = bytes([9, 2, 32, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 2, 255, 255, 0, 0,
                       7, 5, 129, 2, 0, 2, 0, 7, 5, 2, 2, 0, 2, 0])


def device_configuration(full):
    if not full:
        return CONFIGURATION
    return CONFIGURATION.replace(bytes([0, 2, 0, 7]), bytes([64, 0, 0, 7])).removesuffix(bytes([0, 2, 0])) + bytes([64, 0, 0])


class Device:
    def __init__(self, kind, controller):
        self.kind = kind
        self.asked = self.known = False
        self.silent = 2
        self.resets = self.refused = 0
        # Full speed, as every controller but EHCI alone can have it
        self.full = kind == "whole" or controller == "uhci"

    def reset(self):
        self.resets += 1
        self.silent = 2
        self.known |= self.asked

    def descriptor(self, value, size):
        """None: an error, HANGS: the transfer never ends"""
        if self.kind == "gone" or self.kind == "mute" and self.refused < 2:
            self.refused += 1
            return HANGS
        if self.kind == "slow" and self.silent:
            self.silent -= 1
            self.refused += 1
            return None
        if value == 0x200 and (self.kind == "broken" or self.kind == "busy" and self.silent):
            self.silent -= 1
            self.refused += 1
            return None
        if self.kind == "long" and value == 0x200 and size < 255:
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
        return {0x100: DEVICE, 0x200: device_configuration(self.full)}.get(value, b"")[:size]


def serve(sock, device, log, until):
    """True once anyOS has chosen the configuration. The device is only plugged in
    when the kernel runs, as the firmware would set it up as well."""
    def send(kind, data, ident=0, wide=True):
        sock.sendall((struct.pack("<IIQ", kind, len(data), ident) if wide else struct.pack("<III", kind, len(data), ident)) + data)

    def endpoints():
        send(IFACES, struct.pack("<I32s32s32s32s", 1, b"\0", b"\xff", b"\xff", b"\0"))
        bulk = 64 if device.full else 512
        types, packets = bytearray([255] * 32), [0] * 32
        for at, kind, size in ((0, 0, 64), (16, 0, 64), (2, 2, bulk), (17, 2, bulk)):
            types[at], packets[at] = kind, size
        send(EPS, types + bytes(64) + struct.pack("<32H", *packets))

    # Without 64 bit identities, as nothing was agreed yet
    send(HELLO, struct.pack("<64sI", b"shy device", 0x72), wide=False)
    wide = plugged = False
    hanging = {}
    while time.monotonic() < until:
        if wide and not plugged and log.exists() and b"anyOS Kernel" in log.read_bytes():
            plugged = True
            endpoints()
            send(CONNECT, bytes([1 if device.full else 2]) + DEVICE[4:7] + DEVICE[8:14])
        if not select.select([sock], [], [], .02)[0]:
            continue
        header = sock.recv(16 if wide else 12, socket.MSG_WAITALL)
        if not header:
            break
        kind, length, ident = struct.unpack("<IIQ" if wide else "<III", header)
        data = sock.recv(length, socket.MSG_WAITALL) if length else b""
        if kind == HELLO:
            wide = True
        elif kind == RESET:
            device.reset()
        elif kind == SET_CONFIG:
            endpoints()
            send(CONFIG, b"\0" + data, ident)
            return True
        elif kind == CANCEL and ident in hanging:
            # QEMU takes no other answer with this identity before. It is the address
            # of the descriptor, which a driver may well use again.
            ep, req, bm, _, value, index, _ = struct.unpack("<4B3H", hanging.pop(ident))
            send(CONTROL, struct.pack("<4B3H", ep, req, bm, CANCELLED, value, index, 0), ident)
        elif kind == CONTROL:
            ep, req, bm, _, value, index, size = struct.unpack("<4B3H", data[:10])
            answer = device.descriptor(value, size) if (req, bm) == (6, 128) else b""
            if answer is HANGS:
                hanging[ident] = data[:10]
                continue
            status = IO_ERROR if answer is None else 0
            answer = answer or b""
            send(CONTROL, struct.pack("<4B3H", ep, req, bm, status, value, index, len(answer)) + answer, ident)
    return False


CONTROLLERS = {"xhci": "qemu-xhci", "ehci": "usb-ehci", "uhci": "piix3-usb-uhci"}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("kind", choices=("slow", "windows", "short", "whole", "busy", "long", "broken", "mute", "gone"))
    parser.add_argument("--controller", choices=CONTROLLERS, default="xhci")
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--log", type=Path, required=True)
    parser.add_argument("--firmware", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--seconds", type=int, default=50)
    args = parser.parse_args()
    device = Device(args.kind, args.controller)
    args.log.unlink(missing_ok=True)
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
            "-fw_cfg", "name=opt/org.anyos/verbose,string=1",
            "-drive", f"if=pflash,readonly=on,format=raw,file={args.firmware}",
            "-drive", f"if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}",
            "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
            "-device", f"{CONTROLLERS[args.controller]},id=usb", "-chardev", f"socket,id=red,path={path}",
            "-device", "usb-redir,chardev=red,bus=usb.0",
            *(["-device", "usb-kbd,bus=usb.0"] if args.kind == "gone" else [])])
        try:
            with listener.accept()[0] as sock:
                found = serve(sock, device, args.log, time.monotonic() + args.seconds)
        finally:
            vm.terminate()
            vm.wait(timeout=10)
    log = args.log.read_text(errors="replace")
    if args.kind == "gone":
        found = bool(re.search(r"0627:0001", log)) and device.refused > 0
    if args.kind == "broken":
        found = bool(re.search(r"enumeration failed: device 1209:0001 [^\n]*\(configuration\)", log))
    if given_up := re.search(r"[^\n]*(no longer answers|switched off)[^\n]*", log):
        print(given_up[0])
        found = False
    held = max((int(ms) for ms in re.findall(r"xHCI: lock held (\d+) ms", log)), default=0)
    print(f"All USB devices waited for up to {held} ms")
    pause = max((int(ms) for ms in re.findall(r"USB-HID\] nobody asked for (\d+) ms", log)), default=0)
    print(f"Keyboards and mice waited for up to {pause} ms")
    print(f"{'PASS' if found else 'FAIL'} {args.kind}: {device.resets} resets, {device.refused} questions without an answer")
    return not found


if __name__ == "__main__":
    raise SystemExit(main())
