"""Test file transfers in Finder on a clean stock 1024x768 desktop.

Use a new --output folder per run. Repeat with --cancel to press Escape
before releasing the button. Start with an empty personal Desktop.
With --reverse, drag a single user-owned file into a fresh Finder folder.
With --clipboard, copy the first two of three files between Finder folders.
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


RETURN_FOLDER = "/Users/brian/received"
RETURN_NAME = "B Zwei.txt"


def paste_selection(guest, mouse):
    mouse((328, 221), "left-down", "left-up")
    time.sleep(.5)
    guest.key("shift-down")
    time.sleep(.5)
    guest.screenshot("selection")
    for key in ("ctrl-c", "ctrl-l", "ctrl-a"):
        guest.key(key)
        time.sleep(.45)
    guest.enter(RETURN_FOLDER.lower())
    time.sleep(1)
    guest.screenshot("empty")
    mouse((407, 302), "left-down", "left-up")
    time.sleep(.5)
    guest.key("ctrl-v")


def exercise(guest, mouse, cancel, reverse, clipboard=False):
    guest.open_terminal()
    if reverse or clipboard:
        guest.command("mkdir received", expected_status=0)
    if reverse:
        guest.command(f'cp "{SOURCE}/{RETURN_NAME}" "Desktop/{RETURN_NAME}"', expected_status=0)
        guest.command(f'chmod 600 "Desktop/{RETURN_NAME}"', expected_status=0)
    folder = RETURN_FOLDER if reverse else SOURCE
    guest.enter("/applications/finder.app/finder " + folder.lower())
    time.sleep(4)
    if clipboard:
        paste_selection(guest, mouse)
    else:
        drag(guest, mouse, cancel, reverse)
    time.sleep(3)
    guest.screenshot("release")
    mouse((84, 120), "left-down", "left-up")
    time.sleep(2)
    guest.command("sync", expected_status=0)


def drag(guest, mouse, cancel, reverse):
    if reverse:
        # The second desktop cell is just to the right of the Finder window.
        mouse((970, 170), "left-down", "left-up")
        guest.screenshot("selection")
        mouse((970, 170), "left-down", (962, 178))
        for i in range(1, 15):
            mouse((962 - 23 * i, 178 + 13 * i))
        box = (610, 337, 674, 401)
    else:
        mouse((328, 221), "left-down", "left-up")
        guest.key("ctrl-a")
        guest.screenshot("selection")
        # Leave the list by the left edge, away from the drive and Dock icons.
        mouse((328, 221), "left-down", (320, 228))
        for i in range(1, 15):
            mouse((320 - 20 * i, 228 + 10 * i))
        box = (32, 352, 69, 404)
    guest.screenshot("drag")
    # A missed drag must not pass as a cancellation. The dragged file icon
    # covers more of the target than the pointer alone.
    def patch(name):
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.crop(box).convert("RGB").tobytes()

    before, during = patch("selection"), patch("drag")
    changed = sum(before[i:i + 3] != during[i:i + 3] for i in range(0, len(before), 3))
    check(changed > 450, f"no drag icon over the destination ({changed} changed pixels)")
    if cancel:
        guest.key("esc")
        time.sleep(.5)
    mouse("left-up")


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--finder", type=Path)
    cli.add_argument("--desktop", type=Path)
    cli.add_argument("--reverse", action="store_true", help="drag from Desktop into Finder")
    cli.add_argument("--cancel", action="store_true")
    cli.add_argument("--clipboard", action="store_true", help="copy two of three files in Finder")
    args = cli.parse_args()
    if args.clipboard and (args.reverse or args.cancel):
        cli.error("--reverse and --cancel apply only to dragging")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    args.adjust_qemu = lambda cmd: cmd + ["-device", "usb-ehci", "-device", "usb-tablet"]
    base = args.base.resolve(strict=True)
    disk = args.output / "drop.qcow2"
    files = []
    fixtures = FILES.copy()
    if args.clipboard:
        fixtures["C unselected.txt"] = b"leave here"
    for name, data in fixtures.items():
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
            exercise(guest, mouse, args.cancel, args.reverse, args.clipboard)
    if args.reverse:
        source, target = TARGET, RETURN_FOLDER
        expected = {RETURN_NAME: FILES[RETURN_NAME]}
        modes = [0x8300]
    else:
        source, target = SOURCE, RETURN_FOLDER if args.clipboard else TARGET
        expected = fixtures
        modes = [0xf11, 0xf311]
    selected = list(FILES) if args.clipboard else list(expected)
    verify(disk, expected, source, target, [] if args.cancel else selected)
    if not args.cancel:
        paths = [f"{target}/{name}" for name in selected]
        info = guest_files.metadata(disk, paths)
        for path, mode in zip(paths, modes):
            check(info[path][1:] == (1000, 1000, mode), f"wrong ownership or mode at {path}")
    print("PASS", "clipboard" if args.clipboard else "cancel" if args.cancel else "drop")


if __name__ == "__main__":
    main()
