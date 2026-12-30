"""Drag a Finder selection onto the stock 1024x768 desktop in a clean guest.

Use a new --output folder per run. Repeat with --cancel to press Escape
before releasing the button. Both runs require an empty personal Desktop.
"""
from pathlib import Path
import tempfile
import time

from PIL import Image

from common_base import DISK, ROOT, overlay
import guest_files
from linux_gui import boot, parser
from qmp_mouse import pointer
from retention import record
from run import check
from verify_file_drop import verify


SOURCE = "/Users/Shared/pair"
TARGET = "/Users/brian/Desktop"
FILES = {"A Bär.txt": "Grüße Ω 42".encode(), "B Zwei.txt": b"second\n"}


def exercise(guest, mouse, cancel):
    guest.open_terminal()
    guest.enter("/applications/finder.app/finder " + SOURCE.lower())
    time.sleep(4)
    mouse((328, 221), "left-down", "left-up")
    guest.key("ctrl-a")
    guest.screenshot("selection")
    # Leave the list by the left edge, away from the drive and Dock icons.
    mouse((328, 221), "left-down", (320, 228))
    for i in range(1, 15):
        mouse((320 - 20 * i, 228 + 10 * i))
    guest.screenshot("drag")
    # A missed drag must not pass as a cancellation. The dragged file icon
    # covers more of the desktop than the pointer alone.
    def patch(name):
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.crop((32, 352, 69, 404)).convert("RGB").tobytes()

    before, during = patch("selection"), patch("drag")
    changed = sum(before[i:i + 3] != during[i:i + 3] for i in range(0, len(before), 3))
    check(changed > 450, f"no drag icon on the desktop ({changed} changed pixels)")
    if cancel:
        guest.key("esc")
        time.sleep(.5)
    mouse("left-up")
    time.sleep(3)
    guest.screenshot("release")
    mouse((84, 120), "left-down", "left-up")
    time.sleep(2)
    guest.command("sync", expected_status=0)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--finder", type=Path)
    cli.add_argument("--desktop", type=Path)
    cli.add_argument("--cancel", action="store_true")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    args.adjust_qemu = lambda cmd: cmd + ["-device", "usb-ehci", "-device", "usb-tablet"]
    base = args.base.resolve(strict=True)
    disk = args.output / "drop.qcow2"
    files = []
    for name, data in FILES.items():
        local = args.output / name
        local.write_bytes(data)
        local.chmod(0o755 if name == "B Zwei.txt" else 0o644)
        files.append((local, f"{SOURCE}/{name}"))
    for binary, path in [(args.finder, "/Applications/Finder.app/Finder"), (args.desktop, "/System/Desktop")]:
        if binary:
            files.append((binary, path))
    overlay(base, disk, files)
    record(disk, base / DISK, disposable=True)
    stored = guest_files.read(disk, [path for _, path in files])
    for local, path in files:
        check(stored[path] == local.read_bytes(), f"wrong input at {path}")
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, qmp=qmp, fresh=True, standard_user=True, cpus=3) as guest, pointer(guest, qmp) as mouse:
            exercise(guest, mouse, args.cancel)
    verify(disk, FILES, SOURCE, TARGET, [] if args.cancel else list(FILES))
    if not args.cancel:
        paths = [f"{TARGET}/{name}" for name in FILES]
        info = guest_files.metadata(disk, paths)
        for path, mode in zip(paths, [0xf11, 0xf311]):
            check(info[path][1:] == (1000, 1000, mode), f"wrong ownership or mode at {path}")
    print("PASS", "cancel" if args.cancel else "drop")


if __name__ == "__main__":
    main()
