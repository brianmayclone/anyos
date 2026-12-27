#!/usr/bin/env python3
"""Exercise the UEFI installer without an installation target (Linux/KVM, OVMF, Tesseract)."""

import argparse
from pathlib import Path
import re
import shutil
import socket
import subprocess
import time

if __package__:
    from . import vm_preview
else:
    import vm_preview


def check_text_keyboard(monitor, out):
    """Type digits into the login field through the emulated i8042 keyboard."""
    def read_screen(name):
        path = out / (name + ".ppm")
        path.unlink(missing_ok=True)
        monitor.sendall(f"screendump {name}.ppm\n".encode())
        time.sleep(0.5)
        return subprocess.check_output(
            ["tesseract", str(path), "stdout", "--psm", "11"],
            stderr=subprocess.DEVNULL, text=True,
        )

    for _ in range(10):
        if "login:" in read_screen("before-input").lower():
            break
    else:
        raise AssertionError("Textmode login prompt did not appear")
    for digit in "12345678":
        monitor.sendall(f"sendkey {digit}\n".encode())
        time.sleep(0.2)
    visible = read_screen("after-input")
    assert "12345678" in visible.replace(" ", ""), visible
    print("PS/2 numeric input echoed at text console", flush=True)


def wake(monitor):
    """QEMU 10.2 without a window can miss the end of a disk read with io_uring
    and then sleeps until something else happens. A command wakes it."""
    try:
        monitor.sendall(b"info name\n")
        monitor.recv(65536, socket.MSG_DONTWAIT)
    except BlockingIOError:
        pass


def boot(iso, out, firmware, raw, keys, expected):
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(firmware / "OVMF_VARS_4M.fd", out / "vars.fd")
    serial = out / "serial.log"
    serial.write_bytes(b"")
    (out / "result.ppm").unlink(missing_ok=True)
    (out / "mon").unlink(missing_ok=True)
    media = ["-cdrom", str(iso)]
    if raw:
        media = ["-drive", f"if=none,id=stick,format=raw,snapshot=on,file={iso}",
                 "-device", "qemu-xhci", "-device", "usb-storage,id=bootstick,drive=stick,bootindex=1"]
    if expected == "late":
        media.extend(["-drive", f"if=none,id=late,format=raw,snapshot=on,file={iso}"])
    if expected in ("nops2", "absent"):
        media.extend(["-device", "usb-kbd", "-device", "usb-mouse"])
    if expected == "absent":
        media.extend(["-machine", "pc,i8042=off"])
    if raw and expected in ("verbose", "probeps2"):
        media.extend(["-machine", "pc,vmport=off"])
    cmd = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4",
           "-m", "4096", "-display", "none", "-vga", "std", "-nic", "none",
           "-no-reboot", "-serial", "file:serial.log", "-monitor", "unix:mon,server=on,wait=off",
           "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={firmware}/OVMF_CODE_4M.fd",
           "-drive", "if=pflash,format=raw,unit=1,file=vars.fd", *media]
    with (out / "qemu.log").open("wb") as log, socket.socket(socket.AF_UNIX) as monitor:
        attach = vm_preview.standalone_monitor(cmd)
        vm = subprocess.Popen(cmd, cwd=out, stdout=log, stderr=subprocess.STDOUT)
        attach(vm, serial)
        try:
            deadline = time.monotonic() + 50
            monitor.settimeout(4)
            while True:
                try:
                    monitor.connect(str(out / "mon"))
                    break
                except (FileNotFoundError, ConnectionRefusedError):
                    if vm.poll() is not None or time.monotonic() > deadline:
                        raise
                    time.sleep(0.1)
            sent = False
            removed = reattached = False
            while time.monotonic() < deadline:
                if vm.poll() is not None:
                    raise RuntimeError(f"VM terminated during {out.name}")
                wake(monitor)
                data = serial.read_bytes()
                if b"Thread Crash Report" in data or b"KERNEL PANIC" in data:
                    raise RuntimeError(f"Boot fault in {serial}")
                if not sent and b"[UEFI] Framebuffer:" in data:
                    time.sleep(0.5)
                    for key in keys:
                        monitor.sendall(f"sendkey {key}\n".encode())
                        time.sleep(0.32)
                    sent = True
                if expected == "late" and sent:
                    # Firmware has loaded the kernel. Delay the return of the
                    # same media until after the first native installer scan.
                    if not removed and b"Boot params:" in data:
                        monitor.sendall(b"device_del bootstick\n")
                        removed = True
                    if removed and not reattached and b"Installer missing:" in data:
                        # The user reads what to do while the start waits.
                        time.sleep(1)
                        monitor.sendall(b"screendump hint.ppm\n")
                        time.sleep(1)
                        monitor.sendall(b"device_add usb-storage,drive=late\n")
                        reattached = True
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
            if expected == "late":
                assert reattached and re.search(rb"Installer found after [1-9]\d* USB rescans", data), serial
                hint = subprocess.check_output(["tesseract", str(out / "hint.ppm"), "stdout", "--psm", "11"],
                                               stderr=subprocess.DEVNULL, text=True)
                assert "plug it in again" in " ".join(hint.split()), hint
            flags = match[1].split()
            assert b"setup" in flags and (b"iso_disk" if raw else b"iso_cd") in flags
            assert not raw or re.search(rb'\besp=\d+\b', match[1])
            assert (b"bootlog" in flags) == (expected != "default")
            assert (b"ax201=scan" in flags) == (expected == "ax201")
            assert (b"ax201=client" in flags) == (expected == "client")
            assert (b"nopad" in flags) == (expected == "nopad")
            if expected == "nopad":
                assert b"I2C touchpad skipped" in data
            assert (b"probeps2" in flags) == (expected == "probeps2")
            if expected == "probeps2":
                assert b"requested=true" in data
            assert (b"nops2" in flags) == (expected == "nops2")
            if expected in ("nops2", "absent"):
                assert b"[USB-HID] registered Keyboard" in data, serial
                assert b"[USB-HID] registered Mouse" in data, serial
                assert b"PS/2 keyboard initialized" not in data
                assert b"PS/2 mouse initialized" not in data
                if expected == "nops2":
                    assert b"PS/2 controller skipped" in data
            else:
                assert b"PS/2 keyboard initialized" in data, serial
                if expected == "probeps2" and b"atkbd" in flags:
                    assert b"PS/2 firmware keyboard handoff (AUX first)" in data, serial
                    assert b"PS/2 controller firmware translation " in data, serial
                    assert b"PS/2 scan set 2 acknowledged" in data, serial
                    assert b"PS/2 keyboard active config verified" in data, serial
                    assert b"PS/2 keyboard translated initialization passed" in data, serial
                assert b"PS/2 mouse initialized" in data, serial
            assert (b"nogui" in flags) == (expected == "text")
            assert b"Thread Crash Report" not in data and b"KERNEL PANIC" not in data
            assert vm.poll() is None
            if expected == "text":
                check_text_keyboard(monitor, out)
            if raw and expected in ("verbose", "probeps2"):
                # Exercise the relative PS/2 path without USB or absolute VM input.
                monitor.sendall(b"mouse_move 45 12\n")
                time.sleep(0.5)
                monitor.sendall(b"sendkey caps_lock\n")
                time.sleep(0.5)
                assert b"[mouse] first IRQ12" in serial.read_bytes()
            check_navigation = raw and expected in ("verbose", "probeps2", "nops2", "absent")
            if check_navigation:
                monitor.sendall(b"sendkey ret\n")
                time.sleep(1)
                monitor.sendall(b"screendump license.ppm\n")
                time.sleep(0.5)
                license_text = subprocess.check_output(
                    ["tesseract", str(out / "license.ppm"), "stdout", "--psm", "11"],
                    stderr=subprocess.DEVNULL, text=True,
                ).lower()
                assert "license agreement" in license_text, license_text
                monitor.sendall(b"sendkey esc\n")
                time.sleep(1)
            monitor.sendall(b"screendump result.ppm\n")
            time.sleep(0.5)
            assert (out / "result.ppm").stat().st_size > 0
            if check_navigation:
                visible = subprocess.check_output(
                    ["tesseract", str(out / "result.ppm"), "stdout", "--psm", "11"],
                    stderr=subprocess.DEVNULL, text=True,
                ).lower().replace(" ", "")
                assert "keyboardlayout" in visible and "licenseagreement" not in visible, visible
                assert "ps/2" not in visible and "pad:notdetected" not in visible, visible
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
    parser.add_argument("--only", help="Comma-separated names of the starts to run")
    args = parser.parse_args()
    for name, usb, sequence, mode in [
        ("usb-ax201", True, ["esc"] + ["down"] * 11 + ["ret"], "ax201"),
        ("usb-ax201-client", True, ["esc"] + ["down"] * 12 + ["ret"], "client"),
        ("optical-ax201-client", False, ["esc"] + ["down"] * 12 + ["ret"], "client"),
        ("usb-no-pad", True, ["t"], "nopad"),
        ("usb-probe-ps2", True, ["k"], "probeps2"),
        ("usb-no-ps2", True, ["p"], "nops2"),
        ("usb-absent", True, ["v"], "absent"),
        ("optical", False, [], "default"),
        ("menu", False, ["esc", "down", "ret"], "verbose"),
        ("usb-verbose", True, ["v"], "verbose"),
        ("usb-late", True, ["v"], "late"),
        ("usb-text", True, ["n"], "text"),
    ]:
        if args.only and name not in args.only.split(","):
            continue
        boot(args.iso.resolve(), args.output.resolve() / name, args.firmware.resolve(),
             usb, sequence, mode)
