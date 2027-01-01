#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""An xHCI controller that stops while the system runs. Its keyboard has to work again.

    xhci_lost.py --disk anyos-uefi.img --log lost.log

QEMU's debugger resets the controller behind the back of the driver. From then on
it answers nothing, like one that hung itself up. This shows that the driver
notices and recovers, not that a real controller fails in this way. The second
time a slow USB stick is being read, which has to come back as well.
"""
import argparse
import re
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from run import Guest

USBCMD, RESET = 0x40, 2  # QEMU's capability registers take 0x40 bytes


def write_physical(path, address, value):
    """One write past the processor, by the debugger's remote protocol"""
    with socket.socket(socket.AF_UNIX) as gdb:
        gdb.settimeout(10)
        gdb.connect(str(path))

        def ask(text):
            gdb.sendall(b"$%s#%02x" % (text, sum(text) & 255))
            reply = b""
            while not re.search(rb"\$[^#]*#..", reply):
                reply += gdb.recv(4096)
            gdb.sendall(b"+")
            return re.search(rb"\$([^#]*)#", reply)[1]

        for text in (b"?", b"Qqemu.PhyMemMode:1", b"M%x,4:%s" % (address, value.to_bytes(4, "little").hex().encode()),
                     b"Qqemu.PhyMemMode:0", b"D"):
            reply = ask(text)
            if text != b"?" and reply != b"OK":
                raise RuntimeError(f"debugger: {text} gave {reply}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--log", type=Path, required=True)
    parser.add_argument("--firmware", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--times", type=int, default=3)
    args = parser.parse_args()
    log = args.log.absolute()
    log.write_text("")
    with args.disk.open("rb") as image:
        fmt = "qcow2" if image.read(4) == b"QFI\xfb" else "raw"
    with tempfile.TemporaryDirectory() as work:
        monitor, debugger = Path(work) / "monitor", Path(work) / "gdb"
        vm = subprocess.Popen([
            args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "1200", "-display", "none",
            "-vga", "std", "-no-reboot", "-nic", "none", "-serial", f"file:{log}",
            "-monitor", f"unix:{monitor},server=on,wait=off", "-gdb", f"unix:{debugger},server=on,wait=off",
            "-fw_cfg", "name=opt/org.anyos/verbose,string=1",
            "-drive", f"if=pflash,readonly=on,format=raw,file={args.firmware}",
            "-drive", f"if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}",
            "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
            # Not by throttling, whose clock stands still while the debugger is there.
            "-drive", "if=none,id=slow,driver=null-co,size=64M,read-zeroes=on,latency-ns=250000000",
            "-device", "qemu-xhci,id=usb", "-device", "usb-kbd,bus=usb.0"])
        try:
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(5)
                while not monitor.exists() and vm.poll() is None:
                    time.sleep(.1)
                sock.connect(str(monitor))
                guest = Guest(vm, sock, log, False)
                guest.wait(rb"entering scheduler", 60)
                bar = int(re.search(rb"xHCI: controller at phys 0x([0-9a-f]+)", log.read_bytes())[1], 16)

                def keys():
                    return len(re.findall(rb"\(Keyboard\) data: n=", log.read_bytes()))

                def types(limit):
                    before, end = keys(), time.monotonic() + limit
                    while time.monotonic() < end:
                        guest.key("a")
                        time.sleep(.5)
                        if keys() > before:
                            return True
                    return False

                if not types(20):
                    raise RuntimeError("the keyboard did not work before the test")
                def sticks():
                    return len(re.findall(rb"USB Storage: registered as disk", log.read_bytes()))

                for attempt in range(args.times):
                    if attempt == 1:
                        guest.send("device_add usb-storage,bus=usb.0,id=stick,drive=slow")
                        guest.wait(rb"USB Storage: bulk IN", 15)
                        time.sleep(.6)
                    before = sticks()
                    write_physical(debugger, bar + USBCMD, RESET)
                    start = time.monotonic()
                    if not types(25):
                        raise RuntimeError(f"attempt {attempt + 1}: the keyboard stays silent")
                    print(f"PASS attempt {attempt + 1}: the keyboard works again after {time.monotonic() - start:.1f} s")
                    while attempt and sticks() == before:
                        if time.monotonic() - start > 40:
                            raise RuntimeError(f"attempt {attempt + 1}: the stick does not come back")
                        time.sleep(.2)
                    if attempt:
                        print(f"PASS attempt {attempt + 1}: the stick is back after {time.monotonic() - start:.1f} s")
        except (RuntimeError, OSError) as error:
            print("FAIL", error)
            return 1
        finally:
            vm.terminate()
            vm.wait(timeout=10)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
