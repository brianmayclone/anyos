"""Standard account, offline. Inspect the German question and the timeout in the saved pictures."""
from pathlib import Path
import tempfile
import time

from unittest.mock import patch

from PIL import Image
import overlay_files

from common_base import DISK, ROOT, overlay
import guest_files
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from retention import record
from run import check

SOURCE = "/Users/Shared/probe"
NAME = "Probe Datei.txt"
MAKER = "/Library/Fonts/TestMaker"
MOVE_NAME = "Move.txt"
DATA = b"Finder approval test\n"


def dialog(guest, tag, shown):
    guest.screenshot(tag)
    # The lock badge is drawn only by the compositor, next to the question.
    with Image.open(guest.log.with_name(f"{guest.log.stem}-{tag}.png")) as frame:
        colors = frame.convert("RGB").crop((300, 215, 415, 355)).getcolors(15000)
        blue = sum(count for count, color in colors if color == (8, 108, 229))
    print(tag, "badge pixels", blue, flush=True)
    check((blue > 200) == shown, f"unexpected dialog state at {tag}")


def theme(guest, key):
    guest.enter("/System/bin/menuprobe")
    time.sleep(2.5)
    guest.key(key)
    time.sleep(1.5)
    guest.key("alt-f4")
    time.sleep(1.5)


def select_item(guest, mouse, prefix, folder=SOURCE, cut=False):
    guest.enter("/Applications/Finder.app/Finder " + folder)
    time.sleep(4)
    check(b"PANIC:" not in guest.log.read_bytes(), "guest panic before Finder selection")
    mouse((328, 221), "left-down", "left-up")
    time.sleep(.5)
    guest.screenshot(prefix + "source")
    for key in ("ctrl-x" if cut else "ctrl-c", "ctrl-l", "ctrl-a"):
        guest.key(key)
        time.sleep(.45)
    guest.enter("/Applications")
    time.sleep(1)
    guest.screenshot(prefix + "destination")


def exercise(guest, mouse, themes):
    guest.open_terminal()
    if themes:
        theme(guest, "d")
    select_item(guest, mouse, "")
    guest.key("ctrl-v")
    time.sleep(1)
    dialog(guest, "question", True)
    guest.key("tab")
    guest.key("spc")
    dialog(guest, "details", True)
    guest.key("esc")
    time.sleep(1)
    dialog(guest, "cancel", False)
    guest.key("ctrl-v")
    time.sleep(1)
    dialog(guest, "unanswered", True)
    time.sleep(91)
    dialog(guest, "expired", False)
    guest.key("ctrl-v")
    time.sleep(1)
    dialog(guest, "retry", True)
    guest.key("ret")
    time.sleep(2)
    dialog(guest, "copied", False)
    guest.key("alt-f4")
    time.sleep(1)
    guest.command("sync", expected_status=0)
    if themes:
        theme(guest, "l")
        select_item(guest, mouse, "light-")
        guest.key("ctrl-v")
        time.sleep(1)
        dialog(guest, "duplicate", True)
        guest.key("tab")
        guest.key("spc")
        dialog(guest, "duplicate-details", True)
        guest.key("esc")
        time.sleep(1)
        dialog(guest, "duplicate-cancel", False)


def move_from_maker(guest, mouse):
    guest.open_terminal()
    guest.command(f"cp /Users/Shared/Seed.txt {MAKER}/{MOVE_NAME}", expected_status=0)
    select_item(guest, mouse, "move-", MAKER, cut=True)
    guest.key("ctrl-v")
    time.sleep(1)
    dialog(guest, "move-question", True)
    guest.key("ret")
    time.sleep(3)
    dialog(guest, "move-result", False)
    guest.key("alt-f4")
    time.sleep(1)
    guest.command("sync", expected_status=0)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--menuprobe", type=Path, help="also inspect the duplicate name in the light theme")
    cli.add_argument("--move", action="store_true", help="move a user file from a writable maker folder")
    args = cli.parse_args()
    args.persistent_overlay = True
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    build = args.build.resolve()
    base = args.base.resolve(strict=True)
    disk = args.output / "guest.qcow2"
    source = f"{SOURCE}/{NAME}"
    dest = f"/Applications/{NAME}"
    if args.move:
        source = "/Users/Shared/Seed.txt"
        dest = f"/Applications/{MOVE_NAME}"
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        tmp = Path(work)
        (tmp / "language.conf").write_bytes(b"de")
        (tmp / NAME).write_bytes(DATA)
        files = [(build / "libanyui.so", "/Libraries/libanyui.so"),
                 (tmp / "language.conf", "/System/settings/language.conf"),
                 (Path(__file__).resolve().parents[2] / "sysroot/System/translations/de.json", "/System/translations/de.json"),
                 (build / "compositor", "/System/compositor/compositor"),
                 (build / "finder", "/Applications/Finder.app/Finder"),
                 (tmp / NAME, source)]
        if args.menuprobe:
            files.append((args.menuprobe.resolve(strict=True), "/System/bin/menuprobe"))
        if args.move:
            # Only the empty fixture folder is writable by the test user.
            folder = tmp / "maker"
            folder.mkdir()
            files.append((folder, MAKER))
            native_mode = overlay_files._native_mode

            def mode(path, executable=False):
                return 0xFFF if path == MAKER.lower() else native_mode(path, executable)

            with patch.object(overlay_files, "_native_mode", mode):
                overlay(base, disk, files)
        else:
            overlay(base, disk, files)
    record(disk, base / DISK, disposable=True)
    inject_esp_kernel(base / DISK, disk, build / "kernel.bin")
    check(guest_files.read(disk, [source, dest]) == {source: DATA}, "unexpected initial files")
    qmp = str(args.output / "qmp")
    with boot(args, disk, qmp=qmp, fresh=True, standard_user=True, cpus=3) as guest, pointer(guest, qmp) as mouse:
        if args.move:
            move_from_maker(guest, mouse)
        else:
            exercise(guest, mouse, args.menuprobe)
    if args.move:
        moved = guest_files.read(disk, [f"{MAKER}/{MOVE_NAME}", dest])
        check(moved == {dest: DATA}, "expected only the moved file with original bytes")
        check(f"[exfat-commit] path={dest} size={len(DATA)} ".encode() in (args.output / "verify.log").read_bytes(),
              "missing write to a fresh destination")
        print("PASS move from maker folder, destination write, source removal and readback")
        return
    stored = guest_files.read(disk, [source, dest, "/Applications/Probe Datei 2.txt"])
    check(stored == {source: DATA, dest: DATA}, "wanted original and exactly one identical copy")
    print("PASS Finder cancellation, timeout, retry and disk readback")


if __name__ == "__main__":
    main()
