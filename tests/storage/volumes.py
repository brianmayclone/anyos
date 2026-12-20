#!/usr/bin/env python3
"""Exercise anyOS disk editing in a disposable two-drive KVM guest."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def exercise(args, folder):
    disk = folder / "secondary.img"
    with disk.open("xb") as f:
        f.truncate(128 * 1024 * 1024)
    if args.gpt:
        subprocess.run(["sfdisk", "--no-reread", "--no-tell-kernel", disk],
                       input=b"label: gpt\n", check=True)
    drive = f"if=none,id=data,format=raw,file={disk}"
    with desktop(args, extra_drives=[drive], extra_devices=[
            "ide-hd,drive=data,bus=ahci0.1"]) as (guest, mouse):

        def check(command, marker=b"VOLUME OK", fails=False):
            print(command, flush=True)
            guest.enter(command)
            # Catch both zero and nonzero exits of the terminal child.
            out = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 45)
            if marker not in out or (b"code=0 " in out[-24:]) == fails:
                raise AssertionError(out[-1500:])
            time.sleep(.5)
            return out

        check("fdisk -l", b"sdb  128 MiB")
        check("fdisk create sdb 1m 64m", b"VOLUME PLAN")
        check("fdisk create sdb 1m 64m --apply")
        check("fdisk create sdb 32m 40m --apply", b"VOLUME ERROR", True)
        check("fdisk format sdb1 exfat --apply")
        check("fdisk resize sdb1 32m --apply")
        check("fdisk resize sdb1 78m --apply")
        check("fdisk mount sdb1 --apply")
        check("fdisk resize sdb1 16m --apply", b"VOLUME ERROR Unmount", True)
        check("fdisk unmount sdb1 --apply")
        check("fdisk create sdb 80m 40m --apply")
        check("fdisk format sdb2 corefs --apply")
        check("fdisk resize sdb2 32m --apply")
        check("fdisk resize sdb2 44m --apply")
        check("fdisk mount sdb2 --apply")
        check("fdisk unmount sdb2 --apply")
        check("fdisk resize sdb1 81m --apply", b"VOLUME ERROR", True)
        listing = check("fdisk -l", b"CoreFS")
        number = re.search(rb"sdb2\s+163840\s+90112[^\n]*CoreFS[^\n]*#(\d+)", listing)
        assert number, listing
        corefs = f"corefs-resize --device {int(number[1])}"
        check(corefs + " --capacity 44m --new-size 46m", b"Invalid capacity", True)
        check(corefs + " --capacity 44m --new-size 36m", b"volume resize")
        check(corefs + " --capacity 36m --new-size 44m", b"volume resize")
        guest.screenshot("cli")
        if args.gui:
            guest.key("alt-r")
            guest.wait(rb"580x64|spawn: '/System/Runner.app'")
            time.sleep(.7)
            guest.enter("disk utility")
            out = guest.wait(rb"first_present tid=\d+ win=\d+ size=(?:380x290|808x548)")
            if b"380x290" in out:
                time.sleep(.8)
                mouse.drag(581, 526)
                guest.wait(rb"first_present tid=\d+ win=\d+ size=808x548")
            guest.screenshot("manager")
            mouse.drag(679, 571)
            guest.wait(rb"first_present tid=\d+ win=\d+ size=456x272", 8)
            guest.screenshot("resize")
            for key in ["ctrl-a", "4", "0"]:
                guest.key(key)
            mouse.drag(659, 506)
            guest.wait(rb"VOLUME PLAN Resize sdb1 from 78 MiB to 40 MiB", 8)
            guest.screenshot("preview")
            mouse.drag(841, 645)
            guest.wait(rb"VOLUME OK Resize sdb1 from 78 MiB to 40 MiB", 8)
            guest.screenshot("resized")

    subprocess.run(["sfdisk", "--verify", disk], check=True)
    table = json.loads(subprocess.check_output(["sfdisk", "--json", disk]))["partitiontable"]
    assert table["label"] == ("gpt" if args.gpt else "dos")
    first, second = table["partitions"]
    assert first["start"] == 2048 and first["size"] == (40 if args.gui else 78) * 2048
    assert second["start"] == 80 * 2048 and second["size"] == 44 * 2048
    part = folder / "resized.img"
    with disk.open("rb") as f:
        f.seek(first["start"] * 512)
        part.write_bytes(f.read(first["size"] * 512))
        for index in [1, 44 * 128, 44 * 256 - 1]:
            f.seek(second["start"] * 512 + index * 4096)
            assert f.read(8) == b"COREFSDF"
    subprocess.run(["fsck.exfat", "-n", part], check=True)
    print("PASS: verified partition table, exFAT and CoreFS superblock positions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/volumes/editor")
    parser.add_argument("--gpt", action="store_true", help="Start with a blank GPT")
    parser.add_argument("--gui", action="store_true", help="Confirm another resize in Disk Utility")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        exercise(args, Path(tmp))
