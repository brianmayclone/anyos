"""Keys and mouse that a program takes as WM_INPUT alone (RIDEV_NOLEGACY), PE32 and PE32+.

Build with bash tests/compat/build-pe-raw-only.sh build/only32.exe build/only64.exe
Run with python3 tests/compat/windows_raw_only.py --output build/raw-only
"""
import re
import time
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check

ENDED = rb"wxe run: process \d+ exited with (\d+)"


def probe(guest, mouse, name):
    """The exit status of one program, 0 or the line that failed."""
    def keys():
        time.sleep(1)  # The window gets the keyboard.
        guest.send("sendkey a 300")
        time.sleep(.6)
        guest.send("sendkey alt 100")

    def move():
        mouse((430, 340))
        mouse((440, 350), "left-down", "left-up")

    mouse((420, 330))  # Over the window that is about to open.
    guest.enter(f"wxe run c:/{name}")
    for marker, act in ((b"keys", keys), (b"mouse", move), (b"both", lambda: guest.send("sendkey b 100"))):
        ended = re.search(ENDED, guest.wait(b"RAW_ONLY " + marker + b"|" + ENDED, 45))
        if ended:
            return int(ended[1])
        act()
    return int(re.search(ENDED, guest.wait(ENDED, 45))[1])


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--probes", type=Path, nargs="+", default=(Path("build/only32.exe"), Path("build/only64.exe")))
    cli.add_argument("--wxe", type=Path)
    args = cli.parse_args()
    if args.image or args.kernel:
        cli.error("use a published --base and optionally --wxe")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    disk = args.output / "vm.qcow2"
    files = [(p.resolve(strict=True), f"/System/var/wxe/drive_c/{p.name}") for p in args.probes]
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    overlay(args.base.resolve(strict=True), disk, files)
    qmp = str(args.output / "qmp")
    failed = []
    with boot(args, disk, fresh=True, online=False, cpus=4, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.command("wxe setup", timeout=120)
        for path in args.probes:
            status = probe(guest, mouse, path.name)
            print(path.name, "ok" if not status else f"failed in line {status}", flush=True)
            if status:
                failed.append(path.name)
    check(not failed, f"failed: {', '.join(failed)}")


if __name__ == "__main__":
    main()
