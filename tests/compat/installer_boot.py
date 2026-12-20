#!/usr/bin/env python3
"""Exercise the UEFI installer without an installation target (Linux/KVM + OVMF)."""

import argparse
from pathlib import Path
import re
import shutil
import socket
import subprocess
import time


def boot(iso, out, firmware, raw, keys, expected):
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(firmware / "OVMF_VARS_4M.fd", out / "vars.fd")
    serial = out / "serial.log"
    serial.write_bytes(b"")
    (out / "result.ppm").unlink(missing_ok=True)
    media = ["-cdrom", str(iso)]
    if raw:
        media = ["-drive", f"if=none,id=stick,format=raw,snapshot=on,file={iso}",
                 "-device", "qemu-xhci", "-device", "usb-storage,drive=stick,bootindex=1"]
    if expected in ("nops2", "absent"):
        media.extend(["-device", "usb-kbd", "-device", "usb-mouse"])
    if expected == "absent":
        media.extend(["-machine", "pc,i8042=off"])
    cmd = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4",
           "-m", "4096", "-display", "none", "-vga", "std", "-nic", "none",
           "-no-reboot", "-serial", "file:serial.log", "-monitor", "unix:mon,server=on,wait=off",
           "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={firmware}/OVMF_CODE_4M.fd",
           "-drive", "if=pflash,format=raw,unit=1,file=vars.fd", *media]
    with (out / "qemu.log").open("wb") as log, socket.socket(socket.AF_UNIX) as monitor:
        vm = subprocess.Popen(cmd, cwd=out, stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 50
            sent = False
            while time.monotonic() < deadline:
                if vm.poll() is not None:
                    raise RuntimeError(f"VM terminated during {out.name}")
                data = serial.read_bytes()
                if b"Thread Crash Report" in data or b"KERNEL PANIC" in data:
                    raise RuntimeError(f"Boot fault in {serial}")
                if not sent and b"[UEFI] Framebuffer:" in data:
                    monitor.settimeout(4)
                    monitor.connect(str(out / "mon"))
                    time.sleep(0.5)
                    for key in keys:
                        monitor.sendall(f"sendkey {key}\n".encode())
                        time.sleep(0.32)
                    sent = True
                # A successful spawn alone misses faults on the first con_write.
                if sent and (b"spawn: '/System/bin/neofetch'" in data if expected == "text"
                             else b"installer: ui ready" in data):
                    break
                time.sleep(0.1)
            else:
                raise TimeoutError(serial)
            time.sleep(2)
            data = serial.read_bytes()
            match = re.search(rb'Boot params: "([^"]+)"', data)
            assert match, serial
            flags = match[1].split()
            assert b"setup" in flags and (b"iso_disk" if raw else b"iso_cd") in flags
            assert not raw or re.search(rb'\besp=\d+\b', match[1])
            assert (b"bootlog" in flags) == (expected != "default")
            assert (b"nopad" in flags) == (expected == "nopad")
            if expected == "nopad":
                assert b"I2C touchpad skipped" in data
            assert (b"nops2" in flags) == (expected == "nops2")
            if expected in ("nops2", "absent"):
                assert b"PS/2 mouse initialized" not in data
                if expected == "nops2":
                    assert b"PS/2 controller skipped" in data
            else:
                assert b"PS/2 mouse initialized" in data, serial
            assert (b"nogui" in flags) == (expected == "text")
            assert b"Thread Crash Report" not in data and b"KERNEL PANIC" not in data
            assert vm.poll() is None
            monitor.sendall(b"screendump result.ppm\n")
            time.sleep(0.5)
            assert (out / "result.ppm").stat().st_size > 0
            print(out.name, match[1].decode(), "OK")
        finally:
            if vm.poll() is None:
                vm.terminate()
            vm.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--firmware", type=Path, default=Path("/usr/share/OVMF"))
    args = parser.parse_args()
    for name, usb, sequence, mode in [
        ("usb-no-pad", True, ["t"], "nopad"),
        ("usb-no-ps2", True, ["p"], "nops2"),
        ("usb-absent", True, ["v"], "absent"),
        ("optical", False, [], "default"),
        ("menu", False, ["esc", "down", "ret"], "verbose"),
        ("usb-verbose", True, ["v"], "verbose"),
        ("usb-text", True, ["n"], "text"),
    ]:
        boot(args.iso.resolve(), args.output.resolve() / name, args.firmware.resolve(),
             usb, sequence, mode)
