#!/usr/bin/env python3
"""Check WXE scheduled actions and per-user CONFD persistence on a disposable disk."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from linux_gui import boot
from run import check, stage_image


def stage(root, disk, build):
    shutil.copytree(build / "sysroot", root, symlinks=True)
    fixture = root / "System/var/wxe/drive_c/Users/Default/schedule.xml"
    fixture.parent.mkdir(exist_ok=True, parents=True)
    check(fixture.resolve() == fixture, "unexpected link in XML fixture")
    xml = r"""<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
    <Principals><Principal><UserId>S-1-5-18</UserId></Principal></Principals>
    <Triggers><CalendarTrigger><StartBoundary>2010-12-16T03:00:00</StartBoundary>
    <Repetition><Interval>PT1M</Interval><Duration>P1D</Duration></Repetition>
    <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger></Triggers><Actions><Exec>
    <Command>C:\Windows\System32\schtasks.exe</Command>
    <Arguments>/change /tn Second /disable</Arguments></Exec></Actions></Task>"""
    fixture.write_bytes(b"\xff\xfe" + xml.encode("utf-16le"))
    for filename, variant in [
        ("other.xml", xml.replace("S-1-5-18", "SomeUser")),
        ("unsafe.xml", xml.replace(r"Windows\System32", r"Users\Default")),
        ("unknown.xml", xml.replace("CalendarTrigger", "UnknownTrigger")),
        ("date.xml", xml.replace("2010-12-16", "2025-02-29")),
    ]:
        path = fixture.with_name(filename)
        check(path.resolve() == path, "unexpected link in XML fixture")
        path.write_text(variant, encoding="utf-8")
    target = root / "System/bin/tasks.exe"
    check(target.resolve() == target, "unexpected link in test image")
    subprocess.run(["bash", Path(__file__).with_name("build-pe-tasks.sh"), target], check=True)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
                    "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", disk, "--image-size", "2048", "--sysroot", root], check=True)


def probe(guest, phase):
    output = guest.command(f"wxe run /system/bin/tasks.exe {phase}", timeout=95)
    result = re.search(rb"wxe run: process \d+ exited with (\d+)", output)
    check(result and int(result[1]) == 0, f"task phase {phase} failed, see {guest.log}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--standard-user", action="store_true")
    args = parser.parse_args()
    args.output = args.output.resolve()
    check(not args.output.is_relative_to((args.build / "sysroot").resolve()),
          "keep the diagnostic outside the sysroot")
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        disk = stage_image(Path(work), stage, args.build.resolve())
        scratch = disk.with_name("scratch.img")
        with scratch.open("xb") as file:
            file.truncate(64 << 20)
        with boot(args, disk, fresh=True, online=False, scratch_partition=scratch,
                  standard_user=args.standard_user) as guest:
            if args.standard_user:
                guest.open_terminal()
            guest.command("wxe setup")
            probe(guest, 1)
            probe(guest, 5 if args.standard_user else 4)
            time.sleep(20)  # allow a scheduler poll to change the marker
            probe(guest, 2)
            if not args.standard_user:
                probe(guest, 7)
            guest.command("sync")
        (args.output / "verify.log").rename(args.output / "first.log")
        with boot(args, disk, fresh=False, online=False, scratch_partition=scratch,
                  standard_user=args.standard_user) as guest:
            if args.standard_user:
                guest.open_terminal()
            if not args.standard_user:
                probe(guest, 6)
            probe(guest, 3)
    print("PASS WXE task registration, execution, cold restart and deletion")


if __name__ == "__main__":
    main()
