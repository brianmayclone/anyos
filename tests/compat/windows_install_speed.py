#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Time the installation and removal of the packages of build_install_speed.py.

windows_install_speed.py FIXTURE [--wxe WXE] [--rounds N] --output NEW

One fresh offline guest with an NVMe disk in /dev/shm. It starts without the
detailed log, which takes more time than the installation. At each start, svc
calls "sysupdate retire" before it prepares the Windows programs. Here that is
the shell with a script named "retire", which prepares them, runs all steps,
writes what `time` says and restarts, which ends the guest. "sync" is what was
not on the disk yet.
"""
from pathlib import Path
import json
import os
import re
import shutil
import statistics
import subprocess
import tempfile

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import MEMORY, parser
from run import check

DRIVE = "/System/var/wxe/drive_c"
NSIS = "C:/AnyosSpeedNsis"
MSIEXEC = "wxe run --status C:/Windows/SysWOW64/msiexec.exe"
# The uninstaller goes on from a copy of itself after the first process has
# ended, so its time ends when the folder is gone.
REMOVE = f"""wxe run --status {NSIS}/remove.exe /S
while ls {DRIVE}/{NSIS[3:]} > /remove-list; do sleep 0.05; done
"""
STEPS = {
    "MSI install": f"{MSIEXEC} /i C:/speed.msi /qn",
    "MSI remove": f"{MSIEXEC} /x C:/speed.msi /qn",
    "NSIS install": "wxe run --status C:/speed.exe /S",
    "NSIS remove": "sh /remove-nsis",
}


def script(rounds):
    # The program stays as the task scheduler. The first start also unpacks Android, which takes about 20 seconds.
    lines = ["wxe --prepare-system &", "sleep 30"]
    for turn in range(rounds):
        for i, command in enumerate(STEPS.values()):
            lines += [f"time {command} > /speed-{turn}-{i}.txt", f"time sync > /speed-{turn}-{i}s.txt"]
    # In a script the shell refuses its own reboot, so this has to be the program.
    return "\n".join([*lines, "sync", "/System/bin/reboot", ""])


def milliseconds(text, *, sync, label):
    # A later success must never hide an earlier failed process. sync only
    # prints the time, so it must have no WXE status at all.
    status = "" if sync else r"wxe run: process [1-9][0-9]* exited with 0\n"
    match = re.fullmatch(status + r"\nreal\t([0-9]+)m([0-5]?[0-9])\.([0-9]{3})s\n", text)
    check(match is not None, f"{label}: invalid timing receipt {text!r}")
    minutes, seconds, part = match.groups()
    return (int(minutes) * 60 + int(seconds)) * 1000 + int(part)


def main():
    cli = parser()
    cli.add_argument("fixture", type=Path)
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--wxe", type=Path, help="a wxe program to test instead of the one of the image")
    cli.add_argument("--rounds", type=int, default=3)
    args = cli.parse_args()
    if args.rounds < 1:
        cli.error("--rounds must be positive")
    out = args.output.resolve()
    out.mkdir(parents=True)
    # The disk of the computer would measure the work of others.
    check(shutil.disk_usage("/dev/shm").free > 4 << 30, "not enough room in /dev/shm")
    with tempfile.TemporaryDirectory(dir="/dev/shm") as work:
        disk = Path(work) / "run.qcow2"
        base = args.base.resolve(strict=True)
        (Path(work) / "retire").write_text(script(args.rounds))
        files = [(args.fixture / name, f"{DRIVE}/{name}") for name in ("speed.msi", "speed.exe")]
        (Path(work) / "remove-nsis").write_text(REMOVE)
        files += [(Path(work) / name, f"/{name}") for name in ("remove-nsis", "retire")]
        files += [(base / "sysroot/System/bin/sh", "/System/bin/sysupdate")]
        if args.wxe:
            files.append((args.wxe, "/System/bin/wxe"))
        overlay(base, disk, files)
        label = os.environ.get("ANYOS_VM_PREVIEW_LABEL", "anyOS install speed")
        guest = subprocess.Popen([args.qemu, "-name", label, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", str(MEMORY),
                        "-display", "none", "-vga", "std", "-no-reboot", "-nic", "none",
                        "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                        "-drive", f"if=none,id=os,format=qcow2,cache=unsafe,file={disk}",
                        "-device", "nvme,drive=os,serial=anyos", "-serial", f"file:{out / 'verify.log'}"])
        try:
            guest.wait(60 + 60 * args.rounds)
        except subprocess.TimeoutExpired:
            print("the guest did not end by itself")
        finally:
            # This way QEMU writes everything to the file of the disk.
            guest.terminate()
            guest.wait()
        paths = {(name, turn, end): f"/speed-{turn}-{i}{end}.txt" for turn in range(args.rounds)
                 for i, name in enumerate(STEPS) for end in ("", "s")}
        folder = f"{DRIVE}/{NSIS[3:]}"
        rest = f"{folder}/remove.exe"
        texts = read(disk, [*paths.values(), rest])
        check(rest not in texts, "the NSIS program is still there after its removal")
        check(entry_types(disk, [folder])[folder] is None, "NSIS installation folder still exists")
    if len(texts) < len(paths):
        print({path: text.decode(errors="replace")[-60:] for path, text in texts.items()})
    results = {}
    for (name, turn, end), path in paths.items():
        text = texts.get(path, b"").decode(errors="replace")
        key = name + (" sync" if end else "")
        elapsed = milliseconds(text, sync=bool(end), label=f"round {turn}, {key}")
        results.setdefault(key, []).append(elapsed)
    (out / "times.json").write_text(json.dumps(results))
    for name, times in results.items():
        print(f"{name:18} {statistics.median(times):6.0f} ms  {times}")
    print("PASS", len(STEPS) * args.rounds, "steps")


if __name__ == "__main__":
    main()
