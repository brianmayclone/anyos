#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the WXE dialog, control, conversion, SIP and loader probes on the clean shared base."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import GuestLost, check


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


def run_unload64(args, work):
    """Run each ownership case in a fresh process, even if the other fails."""
    subprocess.run(["bash", Path(__file__).with_name("build-pe-unload64.sh"), work], check=True)
    programs = ("dep64.exe", "unload64.exe")
    dlls = ("uses64.dll", "drop64.dll", "again64.dll", "static64.dll")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Windows/Win64 DLL unload")
    run_win64(args, work, programs, dlls)


def run_image_section(args, work):
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Tickets/Win64 image section")
    name = "image64.exe"
    subprocess.run(["bash", Path(__file__).with_name("build-pe-image-section.sh"), work / name],
                   check=True)
    run_win64(args, work, (name,))


def verify_win64(path, output):
    pattern = rb"wxe spawn: '" + re.escape(path.encode()) + rb"' -> T(\d+) \(pe32\+,"
    starts = list(re.finditer(pattern, output))
    exits = list(re.finditer(rb"wxe run: process (\d+) exited with (\d+)\b", output))
    check(len(starts) == len(exits) == 1 and int(starts[0][1]) > 0
          and starts[0].end() <= exits[0].start()
          and exits[0].groups() == (starts[0][1], b"0"),
          f"{path} Win64 starts {[m[1] for m in starts]}, exits {[m.groups() for m in exits]}")
    return int(starts[0][1])


def run_compute(args, work):
    subprocess.run(["bash", Path(__file__).with_name("build-pe-compute-calls.sh"), work / "compute-calls.exe"],
                   env=dict(os.environ, TMPDIR=str(work)), check=True)
    run_win64(args, work, ("compute-calls.exe",))


def run_win64(args, work, programs, dlls=()):
    base = (ROOT / "clean").resolve(strict=True)
    print("Clean base", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    files = (*programs, *dlls)
    drive = "/System/var/wxe/drive_c/"
    disk = work / "wxe.qcow2"
    own = [(args.wxe.resolve(), "/System/bin/wxe")] if args.wxe else []
    overlay(base, disk, [(work / f, drive + f) for f in files] + own)
    failed = []
    with boot(args, disk, fresh=True, online=False) as guest:
        guest.command("wxe setup")
        for program in programs:
            path = drive + program
            try:
                output = guest.command("wxe run --status " + path)
                pid = verify_win64(path, output)
            except GuestLost:
                raise
            except RuntimeError as error:
                # The shell returned a mismatched status or logged an error.
                # Keep the failure, but still exercise the other process.
                print(program, error, flush=True)
                failed.append(program)
                continue
            print("PASS", program, "T" + str(pid), flush=True)
    check(not failed, f"failed {failed}, see {args.output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--sip-only", action="store_true")
    group.add_argument("--unload64-only", action="store_true")
    group.add_argument("--image-section-only", action="store_true")
    group.add_argument("--compute-only", action="store_true", help="what the compute part of a graphics driver calls")
    parser.add_argument("--wxe", type=Path, help="with one of the last three: this wxe in place of that of the base")
    args = parser.parse_args()
    args.output = Path(tempfile.mkdtemp(dir=ROOT.parent, prefix="wxe-probes-")).resolve()
    print("Probe logs", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        if args.image_section_only:
            run_image_section(args, work)
            return
        if args.compute_only:
            run_compute(args, work)
            return
        if args.unload64_only:
            run_unload64(args, work)
            return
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
