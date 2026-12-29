#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare WinMerge x64 file and folder launches in one disposable VM (#2560)."""
import argparse
import hashlib
from pathlib import Path
import re
import tempfile
import time
import zipfile

from common_base import overlay
from linux_gui import boot
from run import check
from windows_apps import FINISHED, HOST

DRIVE = "/System/var/wxe/drive_c"
ZIP_SHA256 = "efffb5e08fa0e4fa8035ea57dac811a2d23927063baa6e63998fa8b621b27934"
EXIT = rb"wxe run: process (?P<tid>\d+) exited with (?P<status>\d+)\s"
SPAWN = rb"wxe spawn: '" + re.escape(DRIVE.encode()) + rb"/wm/WinMergeU\.exe' -> T(\d+) "


def stage(args, work):
    with args.zip.open("rb") as stream:
        check(hashlib.file_digest(stream, "sha256").hexdigest() == ZIP_SHA256,
              "expected the official WinMerge 2.16.60.2 x64 portable ZIP")
        stream.seek(0)
        with zipfile.ZipFile(stream) as archive:
            archive.extractall(work)
    files = [(work / "WinMerge", DRIVE + "/wm")]
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    for name, value in (("left", b"fresh"), ("right", b"old version")):
        folder = work / name
        folder.mkdir()
        (folder / "sample.txt").write_bytes(value)
        files.append((folder, DRIVE + "/" + name))
    disk = work / "winmerge.qcow2"
    overlay(args.build / "common-base" / args.base, disk, files)
    return disk


def launch(guest, name, arguments):
    start = guest.offset
    guest.enter(f"wxe run {DRIVE}/wm/WinMergeU.exe{arguments}")
    # More than one WXE host can start before the main window appears.
    guest.wait(HOST + b"|" + FINISHED, 40)
    time.sleep(5)
    guest.screenshot(name)
    with guest.log.open("rb") as stream:
        stream.seek(start)
        finished = re.search(EXIT, stream.read())
    if not finished:
        guest.key("alt-f4")
    # Read the actual PE exit even if it arrived during Alt+F4. Replay the
    # same block for finish_windows to check it against the shell status.
    guest.offset = start
    result = re.search(EXIT, guest.wait(EXIT, 30))
    tid, status = result["tid"], int(result["status"])
    guest.offset = start
    block = guest.finish_windows(status, 30)
    check(re.findall(SPAWN, block) == [tid], f"{name} exit does not match WinMerge launch")
    print(name, "T" + tid.decode(), "exit", status, flush=True)
    if status:
        fault = re.search(rb"wxe exception: T" + tid + rb" (0x[0-9a-f]+ in winmergeu\.exe "
                          rb"at 0x[0-9a-f]+, access [0-9]+ of 0x[0-9a-f]+)", block)
        if fault:
            print(name, "first WinMerge access report", fault[1].decode(), flush=True)
    if status == 0:
        check(b"first_present tid=" in block, f"{name} did not present a window")
    if name == "files":
        for side in ("left", "right"):
            opened = rf"wxe file: open 'C:\{side}\sample.txt' error 0".encode()
            check(opened in block, f"missing successful open of {side}/sample.txt")
    return status


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("zip", type=Path)
    parser.add_argument("--wxe", type=Path, help="private /System/bin/wxe for this guest")
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--base", choices=("clean", "lxe", "current"), default="current")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output = Path(tempfile.mkdtemp(dir=args.build.resolve(), prefix="winmerge-"))
    print("Logs and screenshots", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = stage(args, Path(tmp))
        with boot(args, disk, fresh=True) as guest:
            guest.command("wxe setup")
            check(launch(guest, "empty", "") == 0, "empty launch failed")
            check(launch(guest, "files", " c:/left/sample.txt c:/right/sample.txt") == 0,
                  "file comparison launch failed")
            results = [launch(guest, f"folders-{n}", " c:/left c:/right") for n in (1, 2)]
            check(results == [0, 0], f"folder launch exit codes {results}")
    print("PASS WinMerge launches. Inspect screenshots for comparison results.")


if __name__ == "__main__":
    main()
