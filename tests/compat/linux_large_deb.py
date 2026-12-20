#!/usr/bin/env python3
"""Check large, block-compressed Debian data packages in a disposable LXE guest.

Pass a local Debian Bookworm 0ad-data_0.0.26-1_all.deb. The guest stays
offline and the package and extracted game files stay outside the repository.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import check

DEB_SHA256 = "53745ae74d05bccf6783400fa98f3932b21729ab9d2e86151aa2c331c3455178"
ZIP_SHA256 = b"451d739a9825e18597502996f082afbeb51796175b4f0814e30a3705ee35af17"
ZIP_PATH = "/usr/share/games/0ad/mods/public/public.zip"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("deb", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--lxe", type=Path, help="override just the client under test")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    base = (ROOT / "current").resolve()
    print("Guest base", json.loads((base / "manifest.json").read_text())["commit"])
    digest = hashlib.sha256()
    with args.deb.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    check(digest.hexdigest() == DEB_SHA256, "expected Debian 0ad-data 0.0.26-1")
    files = [(args.deb.resolve(), "/large.deb")]
    if args.lxe:
        files.append((args.lxe.resolve(), "/System/bin/lxe"))
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE large Debian package")
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        disk = Path(work) / "guest.qcow2"
        overlay(base, disk, files)
        with boot(args, disk, fresh=True) as guest:
            guest.command("lxe pkg install /large.deb", timeout=600)
            out = guest.command(f"lxe run /usr/bin/sha256sum {ZIP_PATH}", timeout=240)
            check(ZIP_SHA256 in out, "3,260,583,542-byte payload checksum mismatch")
    print("PASS large Debian package extraction and payload integrity")


if __name__ == "__main__":
    main()
