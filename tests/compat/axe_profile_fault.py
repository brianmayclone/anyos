#!/usr/bin/env python3
"""Check concurrent access, interrupted sessions and failed saves on disposable AXE media.

Requires a clean raw UEFI image, FATtools and the official 2FAS 6.1.0 APK.
Uses only a newly created empty test profile. The guest runs offline.
"""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

os.environ.update(ANYOS_VM_PREVIEW="1", ANYOS_VM_PREVIEW_LABEL="AXE/Aegis")
from linux_gui import boot, parser
from overlay_files import inject
from qmp_mouse import pointer
from run import check

APK_SHA256 = "a2fcf26b4995e3add78b5508d3d434ebffff1e839ad0edee27a4d269f0ca1739"


def exercise(guest, socket):
    def launch(restore=True):
        guest.enter("axe open com.twofasapp")
        logs = guest.wait(rb"AXE_WINDOW_SENT|axe: .*failed|AXE activity exited|axe: .*unavailable", 90)
        check(b"AXE_WINDOW_SENT" in logs and b"AXE_PACKAGE_VERIFIED" in logs, "launch failed")
        check((b"AXE_PROFILE_AUTHENTICATED" in logs) == restore, "unexpected profile state")
        time.sleep(2)
        return logs

    def close():
        with pointer(guest, socket) as mouse:
            mouse((346, 40), "left-down", "left-up")

    launch(restore=False)
    close()
    guest.wait(rb"AXE_PROFILE_SAVED", 25)
    guest.wait(guest.done, 10)
    time.sleep(2)
    logs = launch()
    child = re.search(rb"spawn: '/System/axe/system/bin/linker64' -> T(\d+) ", logs)
    check(child is not None, "missing Android runtime process")
    first = guest.done
    guest.open_terminal()
    duplicate = guest.command("axe open com.twofasapp", 45, expected_status=1)
    check(b"2FAS already running" in duplicate, "second writer admitted")
    guest.screenshot("busy")

    # Terminate only this test's Android child, leaving its desktop host alive.
    guest.enter("kill " + child[1].decode())
    guest.wait(rb"2FAS stopped before saving|2FAS did not close normally", 45)
    guest.wait(first.replace(b"code=0 ", b"code=1 "), 10)
    time.sleep(1)
    guest.screenshot("interrupted")
    launch()
    guest.screenshot("restored")
    close()
    guest.wait(rb"AXE_PROFILE_SAVED", 25)
    guest.wait(guest.done, 10)
    time.sleep(2)
    # The window manager may focus either of the two previous terminals.
    guest.open_terminal()

    # Refuse to replace a directory at the temporary file path. Spell out
    # shifted letters for the stock desktop's German keyboard layout.
    keys = {"y": "z", "z": "y", " ": "spc", "/": "shift-7", ".": "dot"}
    for ch in "mkdir /System/axe/store/AXEStore2.dat.part":
        guest.key("shift-" + ch.lower() if ch.isupper() else keys.get(ch, ch))
        time.sleep(.075)
    guest.key("ret")
    logs = guest.wait(guest.done, 15)
    check(b"cannot create directory" not in logs, "could not block staging file")
    time.sleep(2)
    launch()
    close()
    guest.wait(rb"axe: Unsafe staging path", 25)
    guest.wait(rb"axe: 2FAS save failed", 10)
    guest.wait(guest.done.replace(b"code=0 ", b"code=1 "), 10)
    time.sleep(1)
    guest.screenshot("failed-save")
    guest.open_terminal()
    launch()
    print("PASS 2FAS rejects concurrent writers and recovers after interruption and failed save")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--apk", type=Path, required=True)
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    with args.apk.open("rb") as stream:
        check(hashlib.file_digest(stream, "sha256").hexdigest() == APK_SHA256, "unexpected APK")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        image = args.image.resolve(strict=True)
        disk = Path(work) / "fault.qcow2"
        socket = str(Path(work) / "qmp")
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw",
                        "-b", image, disk], check=True)
        inject(image, disk, [(args.apk, "/System/axe/store/AXEStore2.apk")])
        with boot(args, disk, fresh=True, qmp=socket) as guest:
            exercise(guest, socket)
