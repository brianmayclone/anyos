#!/usr/bin/env python3
"""A dialog of a Linux program opens over its main window and stays above it.

The main window stays usable: a click reaches it, but does not cover the
dialog. --replace puts newly built system files into the disposable disk.
"""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from PIL import Image

from linux_gui import HERE, boot, check, parser, stage

sys.path.insert(0, str(HERE.parent))
from desktop import Mouse


def area(path, color):
    """Number of pixels of one colour and the rectangle around them."""
    with Image.open(path) as picture:
        rgb = picture.convert("RGB")
        mask = Image.new("L", rgb.size)
        mask.putdata([255 * (pixel == color) for pixel in rgb.getdata()])
    return mask.histogram()[255], mask.getbbox()


def programs(guest, mouse):
    """Pictures before and after a click into the main window."""
    guest.open_terminal()
    # lxe reports the ended program as an error, on a busy host after seconds.
    guest.enter("killall lxegui")
    guest.wait(rb"lxe gui: application exited", 60)
    time.sleep(3)
    guest.offset = guest.log.stat().st_size  # not the end of killall
    out = guest.command("lxe apt install -y gimp libreoffice-writer libreoffice-gtk3", 1800)
    check(b"Setting up libreoffice-writer " in out, "the programs are not installed")
    for name, command, keys in (("gimp", "gimp-2.10 /opt/red.ppm", ["shift-ctrl-s"]),
                                ("writer", "libreoffice --writer", ["a", "b", "ctrl-q"])):
        guest.enter("lxe gui --user /usr/bin/" + command)
        time.sleep(45)
        guest.screenshot(name + "-main")
        for key in keys:
            guest.key(key)
            time.sleep(.5)
        time.sleep(6)
        guest.screenshot(name + "-dialog")
        # Below the middle at the left edge: main window, but no dialog.
        mouse.drag(60, 560)
        time.sleep(2)
        guest.screenshot(name + "-clicked")
        guest.open_terminal()
        guest.enter("killall lxegui")
        time.sleep(4)


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--replace", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    cli.add_argument("--apps", action="store_true",
                     help="also save as in GIMP and close a changed document in Writer; look at the pictures")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)

    def prepare(root, opt):
        subprocess.run(["cc", "-O2", "-static", HERE / "linux_x11_dialog.c", "-lxcb", "-lXau", "-lXdmcp",
                        "-o", opt / "linux_x11_dialog"], check=True)
        for host, guest in args.replace:
            target = root / guest.lstrip("/")
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(host, target)

    disk = stage(args, prepare)
    with tempfile.TemporaryDirectory() as work:
        qmp = Path(work) / "qmp"
        with boot(args, disk, install=True, qmp=qmp) as guest:
            mouse = Mouse(qmp)

            def look(name):
                guest.screenshot(name)
                path = guest.log.with_name(f"{guest.log.stem}-{name}.png")
                return area(path, (255, 0, 0)), area(path, (0, 0, 255))

            guest.enter("lxe gui --user /opt/linux_x11_dialog")
            guest.wait(rb"DIALOG-READY", 60)
            time.sleep(2)
            (red, owner), (blue, dialog) = look("open")
            check(owner and dialog, "a window is missing")
            print("main window", owner, "dialog", dialog, flush=True)
            check(blue >= 240 * 160 * .98, "the dialog is covered")
            for side in (0, 1):
                middle = [(box[side] + box[side + 2]) / 2 for box in (owner, dialog)]
                check(abs(middle[0] - middle[1]) <= 32, "the dialog is not centred over its main window")

            mouse.drag(owner[0] + 20, owner[3] - 20)
            guest.wait(rb"CLICK-MAIN", 10)
            _, (after, _) = look("main-clicked")
            check(after >= blue, "the main window covers its dialog after a click")

            mouse.drag((dialog[0] + dialog[2]) // 2, (dialog[1] + dialog[3]) // 2)
            guest.wait(rb"CLICK-DIALOG", 10)

            # VLC opens its first dialog before the main window.
            guest.open_terminal()
            guest.enter("killall lxegui")
            guest.wait(rb"lxe gui: application exited", 60)
            time.sleep(3)
            guest.offset = guest.log.stat().st_size
            guest.enter("lxe gui --user /opt/linux_x11_dialog first")
            guest.wait(rb"DIALOG-READY", 60)
            time.sleep(2)
            (_, owner), (blue, dialog) = look("dialog-first")
            check(owner and dialog, "a window is missing when the dialog opens first")
            check(blue >= 240 * 160 * .98, "a main window covers the dialog that opened before it")
            guest.key("a")
            guest.wait(rb"KEY-DIALOG", 10)
            if args.apps:
                programs(guest, mouse)
    print("PASS dialog above its usable main window")


if __name__ == "__main__":
    main()
