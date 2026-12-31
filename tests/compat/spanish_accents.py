#!/usr/bin/env python3
"""The accent keys of a Spanish keyboard join with the next letter.

Starts a guest with the kernel of this build and leaves pictures of the
Terminal, Notepad and a search field. The file that the shell writes decides.
"""
from pathlib import Path
import subprocess
import tempfile
import time

from common_base import KERNEL, ROOT, overlay
import guest_files
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check

ACUTE, GRAVE, CIRCUMFLEX, DIAERESIS = "apostrophe", "bracket_left", "shift-bracket_left", "shift-apostrophe"
# Keys and what they give
WORDS = [(f"{ACUTE} {c}".split(), a) for c, a in zip("aeiou", "áéíóú")] + [
    ([DIAERESIS, "u"], "ü"), ([ACUTE, "shift-a"], "Á"), ([GRAVE, "e"], "è"), ([CIRCUMFLEX, "o"], "ô"),
    ([ACUTE, "spc"], "´"), ([ACUTE, "x"], "´x"), ([ACUTE, "backspace", "a"], "a"), (["semicolon"], "ñ"),
]


def accents(guest):
    for keys, _ in WORDS:
        for key in keys:
            guest.key(key)


def exercise(guest, mouse):
    guest.open_terminal()
    guest.text("echo ")
    accents(guest)
    # A click ends a waiting accent.
    guest.key(ACUTE)
    mouse((512, 400), "left-down", "left-up")
    time.sleep(.5)
    guest.key("a")
    guest.text(" > /Users/Shared/accents")
    guest.key("ret")
    time.sleep(1)
    guest.command("cat /Users/Shared/accents", expected_status=0)
    guest.screenshot("terminal")
    guest.enter("sznc")  # The guest gets German keys, which have Y and Z swapped.
    time.sleep(3)
    guest.enter("/Applications/Notepad.app/Notepad &")
    time.sleep(5)
    # Leaves "casa".
    for key in ("c", "a", "s", "a", ACUTE, "backspace", "ret"):
        guest.key(key)
    accents(guest)
    time.sleep(1)
    guest.screenshot("notepad")
    # So does the change to another window.
    guest.key(ACUTE)
    guest.key("alt-tab")
    time.sleep(1)
    guest.key("a")
    time.sleep(1)
    guest.screenshot("switched")


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    args.persistent_overlay = True
    base = (ROOT / "current").resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        kernel, layout, disk = (Path(work) / "kernel.bin", Path(work) / "layout", args.output / "guest.qcow2")
        subprocess.run(["objcopy", "-O", "binary", args.build / KERNEL, kernel], check=True)
        layout.write_text("5")
        overlay(base, disk, [(kernel, "/System/kernel.bin"), (layout, "/System/settings/keyboard.conf")])
        inject_esp_kernel(base / "anyos-uefi.img", disk, kernel)
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            exercise(guest, mouse)
        text = guest_files.read(disk, ["/Users/Shared/accents"])["/Users/Shared/accents"].decode().strip()
    wanted = "".join(result for _, result in WORDS) + "a"
    disk.unlink()
    print(text)
    check(text == wanted, f"expected {wanted}")
    print("PASS Spanish accents")


if __name__ == "__main__":
    main()
