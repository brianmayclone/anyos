#!/usr/bin/env python3
"""Check AXE update recovery with tiny synthetic system files on private overlays.

Run with --base COMMON_BASE --programs DIR (built axe, lxe and lxed)
--nvme --output NEW_DIRECTORY. The dummy launcher is only read, never run.
"""
import hashlib
import re
from pathlib import Path
import subprocess
import sys
import tempfile

from common_base import overlay
from linux_gui import boot, check, parser

ROOT = Path(__file__).resolve().parents[2]
OPT = "/System/var/lxe/rootfs/opt"
PACKED = "/System/share/axe"
BEFORE = "previous-runtime"
AFTER = "updated-runtime"
SAVED = "unchanged-user-file"
CASES = ("checksum", "overlong", "directory", "tight", "incomplete", "staged", "space", "damaged")


def fixture(work, case):
    tree = work / "tree"
    tree.mkdir()
    (tree / "enter").write_text(AFTER + "\n")
    packed = work / "packed"
    subprocess.run([sys.executable, str(ROOT / "scripts/pack_android.py"),
                    str(tree), str(packed), "--jobs", "1"], check=True)
    manifest = packed / "android.list"
    head, body = manifest.read_text().split("\n", 1)
    if case in ("space", "tight"):
        # On the 16 GiB LXE base, 15 GiB exceeds free space but fits on an empty disk.
        fields = body.split()
        fields[3] = "3000000" if case == "space" else "480000"
        body = " ".join(fields) + "\n"
        head = head.split()[0] + " " + hashlib.sha256(body.encode()).hexdigest()
        manifest.write_text(head + "\n" + body)
    if case in ("damaged", "staged"):
        # A complete staging directory must be usable without decompressing again.
        (packed / body.split()[-1]).write_bytes(b"short")
    if case == "overlong":
        with (packed / body.split()[-1]).open("ab") as archive:
            archive.write(bytes(256 * 1024))
    if case == "checksum":
        archive = packed / body.split()[-1]
        data = bytearray(archive.read_bytes())
        data[-1] ^= 1
        archive.write_bytes(data)
    saved = work / "saved"
    saved.write_text(SAVED + "\n")
    previous = work / "previous"
    previous.write_text(BEFORE + "\n")
    files = [(packed, PACKED), (saved, "/Users/Shared/axe-saved")]
    home = OPT + ("/axe.old" if case == "staged" else "/axe")
    if case == "damaged":
        # The base already has a launcher. Replace it with an empty file
        # on the overlay and keep an independent marker in the same tree.
        empty = work / "empty"
        empty.touch()
        files.extend([(empty, home + "/enter"), (previous, home + "/saved")])
    else:
        files.append((previous, home + "/enter"))
    if case in ("incomplete", "staged", "directory", "damaged"):
        marker = work / "version"
        marker.write_text(head + "\n")
        folder = home if case == "damaged" else OPT + "/axe.new"
        files.append((marker, folder + "/version"))
        if case == "directory":
            files.append((previous, OPT + "/axe.new/enter/child"))
        if case == "staged":
            files.append((tree / "enter", OPT + "/axe.new/enter"))
    return files, head


def exercise(args, folder, case):
    args.output = folder / case
    args.output.mkdir()
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        files, head = fixture(work, case)
        for app in ("axe", "lxed", "lxe"):
            files.append((args.programs / app, "/System/bin/" + app))
        disk = work / "guest.qcow2"
        overlay(args.base, disk, files)
        with boot(args, disk, fresh=True) as guest:
            def expect(path, text):
                result = guest.command("cat " + path)
                check(text.encode() in result, f"{case}: missing marker in {path}")

            expect("/Users/Shared/axe-saved", SAVED)
            if case in ("space", "tight"):
                expect(OPT + "/axe.state", "room ")
                expect(OPT + "/axe/enter", BEFORE)
            elif case in ("checksum", "overlong"):
                expect(OPT + "/axe.state", "failed 0")
                expect(OPT + "/axe/enter", BEFORE)
                log = guest.log.read_bytes()
                check(log.count(b"AXE_UNPACK_RETRY ") == 1, "expected exactly one reread")
                if case == "checksum":
                    check(log.count(b"AXE_SAME_BUFFER ") == 2, "missing same-buffer checks")
                else:
                    sizes = re.findall(rb"AXE_UNPACK_DAMAGED [^\r\n]+expected=(\d+) received=(\d+)", log)
                    check(len(sizes) == 2 and all(int(n) == int(want) + 1 for want, n in sizes),
                          "both reads must stop at the first extra byte")
                    check(b"AXE_SAME_BUFFER " not in log, "hashed an overlong part")
                check(re.search(rb"AXE_UNPACK_RECHECK [^\r\n]+first_difference=None verified=false", log),
                      "identical corrupt reads must be rejected")
            elif case == "damaged":
                expect(OPT + "/axe.state", "failed 0")
                expect(OPT + "/axe/saved", BEFORE)
                expect("/Users/Shared/axe-saved", SAVED)
                # The matching version must not let an app skip preparation
                # while a damaged archive prevents repair of HOME/enter.
                guest.enter("axe window org.example.probe")
                first = guest.wait(rb"AXE_FAILED Android apps could not be prepared", 30)
                spawn = rb"\[(\d+)\] spawn: '/System/bin/axe' ->"
                starts = re.findall(spawn, first)
                check(len(starts) >= 2 and b"AXE_UNPACK failed 0" in first, "first unpack did not fail")
                # Retry while lxed is still delaying the next attempt. The
                # same damaged archive must fail again before the app reports
                # failure, even though the previous error was identical.
                guest.wait(rb"AXE_STOPPED org\.example\.probe", 10)
                guest.key("esc")
                guest.wait(guest.done.replace(b"code=0 ", b"code=1 "), 15)
                guest.enter("axe window org.example.probe")
                result = guest.wait(rb"AXE_FAILED Android apps could not be prepared", 45)
                retry = re.findall(spawn, result)
                check(bool(retry), "missing second app start")
                delta = int(retry[0]) - int(starts[-1])
                # Leave time for the app to check the error after two seconds.
                print(f"Retry after {delta} ms", flush=True)
                check(0 < delta < 12_000, "retry outside the service delay")
                check(len(retry) >= 2 and b"AXE_UNPACK failed 0" in result, "app reused the previous unpack error")
            else:
                expect(OPT + "/axe/enter", AFTER)
                expect(OPT + "/axe/version", head)
                guest.command("axe unpack")
                expect(OPT + "/axe/enter", AFTER)
            if case not in ("damaged", "checksum"):
                expect("/Users/Shared/axe-saved", SAVED)
        print("PASS", case, flush=True)


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--base", required=True, type=Path)
    cli.add_argument("--programs", required=True, type=Path)
    cli.add_argument("--case", choices=CASES, action="append")
    args = cli.parse_args()
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    for case in args.case or CASES:
        exercise(args, folder, case)


if __name__ == "__main__":
    main()
