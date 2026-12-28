#!/usr/bin/env python3
"""Start anyOS on a computer whose firmware left DMA remapping switched on.

The debugger of QEMU stops the kernel before it looks at the unit and
switches translation and the command queue on, as firmware may leave them.
There are no tables behind it: until the kernel switches translation off, no
device reaches the memory, so the start itself proves that it did.
"""
import argparse
from pathlib import Path
import re
import socket
import subprocess
import sys
import time

from module_boot import ROOT
import vm_preview
from vm_process import vm_process

COMMAND = 0xFED90018
STATUS = 0xFED9001C
TRANSLATION, QUEUE = 1 << 31, 1 << 26


class Debugger:
    def __init__(self, path):
        self.io = socket.socket(socket.AF_UNIX)
        self.io.settimeout(90)
        for _ in range(200):
            try:
                self.io.connect(str(path))
                break
            except OSError:
                time.sleep(.05)
        self.data = b""

    def answer(self):
        while not (found := re.search(rb"\$([^#]*)#..", self.data)):
            more = self.io.recv(4096)
            if not more:
                raise SystemExit("the virtual machine ended")
            self.data += more
        self.data = self.data[found.end():]
        self.io.sendall(b"+")
        return found[1].decode()

    def ask(self, text, wait=True):
        self.io.sendall(b"$%s#%02x" % (text.encode(), sum(text.encode()) & 255))
        return self.answer() if wait else None


def address(kernel, name):
    table = subprocess.run(["nm", "-C", kernel], capture_output=True, text=True, check=True).stdout
    found = [line.split()[0] for line in table.splitlines() if line.endswith(name)]
    if len(found) != 1:
        raise SystemExit(f"{name}: {len(found)} places in {kernel}")
    return int(found[0], 16)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("image", type=Path)
    parser.add_argument("--kernel", type=Path, required=True, help="the kernel in the image, with symbols")
    parser.add_argument("--log", type=Path, required=True)
    parser.add_argument("--expect", action="append", default=[], help="text that the log has to contain")
    parser.add_argument("--device", action="append", default=[], help="additional device for QEMU")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.log.write_bytes(b"")
    sock = args.log.resolve().with_suffix(".gdb")
    sock.unlink(missing_ok=True)
    stop = address(args.kernel, "vtd::take_from_firmware")
    command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "3072",
               "-machine", "q35,kernel-irqchip=split", "-bios", args.ovmf, "-display", "none", "-vga", "std",
               "-nic", "none", "-no-reboot", "-serial", f"file:{args.log.resolve()}",
               "-device", "intel-iommu,intremap=off", "-drive", f"if=none,id=os,format=raw,file={args.image},snapshot=on",
               "-device", "ide-hd,drive=os,bus=ide.0", "-chardev", f"socket,path={sock},server=on,wait=off,id=gdb",
               "-gdb", "chardev:gdb"]
    for device in args.device:
        command += ["-device", device]
    attach = vm_preview.standalone_monitor(command)
    wanted = ["rootfs /tmp is clean", *args.expect]
    with vm_process(command) as vm:
        attach(vm, args.log)
        gdb = Debugger(sock)
        gdb.ask("?")
        assert gdb.ask(f"Z1,{stop:x},1") == "OK"
        assert gdb.ask("c").startswith("T05"), "did not stop"
        assert gdb.ask("Qqemu.PhyMemMode:1") == "OK"
        assert gdb.ask(f"M{COMMAND:x},4:" + (TRANSLATION | QUEUE).to_bytes(4, "little").hex()) == "OK"
        left = int.from_bytes(bytes.fromhex(gdb.ask(f"m{STATUS:x},4")), "little")
        assert left & TRANSLATION and left & QUEUE, f"the unit is not on: {left:#x}"
        assert gdb.ask(f"z1,{stop:x},1") == "OK"
        gdb.ask("c", wait=False)
        end = time.monotonic() + 120
        while time.monotonic() < end and vm.poll() is None:
            text = args.log.read_text(errors="replace")
            if "KERNEL PANIC" in text or all(w in text for w in wanted):
                break
            time.sleep(.2)
    text = args.log.read_text(errors="replace")
    missing = [w for w in wanted if w not in text]
    print("\n".join(line[:180] for line in text.splitlines() if "[vt-d]" in line or "NT driver" in line))
    print("FAIL, missing: " + ", ".join(missing) if missing else "PASS")
    sys.exit(bool(missing))


if __name__ == "__main__":
    main()
