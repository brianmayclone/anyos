#!/usr/bin/env python3
"""Check the Win64 LibreOffice version and capture a separate UI launch."""
import argparse
from pathlib import Path
import re
import time

from common_base import ROOT, overlay
from linux_gui import boot
from overlay_files import inject_esp_kernel
from run import check


def run(args):
    app = args.app.resolve(strict=True)
    for name in ("program/soffice.bin", "program/mergedlo.dll", "share/registry/main.xcd"):
        check((app / name).is_file(), f"missing {name}")
    base = (ROOT / "current").resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "test.qcow2"
    files = [(app / name, "/System/var/wxe/drive_c/LibreOffice/" + name)
             for name in ("program", "presets", "share")]
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve())
    with boot(args, disk, fresh=True, online=False) as guest:
        guest.command("wxe setup", timeout=120)
        output = guest.command("wxe libreoffice --version", timeout=120)
        guest.screenshot("version")
        version = re.search(rb"LibreOffice (\d+\.\d+\.\d+\.\d+)", output)
        check(version, "missing LibreOffice version")
        check(re.search(rb"wxe run: process \d+ exited with 0\b", output), "unexpected PE exit")
        print("PASS LibreOffice", version[1].decode(), "version probe", flush=True)
        if args.capture:
            start = guest.log.stat().st_size
            guest.enter("wxe libreoffice --" + args.capture)
            for i in range(1, 13):
                time.sleep(5)
                guest.screenshot(f"{args.capture}-{5*i}")
                with guest.log.open("rb") as stream:
                    stream.seek(start)
                    trace = stream.read()
                check(b"KERNEL PANIC" not in trace, "guest panic")
                exited = re.search(rb"wxe run: process \d+ exited with (\d+)", trace)
                if exited:
                    raise RuntimeError(f"{args.capture} exited during startup with {int(exited[1]):#010x}")
                check(b"[FATAL]" not in trace, "WXE launch failed")
            print("UI captures require manual inspection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--wxe", type=Path)
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--capture", choices=("writer", "calc"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    run(parser.parse_args())
