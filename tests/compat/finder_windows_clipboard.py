"""Finder ↔ WXE file lists on a disposable 1024x768 guest.

Use --probes with the output of build-clipboard-data.sh. The Windows
clients exchange CF_HDROP paths. Finder performs the actual copies.
"""
from pathlib import Path
import re
import tempfile
import time

from common_base import DISK, ROOT, overlay
import guest_files
from linux_gui import boot, parser
from qmp_mouse import pointer
from retention import record
from run import check
from verify_file_drop import verify


SOURCE = "/System/var/wxe/drive_c/clip2522"
FILES = {"grün.txt": "Grüße Ω".encode(), "one file.txt": b"one file\n"}
FOLDERS = {32: "paste32", 64: "paste64"}


def windows(guest, bits, mode):
    out = guest.command(f"wxe run /system/bin/clip{bits}.exe {mode}", expected_status=0)
    launches = list(re.finditer(rb"wxe spawn: '([^']+)' -> T(\d+) \(([^,]+),", out))
    results = list(re.finditer(rb"wxe run: process (\d+) exited with (-?\d+)", out))
    label = f"clip{bits}.exe {mode}"
    check(len(launches) == len(results) == 1, f"expected one launch and result for {label}")
    launch, result = launches[0], results[0]
    path, tid, abi = launch.groups()
    check(path == f"/system/bin/clip{bits}.exe".encode() and abi == {32: b"pe32", 64: b"pe32+"}[bits],
          f"unexpected Windows executable or architecture for {label}")
    check(launch.end() <= result.start() and result.groups() == (tid, b"0"),
          f"missing or incorrect Windows result for {label} T{tid.decode()}")
    print(f"PASS {label} T{tid.decode()} {abi.decode()}")


def exercise(guest, mouse, source):
    guest.open_terminal()
    guest.command("wxe setup", expected_status=0)
    guest.command("clipnative ptext", expected_status=0)
    guest.enter("/applications/finder.app/finder " + source)
    time.sleep(4)
    mouse((328, 221), "left-down", "left-up")
    time.sleep(.5)
    guest.key("ctrl-a")
    time.sleep(.5)
    guest.screenshot("selection")
    guest.key("ctrl-c")
    time.sleep(1)
    mouse((84, 120), "left-down", "left-up")
    guest.wait(guest.done, 20)
    time.sleep(2)
    for bits in FOLDERS:
        windows(guest, bits, "gfinder")
    for bits, folder in FOLDERS.items():
        guest.command(f"mkdir {folder}", expected_status=0)
        guest.command("clipnative ptext", expected_status=0)
        windows(guest, bits, "pfiles")
        guest.command("clipnative gfiles", expected_status=0)
        guest.enter("/applications/finder.app/finder /users/brian/" + folder)
        time.sleep(4)
        guest.screenshot(f"empty{bits}")
        mouse((407, 302), "left-down", "left-up")
        time.sleep(.5)
        guest.key("ctrl-v")
        time.sleep(3)
        guest.screenshot(f"pasted{bits}")
        mouse((84, 120), "left-down", "left-up")
        guest.wait(guest.done, 20)
        time.sleep(2)
    guest.command("sync", expected_status=0)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--probes", type=Path, required=True)
    cli.add_argument("--finder", type=Path)
    cli.add_argument("--lowercase-drive", action="store_true", help="open /system instead of /System in Finder")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    args.adjust_qemu = lambda cmd: cmd + ["-device", "usb-ehci", "-device", "usb-tablet"]
    base = args.base.resolve(strict=True)
    disk = args.output / "files.qcow2"
    files = [(args.probes / name, f"/System/bin/{name}")
             for name in ("clipnative", "clip32.exe", "clip64.exe")]
    if args.finder:
        files.append((args.finder, "/Applications/Finder.app/Finder"))
    for name, data in FILES.items():
        local = args.output / name
        local.write_bytes(data)
        local.chmod(0o644)
        files.append((local, f"{SOURCE}/{name}"))
    overlay(base, disk, files)
    record(disk, base / DISK, disposable=True)
    stored = guest_files.read(disk, [path for _, path in files])
    for local, path in files:
        check(stored[path] == local.read_bytes(), f"wrong input at {path}")
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, qmp=qmp, fresh=True, standard_user=True, cpus=3) as guest, pointer(guest, qmp) as mouse:
            exercise(guest, mouse, SOURCE.lower() if args.lowercase_drive else SOURCE)
    for folder in FOLDERS.values():
        target = "/Users/brian/" + folder
        verify(disk, FILES, SOURCE, target, list(FILES))
        paths = [f"{target}/{name}" for name in FILES]
        info = guest_files.metadata(disk, paths)
        for path in paths:
            check(info[path][1:] == (1000, 1000, 0xf11), f"wrong ownership or mode at {path}")
    print("PASS Finder and both Windows clipboard widths")


if __name__ == "__main__":
    main()
