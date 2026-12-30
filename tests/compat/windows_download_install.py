#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the GUI-only 7-Zip 26.07 x86 download exercise (#2412, #2811).

Use a fresh guest, 1024x768, verbose first boot. In Surf visit the official
7-Zip download page. Click the Windows x86 EXE and save it under NAME below.
Open it from Surf's download list, cancel, then double-click the same file
in Finder and install. Launch File Manager from the app menu, browse to
C:\\Users\\root\\Downloads and close it. Restart anyOS from the system menu,
launch File Manager again, capture the restored listing and shut down.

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


def check_launches(log):
    before, restart, after = log.partition(b"kernel: reboot requested")
    if not restart or b"[UEFI] Framebuffer:" not in after:
        raise ValueError("no second boot")
    offset = 0
    for program, size, status, action in (
        (NATIVE, b"400x224", 1, None),
        (NATIVE, b"400x224", 0, "open"),
        (MANAGER, b"632x449", 0, "search"),
    ):
        spawn = rb"wxe spawn: '" + re.escape(program.encode()) + rb"' -> T(\d+) \(pe32,"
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
        if action and f"wxe file: {action} 'C:{WINDOWS}' error 0".encode() not in block:
            raise ValueError(f"missing Downloads {action}")
        offset = exits[0].end()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("disk", type=Path)
    args = parser.parse_args()
    check_launches(args.log.read_bytes())
    with TemporaryDirectory() as work:
        path = Path(work) / "setup.exe"
        size = extract(args.disk, NATIVE, path)
        if size != 1363342 or sha256(path.read_bytes()).hexdigest() != DIGEST:
            raise ValueError("download differs from 7z2607.exe")
    print("Both setup launches, installed File Manager, restart and native file digest verified")


if __name__ == "__main__":
    main()
