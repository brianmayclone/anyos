#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Remove an NSIS program and check that the next start deletes its rest.

NSIS removes programs with a copy of the uninstaller in Temp, and asks for the
deletion of this running copy at the next start. SETUP is nsprobe.exe, built
from windows_nsis_probe.nsi without WIZARD. It runs offline as a system task,
so with the account of approved installations.
"""
from pathlib import Path
import re
from xml.sax.saxutils import escape

from common_base import ROOT, overlay
from guest_files import entry_types
from linux_gui import boot, parser
from run import check
from windows_nsis_probe import DRIVE, worker_path
from windows_pending_moves import SETUP, TASK

FOLDER = "Program Files/Common Files/NsProbe"
# System tasks may only start programs in a few folders.
STEPS = {
    "setup": ("Windows/System32/nsprobe.exe", "/S /D=C:\\" + FOLDER.replace("/", "\\"), "nsprobe.exe"),
    "remove": (FOLDER + "/remove.exe", "/S", "Un.exe"),
}


def run_step(guest, name):
    last = STEPS[name][2].encode()
    guest.command(f"wxe schtasks /create /tn {name} /xml 'C:\\{name}.xml'", expected_status=0)
    offset = guest.log.stat().st_size
    guest.command(f"wxe schtasks /run /tn {name}", expected_status=0)
    guest.offset = offset
    started = guest.wait(rb"wxe spawn: '[^']*/" + re.escape(last) + rb"' -> T\d+ ", 60)
    tid = re.search(re.escape(last) + rb"' -> T(\d+) ", started)[1]
    guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0 ", 60)


def main():
    cli = parser()
    cli.add_argument("setup", type=Path)
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--wxe", type=Path, help="a wxe program to test instead of the one of the image")
    args = cli.parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    files = [(args.setup.resolve(strict=True), DRIVE + STEPS["setup"][0])]
    for name, (program, options, _) in STEPS.items():
        task = out / f"{name}.xml"
        text = TASK.replace(r"C:\Windows\System32\pend{bits}.exe", "C:\\" + program.replace("/", "\\"))
        task.write_text(text.replace("{phase}", escape(options)))
        files.append((task, DRIVE + task.name))
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    disk = out / "run.qcow2"
    overlay(args.base.resolve(strict=True), disk, files)
    args.persistent_overlay = True

    worker = None
    for start in (1, 2):
        with boot(args, disk, fresh=start == 1, online=False) as guest:
            guest.offset = 0
            guest.wait(rb"wxe: offline runtime ready", 120)
            if start == 1:
                # The probe notes its times there. Only root can make files in C:.
                times = f"{DRIVE}ns-times.txt"
                guest.command(f"touch {times}", expected_status=0)
                guest.command(f"chown {SETUP}:{SETUP} {times}", expected_status=0)
                run_step(guest, "setup")
                guest.command(f"test -f '{DRIVE}{FOLDER}/sample.txt'", expected_status=0)
                run_step(guest, "remove")
            guest.command("sync")
        log = out / f"boot{start}.log"
        (out / "verify.log").rename(log)
        worker = worker or worker_path(log.read_bytes())
        kinds = entry_types(disk, [DRIVE + FOLDER, worker])
        print("Start", start, "program:", kinds[DRIVE + FOLDER], "- copy of the uninstaller:", kinds[worker], flush=True)
        check(kinds[DRIVE + FOLDER] is None, "the program is still there after its removal")
        if start == 1:
            check(kinds[worker] == "file", "nothing was left for the next start to delete")
    check(kinds[worker] is None, "the next start did not delete the copy of the uninstaller")
    print("PASS rest of an NSIS removal")


if __name__ == "__main__":
    main()
