"""Compare a separate move and notch with both sent in one QMP message.

Build with bash tests/compat/build-native-window.sh wheelorder native_wheel.rs build/wheelorder
Run with python3 tests/compat/guest_wheel_order.py --output build/wheel-test --nvme
"""
import re
import subprocess
from pathlib import Path

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import SCREEN, pointer
from run import check, guest_diagnostics


MOVE = rb"WHEELPROBE move -?\d+ -?\d+\r?\n"
WHEEL = rb"WHEELPROBE wheel -?\d+\r?\n"


def verify(data):
    events = re.findall(rb"WHEELPROBE (move -?\d+ -?\d+|wheel -?\d+|button)\r?\n", data)
    check(b"button" not in events, "spurious mouse button")
    moves = [tuple(map(int, e.split()[1:])) for e in events if e.startswith(b"move")]
    deltas = [int(e.split()[1]) for e in events if e.startswith(b"wheel")]
    print("Window events", events)
    check(moves == [(308, 212), (85, 213), (308, 212), (85, 213), (308, 212)], "missing or extra motion")
    check(deltas == [1, -1, 1, -1, 1], "missing, reversed or extra notch")
    late = [label for label, event in zip(
        ("start", "separate left", "separate right", "combined left", "combined right"), events[::2]
    ) if event.startswith(b"wheel")]
    check(not late, f"wheel before motion: {late}")


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--probe", type=Path, default=Path("build/wheelorder"))
    cli.add_argument("--compositor", type=Path)
    args = cli.parse_args()
    if args.image:
        cli.error("use --base with a published base directory")
    check(SCREEN == (1024, 768), "requires a 1024x768 guest at 100%")
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    args.output = out
    disk = out / "vm.qcow2"
    qmp = str(out / "qmp")
    base = args.base.resolve(strict=True)
    files = [(args.probe.resolve(strict=True), "/System/bin/wheelorder")]
    if args.compositor:
        files.append((args.compositor.resolve(strict=True), "/System/compositor/compositor"))
    overlay(base, disk, files)
    if args.kernel:
        from overlay_files import inject_esp_kernel
        flat = out / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    with boot(args, disk, fresh=True, online=False, cpus=2, qmp=qmp) as guest, pointer(guest, qmp, delay=.25) as mouse:
        guest.enter("wheelorder")
        guest.wait(rb"WHEELPROBE ready\r?\n", 12)
        right, left = (458, 420), (235, 421)
        # Confirm delivery of each standalone move before issuing its notch.
        for point, notch in [(right, "wheel-up"), (left, "wheel-down"), (right, "wheel-up")]:
            mouse(point)
            guest.wait(MOVE, 5)
            mouse(notch)
            guest.wait(WHEEL, 5)
        for point, notch in [(left, "wheel-down"), (right, "wheel-up")]:
            mouse(point, notch, together=True)
            for _ in range(2):
                guest.wait(MOVE + b"|" + WHEEL, 5)
        guest.screenshot("wheel")
        guest.key("alt-f4")
        guest.wait(guest.done, 12)
    data = guest.log.read_bytes()
    check(not guest_diagnostics(data), "guest diagnostics failed")
    check(b"vmmouse: absolute mouse enabled" in data, "VMMouse missing")
    verify(data)


if __name__ == "__main__":
    main()
