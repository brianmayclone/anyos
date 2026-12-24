#!/usr/bin/env python3
"""Offline local APK test. Supply the signed F-Droid Aegis 3.4.3 APK.

Use --build build/common-base/clean with a published AXE-enabled desktop
and an unconfigured user. English, 1024x768. No account data required.
"""
import hashlib
import os
from pathlib import Path
import tempfile
import time

os.environ.update(ANYOS_VM_PREVIEW="1", ANYOS_VM_PREVIEW_LABEL="AXE/Aegis")
from common_base import overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, socket):
    guest.open_terminal()
    guest.enter("/applications/finder.app/finder /check")
    guest.wait(rb"first_present tid=.*size=884x552", 45)
    time.sleep(2)
    with pointer(guest, socket) as mouse:
        def click(x, y, count=1):
            mouse((x, y), *(["left-down", "left-up"] * count), (804, 410))
            time.sleep(.8)

        click(383, 256, 2)
        guest.wait(rb"AXE_LOCAL_STOP The signature of this package", 30)
        time.sleep(.6)
        guest.screenshot("bad")
        click(660, 538)
        click(383, 224, 2)
        guest.wait(rb"AXE_LOCAL_CONFIRM", 30)
        time.sleep(.6)
        guest.screenshot("confirm")
        click(535, 538)
        guest.wait(rb"AXE_LOCAL_CANCEL", 15)
        log = guest.log.read_bytes()
        check(b"AXE_LOCAL_SAVED" not in log and b"AXEStore.apk.part" not in log
              and b"AXE_FINDER_PUBLISHED" not in log, "installation before consent")
        click(383, 224, 2)
        guest.wait(rb"AXE_LOCAL_CONFIRM", 30)
        time.sleep(.6)
        click(660, 538)
        guest.wait(rb"AXE_FINDER_PUBLISHED com\.beemdevelopment\.aegis", 30)
        guest.wait(rb"AXE_LOCAL_SAVED", 15)
        time.sleep(.6)
        guest.screenshot("installed")
        click(660, 538)
        guest.wait(rb"AXE_ACTIVITY com\.beemdevelopment\.aegis[^\n]*[\s\S]*AXE_IDLE", 90)
        time.sleep(1)
        guest.screenshot("open")
        print("PASS local signed APK installation, cancellation, tamper rejection and first frame")


def main():
    cli = parser()
    cli.add_argument("--apk", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = Path(tmp) / "test.qcow2"
        bad = Path(tmp) / "Modified.apk"
        data = bytearray(args.apk.read_bytes())
        check(hashlib.sha256(data).hexdigest() ==
              "0eecec45de0da3ff1358004b51e2960d9178551643a6ed44f6496ea9ec999c19",
              "expected pinned F-Droid Aegis APK")
        data[120] ^= 1
        bad.write_bytes(data)
        overlay(args.build, disk, [(args.apk.resolve(), "/check/Aegis App.APK"),
                                   (bad, "/check/Modified.apk")])
        socket = str(args.output / "q")
        with boot(args, disk, fresh=True, qmp=socket, cpus=2, online=False,
                  standard_user=True) as guest:
            exercise(guest, socket)


if __name__ == "__main__":
    main()
