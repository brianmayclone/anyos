#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run WXE console and window programs on a clean offline text boot (#2426)."""
import argparse
from contextlib import nullcontext
from pathlib import Path
import re
import subprocess
import tempfile
import time
from unittest.mock import patch

from common_base import DISK, ROOT, overlay
import linux_gui
from overlay_files import inject_esp_kernel
from run import Guest, check


class TextGuest(Guest):
    def login(self, reboot, *, boot_keys, standard_user):
        self.wait(rb"\[UEFI\] Framebuffer:")
        time.sleep(.5)
        self.key("n")
        self.start_preview()
        self.wait(rb'Boot params: "[^"]*\bnogui\b')
        pattern = rb"textmode_console spawned \(TID=(\d+)\)"
        shell = re.search(pattern, self.wait(pattern))[1]
        time.sleep(2)
        self.enter("root")
        time.sleep(.4)
        self.enter("")
        time.sleep(1)
        self.screenshot("login")
        # The text boot entry omits verbose logging. Enable it only in this VM.
        self.enter("loud")
        self.wait(rb"kernel: serial verbose mode enabled", 15)
        self.done = rb"lxe exit: tid=\d+ parent=" + shell + rb" code=0 "
        self.wait(self.done, 10)


def probe(guest, name, desktop):
    window = name.startswith("window")
    status = int(window and not desktop)
    guest.enter(f"wxe run --status /System/bin/{name}.exe")
    try:
        block = guest.finish_windows(status, 30)
    finally:
        guest.screenshot(name)
    check(not re.search(rb"EXCEPTION:|Thread Crash Report|\[FATAL\]|PANIC", block),
          f"guest fault during {name}, see {guest.log}")
    spawn = rb"wxe spawn: '/System/bin/" + name.encode() + rb"\.exe' -> T(\d+) "
    process = re.search(spawn, block)
    check(process and re.search(rb"wxe run: process " + process[1] + rb" exited with %d\b" % status,
                                block), f"missing process result for {name}")
    if status:
        check(re.search(rb"wxe refused: P" + process[1] + rb" service 0x[0-9a-f]+ error 1459\b",
                        block), f"missing interactive window station error for {name}")
    message = b"needs a graphical desktop to open a window"
    check(block.count(message) == (1 if status else 0), f"unexpected diagnostic for {name}")
    host = b"spawn: '/System/bin/wxeui'" in block
    check(host == (window and desktop), f"unexpected window host state for {name}")
    print(name, "exit", status, flush=True)


def notepad(guest, desktop):
    path = "/Applications/Notepad.app/Notepad"
    start = guest.offset
    guest.enter(path)
    spawn = rb"spawn: '" + re.escape(path.encode()) + rb"' -> T(\d+) "
    tid = re.search(spawn, guest.wait(spawn, 20))[1]
    if desktop:
        guest.wait(rb"first_present tid=" + tid + rb" win=", 20)
        guest.screenshot("notepad")
        guest.key("alt-f4")
    # Graphical launches are parented by sessionhost rather than the shell.
    guest.offset = start
    block = guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=\d+ ", 20)
    if not desktop:
        guest.screenshot("notepad")
    check(not re.search(rb"EXCEPTION:|Thread Crash Report|PANIC:", block),
          f"native window fault in Notepad T{tid.decode()}, see {guest.log}")
    check(block.endswith(b" code=0 "), "Notepad did not close normally")
    check(block.count(b"Notepad needs a graphical desktop.") == int(not desktop),
          "unexpected Notepad diagnostic")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--native", type=Path, help="also check Notepad and libanyui.so from this sysroot")
    parser.add_argument("--init-probe", type=Path,
                        help="direct DLL probe built by build-native-anyui-init.sh")
    parser.add_argument("--desktop", action="store_true", help="run the graphical control instead")
    parser.add_argument("--host", type=Path, help="replacement /System/bin/wxeui")
    parser.add_argument("--kernel", type=Path, help="private flat kernel.bin")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    base = (ROOT / "clean").resolve(strict=True)
    here = Path(__file__).resolve().parent
    repo = here.parents[1]
    out = args.output
    subprocess.run(["bash", here / "build-pe-window-order.sh", out / "window.exe",
                    out / "window32.exe"], check=True)
    subprocess.run(["bash", here / "build-pe-console64.sh", out / "console.exe"], check=True)
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", repo / "include", "-DDETAILED=1",
                    "-c", here / "native-log.c", "-o", out / "native.o"], check=True)
    subprocess.run(["ld.lld", "-T", repo / "libs/stdlib/link.ld", "--oformat=binary",
                    out / "native.o", "-o", out / "loud"], check=True)
    files = [(out / name, "/System/bin/" + name)
             for name in ("window.exe", "window32.exe", "console.exe", "loud")]
    if args.native:
        for path in ("/Applications/Notepad.app/Notepad", "/Libraries/libanyui.so"):
            files.append(((args.native / path.lstrip("/")).resolve(strict=True), path))
    if args.init_probe:
        files.append((args.init_probe.resolve(strict=True), "/System/bin/uiinit"))
    if args.host:
        files.append((args.host.resolve(strict=True), "/System/bin/wxeui"))
    with tempfile.TemporaryDirectory(dir=out) as work:
        disk = Path(work) / "text.qcow2"
        overlay(base, disk, files)
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, args.kernel)
        login = nullcontext() if args.desktop else patch.object(linux_gui, "Guest", TextGuest)
        with login, linux_gui.boot(
                args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup", timeout=60)
            for name in ("console", "window", "window32"):
                probe(guest, name, args.desktop)
            if args.init_probe:
                block = guest.command("uiinit", timeout=20)
                expected = b"1 1" if args.desktop else b"0 0"
                check(re.findall(rb"ANYUI_INIT ([^\r\n]+)", block) == [expected],
                      "unexpected anyui_init results")
                print("anyui_init", expected.decode(), flush=True)
            if args.native:
                notepad(guest, args.desktop)


if __name__ == "__main__":
    main()
