"""Win64 pointer capture across Alt+Tab, with and without release on blur.

Build with bash tests/compat/build-pe-pointer-lock.sh build/focus.exe --focus
Run with python3 tests/compat/windows_pointer_focus.py --nvme --output build/focus
"""
import time
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check, guest_diagnostics


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--probe", type=Path, default=Path("build/focus.exe"))
    cli.add_argument("--wxe", type=Path)
    args = cli.parse_args()
    if args.image or args.kernel:
        cli.error("use a published --base and optionally --wxe")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    disk = args.output / "vm.qcow2"
    files = [(args.probe.resolve(strict=True), "/System/var/wxe/drive_c/focus.exe")]
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    overlay(args.base.resolve(strict=True), disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=False, cpus=2, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def expect(marker, timeout=12):
            data = guest.wait(marker + rb"|wxe run: process \d+ exited with \d+", timeout)
            check(b"exited with" not in data[-40:], str(data[-160:]))

        guest.command("wxe setup", timeout=120)
        mouse((420, 330))
        guest.enter("wxe run c:/focus.exe")
        expect(rb"POINTER_LOCK armed", 40)
        guest.send("mouse_set 2")
        time.sleep(3)  # PS/2 input is ignored just after absolute input.
        for away, back in [(b"away", b"back"), (b"released", b"free")]:
            guest.key("alt-tab")
            expect(b"LOCK " + away)
            guest.screenshot(away.decode())
            guest.send("mouse_move -60 0")
            time.sleep(.5)
            guest.key("alt-tab")
            expect(b"LOCK " + back)
            guest.screenshot(back.decode())
            if back == b"back":
                for _ in range(24):
                    guest.send("mouse_move 100 0")
                    time.sleep(.055)
                expect(rb"POINTER_LOCK returned raw 2400 legacy 2400 ", 24)
                expect(rb"POINTER_LOCK switch")
            else:
                for _ in range(3):
                    guest.send("mouse_move 40 0")
                    time.sleep(.1)
        expect(rb"LOCK second\r?\n")
        guest.screenshot("second")
        for _ in range(2):
            guest.send("mouse_move -40 0")
            time.sleep(.12)
        expect(rb"LOCK second released")
        guest.key("alt-tab")
        expect(rb"LOCK original")
        guest.screenshot("original")
        for _ in range(2):
            guest.send("mouse_move 40 0")
            time.sleep(.12)
        expect(rb"POINTER_LOCK OK")
        result = guest.wait(rb"wxe run: process \d+ exited with \d+", 15)
        check(result.endswith(b" exited with 0"), str(result[-120:]))
    check(not guest_diagnostics(guest.log.read_bytes()), "guest diagnostics failed")


if __name__ == "__main__":
    main()
