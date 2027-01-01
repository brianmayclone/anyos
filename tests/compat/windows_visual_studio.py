#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run an explicitly authorized online Community installation on a disposable clean guest."""
import argparse
import hashlib
from pathlib import Path

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot
from run import check
from windows_setup_exit import check_setup, clean_base

DRIVE = "/System/var/wxe/drive_c/"
MEDIA = {
    "ndp48.exe": "0a3a390c47e639d0f7fc65b21195fee6b7f65b066f80f70c60fab191d14b7e40",
    "vs_community.exe": "7c8f3de867c57aa86d7f0b159420173b2ed8fece62848e90ffcf093759dd0890",
}
ROOT_DIR = DRIVE + "VSProbe"
OUTPUTS = (ROOT_DIR + "/Common7/IDE/devenv.exe", ROOT_DIR + "/MSBuild/Current/Bin/MSBuild.exe")


def media(directory):
    files = []
    for name, digest in MEDIA.items():
        path = directory / name
        with path.open("rb") as stream:
            check(hashlib.file_digest(stream, "sha256").hexdigest() == digest, f"unexpected {name}")
        files.append((path, DRIVE + name))
    return files


def install(guest):
    guest.command("wxe setup", timeout=120)
    for name, options, timeout in (
        ("ndp48.exe", "/q /norestart", 1200),
        # anysh consumes one backslash before passing the absolute path to WXE.
        ("vs_community.exe", r"--quiet --wait --norestart --installPath C:\\VSProbe "
         "--add Microsoft.VisualStudio.Workload.ManagedDesktop", 7200),
    ):
        path = DRIVE + name
        result = guest.command(f"wxe run --compat-build 17763 {path} {options}",
                               timeout=timeout, expected_status=0)
        check_setup(result, path, report_spins=True)
    guest.command("sync", timeout=180, expected_status=0)


def executable(data):
    pe = int.from_bytes(data[60:64], "little")
    if not data.startswith(b"MZ") or pe < 64 or data[pe:pe+4] != b"PE\0\0":
        return False
    count = int.from_bytes(data[pe+6:pe+8], "little")
    size = int.from_bytes(data[pe+20:pe+22], "little")
    table = pe + 24 + size
    if not count or size < 96 or table + count * 40 > len(data):
        return False
    if data[pe+24:pe+26] not in (b"\x0b\x01", b"\x0b\x02"):
        return False
    payload = False
    for pos in range(table, table + count * 40, 40):
        length = int.from_bytes(data[pos+16:pos+20], "little")
        start = int.from_bytes(data[pos+20:pos+24], "little")
        if length:
            if start < table + count * 40 or start + length > len(data):
                return False
            payload = True
    return payload


def verify(disk):
    files = read(disk, OUTPUTS)
    for path in OUTPUTS:
        data = files.get(path, b"")
        check(executable(data), f"missing or invalid installed executable {path}")
        print(path, len(data), hashlib.sha256(data).hexdigest(), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("media", type=Path)
    parser.add_argument("--base", type=Path, default=ROOT / "clean")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--authorized-online-install", required=True, action="store_true",
                        help="requires prior permission for downloads and both unattended installs")
    parser.add_argument("--expected-commit", help="release commit or at least ten hex digits")
    args = parser.parse_args()
    base = clean_base(args.base, args.expected_commit)
    files = media(args.media)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    args.persistent_overlay = args.nvme = True
    disk = args.output / "vs.qcow2"
    overlay(base, disk, files)
    try:
        check(entry_types(disk, [ROOT_DIR])[ROOT_DIR] is None, "installation directory already exists")
        with boot(args, disk, fresh=True, online=True) as guest:
            install(guest)
            guest.screenshot("setup")
        verify(disk)
    finally:
        disk.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
