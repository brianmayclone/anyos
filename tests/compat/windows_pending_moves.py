#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check MOVEFILE_DELAY_UNTIL_REBOOT across a restart of an offline guest.

The probes run as system tasks, so with the account of approved installations.
"""
from pathlib import Path
import re
import subprocess

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot, parser
from run import check

DRIVE = "/System/var/wxe/drive_c"
DATA = f"{DRIVE}/ProgramData"
SETUP = 900  # kernel/src/task/users/windows_setup.rs
TASK = r"""<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<Principals><Principal><UserId>S-1-5-18</UserId></Principal></Principals>
<Triggers><CalendarTrigger><StartBoundary>2010-12-16T03:00:00</StartBoundary>
<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger></Triggers>
<Actions><Exec><Command>C:\Windows\System32\pend{bits}.exe</Command>
<Arguments>{phase}</Arguments></Exec></Actions></Task>"""


def prepare(guest, bits):
    """A folder of the installation, with a link and files that must not be moved."""
    folder, other = f"{DATA}/Pending{bits}", f"{DATA}/Other{bits}"
    for command in (f"mkdir {folder}", f"mkdir {other}", f"cp /System/bin/pend{bits}.exe {other}/safe.txt",
                    f"cp /System/bin/pend{bits}.exe {folder}/foreign.txt",
                    f"ln -s {other} {folder}/link",
                    f"chown {SETUP}:{SETUP} {folder}", f"chown {SETUP}:{SETUP} {other}",
                    # As CreateDirectoryW of an installation closes its folders
                    f"chmod 0xF11 {folder}",
                    f"chown {SETUP}:{SETUP} {other}/safe.txt", f"chown 1000:1000 {folder}/foreign.txt",
                    # An installation owns it, but everybody could have changed it.
                    f"cp /System/bin/pend{bits}.exe {folder}/open.txt",
                    f"chown {SETUP}:{SETUP} {folder}/open.txt", f"chmod 666 {folder}/open.txt"):
        guest.command(command, expected_status=0)


def probe(guest, bits, phase):
    name = f"pend{bits}-{phase}"
    guest.command(f"wxe schtasks /create /tn {name} /xml 'C:\\{name}.xml'", expected_status=0)
    offset = guest.log.stat().st_size
    guest.command(f"wxe schtasks /run /tn {name}", expected_status=0)
    guest.offset = offset
    started = guest.wait(rb"wxe spawn: '[^']*/pend\d\d\.exe' -> T\d+ ", 30)
    tid = re.search(rb"/pend\d\d\.exe' -> T(\d+) ", started)[1]
    guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0 ", 30)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--wxe", type=Path, help="a wxe program to test instead of the one of the image")
    args = cli.parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    probes = {bits: out / f"pend{bits}.exe" for bits in (64, 32)}
    subprocess.run(["bash", Path(__file__).with_name("build-pe-pending-moves.sh"), *probes.values()], check=True)
    files = []
    for bits, path in probes.items():
        files += [(path, f"{DRIVE}/Windows/System32/{path.name}"), (path, f"/System/bin/{path.name}")]
        for phase in (1, 2):
            task = out / f"pend{bits}-{phase}.xml"
            task.write_text(TASK.format(bits=bits, phase=phase))
            files.append((task, f"{DRIVE}/{task.name}"))
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    disk = out / "run.qcow2"
    overlay(args.base.resolve(strict=True), disk, files)
    args.persistent_overlay = True
    results = {}
    for phase in (1, 2):
        with boot(args, disk, fresh=phase == 1, online=False) as guest:
            guest.offset = 0
            guest.wait(rb"wxe: offline runtime ready", 120)
            for bits in probes:
                if phase == 1:
                    prepare(guest, bits)
                probe(guest, bits, phase)
            guest.command("sync")
        (out / "verify.log").rename(out / f"boot{phase}.log")
        names = {bits: f"{DATA}/Pending{bits}/result{phase}.txt" for bits in probes}
        texts = read(disk, list(names.values()))
        results[phase] = {bits: texts.get(name, b"none").decode().strip() for bits, name in names.items()}
        print("Start", phase, "failed line by width, 0000 is good:", results[phase], flush=True)
        if any(text != "0000" for text in results[phase].values()):
            break
    kinds = entry_types(disk, [f"{DATA}/Other{bits}/safe.txt" for bits in probes])
    check(all(kinds.values()), f"a file behind a link was deleted: {kinds}")
    check(all(text == "0000" for phase in results.values() for text in phase.values()) and len(results) == 2,
          f"see tests/compat/windows_pending_moves.c: {results}")
    moves = (out / "boot2.log").read_bytes().count(b"/services.exe' -> T")
    print("PASS delayed moves,", moves, "starts of services.exe in the second boot")


if __name__ == "__main__":
    main()
