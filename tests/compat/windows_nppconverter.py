#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Round-trip a selection with the bundled Notepad++ x64 Converter (#786)."""
import argparse
import hashlib
from pathlib import Path
import re
import tempfile
import time
import zipfile

from common_base import overlay
from linux_gui import boot
from qmp_mouse import SCREEN, pointer
from run import check
from windows_apps import verify_text

DRIVE = "/System/var/wxe/drive_c"
ZIP_SHA256 = "cbcefa34677e10fe6dd19802f7d6b3b9860cd6de62afeaae7680e09c51b47779"


def extract_npp(source, work):
    with source.open("rb") as stream:
        check(hashlib.file_digest(stream, "sha256").hexdigest() == ZIP_SHA256,
              "expected the official Notepad++ 8.9.9.1 portable x64 ZIP")
        stream.seek(0)
        with zipfile.ZipFile(stream) as archive:
            archive.extractall(work / "npp")
            files = [entry for entry in archive.infolist() if not entry.is_dir()]
            check(len(files) == 221 and all(
                (work / "npp" / entry.filename).read_bytes() == archive.read(entry)
                for entry in files), "incomplete Notepad++ package")


def stage(args, work):
    extract_npp(args.zip, work)
    sample = work / "sample.txt"
    sample.write_bytes(b"ABC")
    disk = work / "npp.qcow2"
    overlay(args.build / "common-base" / args.base, disk,
            [(work / "npp", DRIVE + "/npp"), (sample, DRIVE + "/sample.txt")])
    return disk


def convert(guest, mouse, reverse):
    name = "decode" if reverse else "encode"
    command = f"wxe run {DRIVE.lower()}/npp/notepad++.exe -nosession c:/sample.txt"
    done = guest.done.replace(b"code=0 ", rb"code=\d+ ")
    loaded = rb"wxe loader: loaded '[^']*/NppConverter/NppConverter\.dll'"
    guest.enter(command)
    output = guest.wait(loaded + b"|" + done, 45)
    # A repeated key in the executable name can prevent WXE from launching.
    if b"there is no such file" in output and b"wxe spawn:" not in output:
        guest.enter(command)
        output = guest.wait(loaded + b"|" + done, 45)
    check(re.search(loaded, output), f"{name} did not load Converter, see {guest.log}")
    # File-open tracing can stop before the second launch. Give the editor
    # time to paint and verify the actual saved bytes after each process exits.
    time.sleep(2)
    guest.screenshot(name + "-open")
    guest.key("ctrl-a")
    # The English Plugins menu on the stock 1024 x 768 desktop.
    mouse((666, 10), "left-down", "left-up")
    for key in ("down", "down", "right"):
        guest.key(key)
    if reverse:
        guest.key("down")
    guest.screenshot(name + "-menu")
    guest.key("ret")
    guest.key("ctrl-s")
    guest.screenshot(name + "-saved")
    guest.key("alt-f4")
    guest.finish_windows(0, 30)
    expected = b"ABC" if reverse else b"414243"
    verify_text(guest, "Notepad++", DRIVE + "/sample.txt", expected)
    print(name, "verified", expected, flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("zip", type=Path)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--base", choices=("clean", "lxe", "current"), default="current")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    check(SCREEN == (1024, 768), "expected a 1024x768 compatibility desktop")
    args.output = Path(tempfile.mkdtemp(dir=args.build.resolve(), prefix="npp-"))
    print("Logs and screenshots", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = stage(args, Path(tmp))
        qmp = str(args.output / "npp.qmp")
        with boot(args, disk, fresh=True, qmp=qmp) as guest:
            guest.command("wxe setup")
            with pointer(guest, qmp) as mouse:
                convert(guest, mouse, reverse=False)
                convert(guest, mouse, reverse=True)
    print("PASS Notepad++ Converter round trip")


if __name__ == "__main__":
    main()
