#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the GUI-only 7-Zip 26.07 download exercise (#2412, #2811).

Use a fresh guest, 1024x768, verbose first boot. In Surf visit the official
7-Zip download page. Click the Windows x86 EXE and save it under NAME below.
Open it from Surf's download list, cancel, then double-click the same file
in Finder and install. Launch File Manager from the app menu, browse to
C:\\Users\\root\\Downloads and close it. Restart anyOS from the system menu,
launch File Manager again, capture the restored listing and shut down.

For --msi64 use a separate fresh guest and the x64 MSI instead. Change
the filename extension to .msi. Answer No in the first confirmation and
Yes in the second. Before closing File Manager run CRC > SHA-256 on the
download. Check the Finder selection and confirmation together in a
screenshot, as WXE may log the source path on only the first open.

Run this checker on the serial log and the stopped raw UEFI disk. Inspect
the two launch sources and the second File Manager window in screenshots
separately. A normal second boot need not print WXE events.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import re
from tempfile import TemporaryDirectory

from selfhost.extract import extract

NAME = "7z2607 Prüfung (1).exe"
NATIVE = "/Users/root/Downloads/" + NAME
WINDOWS = NATIVE.replace("/", "\\")
MANAGER = "/System/var/wxe/drive_c/Program Files (x86)/7-Zip/7zFM.exe"
# ip7z/7zip release 26.07, 7z2607.exe
DIGEST = "7c6d5ef34280b52054b140a7879556bb355e409ca78614f5f93069b2bfe73506"


MSI = NATIVE.removesuffix(".exe") + ".msi"
MSIEXEC = "/System/var/wxe/drive_c/Windows/SysWOW64/msiexec.exe"
MSI_DIGEST = "0b3eed0aafd44d1a22052d84f487ab563fc05ba46260c3181436f2b9f4c3b82b"
CACHE = ("/System/var/wxe/drive_c/Program Files (x86)/MSI-23170F69-40C1-2702-2607-000001000000/"
         "wxe-23170f69-40c1-2702-2607-000001000000.msi")


def check_launches(log, msi64=False):
    before, restart, after = log.partition(b"kernel: reboot requested")
    if not restart or b"[UEFI] Framebuffer:" not in after:
        raise ValueError("no second boot")
    offset = 0
    if msi64:
        windows = WINDOWS.removesuffix(".exe") + ".msi"
        launches = (
            (MSIEXEC, b"pe32", b"432x170", 1602, [f"open '{MSI}'"]),
            (MSIEXEC, b"pe32", b"432x170", 0, []),
            (MANAGER.replace(" (x86)", ""), b"pe32+", b"632x449", 0,
             [f"search 'C:{windows}'", f"open 'C:{windows}'"]),
        )
    else:
        launches = (
            (NATIVE, b"pe32", b"400x224", 1, []),
            (NATIVE, b"pe32", b"400x224", 0, [f"open 'C:{WINDOWS}'"]),
            (MANAGER, b"pe32", b"632x449", 0, [f"search 'C:{WINDOWS}'"]),
        )
    for program, arch, size, status, actions in launches:
        spawn = rb"wxe spawn: '" + re.escape(program.encode()) + rb"' -> T(\d+) \(" + re.escape(arch) + b","
        start = re.compile(spawn).search(before, offset)
        if not start:
            raise ValueError(f"missing launch of {program}")
        exit_pattern = rb"wxe run: process " + start[1] + rb" exited with (\d+)\b"
        exits = list(re.finditer(exit_pattern, before))
        if len(exits) != 1 or int(exits[0][1]) != status or exits[0].start() <= start.end():
            raise ValueError(f"unexpected exit for {program}")
        block = before[start.end():exits[0].start()]
        host = re.search(rb"spawn: '/System/bin/wxeui' -> T(\d+) ", block)
        if not host or not re.search(rb"first_present tid=" + host[1] + rb" win=\d+ size=" + size + rb"\b",
                                     block[host.end():]):
            raise ValueError(f"missing first window for {program}")
        for action in actions:
            if not re.search(re.escape(f"wxe file: {action} error 0".encode()) + rb"\b", block):
                raise ValueError(f"missing Downloads {action}")
        if program == MSIEXEC:
            answer = b"7" if status == 1602 else b"6"
            replies = re.findall(rb"lxe exit: tid=" + host[1] + rb" parent=(\d+) code=(\d+)\b", block)
            if replies != [(start[1], answer)]:
                raise ValueError("unexpected installer confirmation")
            if status == 0 and f"path={CACHE} size=2006528 ".encode() not in block:
                raise ValueError("missing installer cache write")
        offset = exits[0].end()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("disk", type=Path)
    parser.add_argument("--msi64", action="store_true", help="check the x64 MSI on a separate guest")
    args = parser.parse_args()
    check_launches(args.log.read_bytes(), args.msi64)
    sources, length, digest = ([MSI, CACHE], 2006528, MSI_DIGEST) if args.msi64 else ([NATIVE], 1363342, DIGEST)
    with TemporaryDirectory() as work:
        for index, source in enumerate(sources):
            path = Path(work) / str(index)
            if extract(args.disk, source, path) != length or sha256(path.read_bytes()).hexdigest() != digest:
                raise ValueError(f"unexpected contents for {source}")
    print("Both setup launches, installed File Manager, restart and native file digest verified")


if __name__ == "__main__":
    main()
