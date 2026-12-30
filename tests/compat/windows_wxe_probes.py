#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the WXE dialog, control, conversion and SIP probes on the clean shared base."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import check


def build_probes(work, sip_only):
    scripts = Path(__file__).resolve().parent

    def build(name, *args):
        subprocess.run(["bash", scripts / f"build-pe-{name}.sh", *args],
                       env=dict(os.environ, TMPDIR=str(work)), check=True)

    # A reader must run after its writer exits and in the same registry view.
    build("sip", work)
    names = ["sip64add", "sip64read", "sip32add", "sip32read"]
    if not sip_only:
        for name in ("modeless", "hooks", "toolbar", "placement", "taskdialog32", "drawing32", "storage32", "core-sets32"):
            build(name, work / f"{name}.exe")
            names.append(name)
        for bits in ("32", "64"):
            build("popup-menu", work / f"popup{bits}.exe", bits)
            names.append("popup" + bits)
        for name in ("msaa", "gdip-codecs", "restart"):
            build(name, work / f"{name}32.exe", work / f"{name}64.exe")
            names.extend([name + "32", name + "64"])
        build("plugin32", work)
        names.append("plugin32")
        build("strings32", work / "strings32.exe")
        build("strings32", work / "fixed32.exe", "fixed32")
        build("strings32", work / "strings64.exe", "x64")
        build("strings32", work / "fixed64.exe", "fixed64")
        build("tabs", work / "tabs32.exe", work / "tabs64.exe")
        names.extend(["strings32", "fixed32", "strings64", "fixed64", "tabs32", "tabs64"])
    return [(work / f"{name}.exe", f"/System/bin/{name}.exe") for name in names]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--sip-only", action="store_true")
    args = parser.parse_args()
    args.output = Path(tempfile.mkdtemp(dir=ROOT.parent, prefix="wxe-probes-")).resolve()
    print("Probe logs", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        probes = build_probes(work, args.sip_only)
        disk = work / "wxe.qcow2"
        plugins = [] if args.sip_only else ["plugin32.dll", "reject32.dll"]
        overlay(ROOT / "clean", disk, probes + [(work / dll, "/System/bin/" + dll) for dll in plugins])
        with boot(args, disk, fresh=True) as guest:
            guest.command("wxe setup")
            for dll in plugins:
                guest.command(f"cp /system/bin/{dll} /system/var/wxe/drive_c/{dll}")
            for _, path in probes:
                output = guest.command("wxe run " + path.lower())
                check(re.search(rb"wxe run: process \d+ exited with 0\b", output),
                      f"{path} failed, see {guest.log}")
                print("PASS", path, flush=True)


if __name__ == "__main__":
    main()
