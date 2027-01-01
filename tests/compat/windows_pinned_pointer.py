"""Raw mouse motion for a hidden pointer that its clip holds in place, PE32 and PE32+.

Build with bash tests/compat/build-pe-pinned-pointer.sh build/pin32.exe build/pin64.exe
Run with python3 tests/compat/windows_pinned_pointer.py --output build/pinned
"""
import re
import time
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def sweep(guest, mouse, name):
    """The exit status and the last line of one program."""
    ended = rb"wxe run: process \d+ exited with (\d+)"

    def phase(marker):
        data = guest.wait(b"PINNED " + marker + b"|" + ended, 40)
        return not re.search(ended, data)

    mouse((420, 330))  # Over the window that is about to open.
    guest.enter(f"wxe run c:/{name}")
    check(phase(b"ready"), f"{name} did not get the keyboard")
    guest.send("mouse_set 2")
    time.sleep(3)  # PS/2 input is ignored just after absolute input.
    for dx, marker in ((100, b"halfway"), (-100, b"measured")):
        for _ in range(24):
            guest.send(f"mouse_move {dx} 0")
            time.sleep(.055)
        check(phase(marker), f"{name} ended early")
    guest.wait(b"PINNED released", 15)
    for _ in range(3):
        guest.send("mouse_move 40 0")
        time.sleep(.1)
    data = guest.wait(ended, 15)
    line = re.findall(rb"PINNED measured [^\r\n]*", guest.log.read_bytes())[-1].decode()
    return int(re.search(ended, data)[1]), line


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--probes", type=Path, nargs="+", default=(Path("build/pin32.exe"), Path("build/pin64.exe")))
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
    with boot(args, disk, fresh=True, online=False, cpus=4, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.command("wxe setup", timeout=120)
        results = [(p.name, *sweep(guest, mouse, p.name)) for p in args.probes]
    for name, status, line in results:
        print(name, "exit", status, line)
    check(all(status == 0 for _, status, _ in results), "raw motion was lost")


if __name__ == "__main__":
    main()
