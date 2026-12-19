#!/usr/bin/env python3
"""Check scrolling and link activation inside an overflow dialog offline."""
import argparse
from pathlib import Path
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer


def exercise(args):
    qmp = str(args.output / "qmp")
    with boot(args, args.disk, fresh=True, standard_user=True, qmp=qmp, cpus=2) as guest:
        with pointer(guest, qmp) as mouse:
            def sample(name):
                time.sleep(.8)
                capture(guest, name)
                with Image.open(args.output / (name + ".png")) as frame:
                    check(frame.getpixel((90, 350)) == (144, 64, 128), "background moved")
                    return frame.getpixel((400, 535))

            guest.open_terminal()
            enter(guest, "/Applications/Surf.app file:///System/dialog.html")
            guest.wait(rb"loaded local file: /System/dialog.html", 10)
            check(sample("initial") == (145, 81, 54), "missing dialog body")
            for _ in range(8):
                mouse((395, 350), "wheel-down")
            check(sample("scrolled") == (22, 116, 92), "missing dialog footer")
            check(b"/System/next.html" not in guest.log.read_bytes(), "wheel activated link")
            mouse((190, 500), "left-down", "left-up")
            guest.wait(rb"REPLACEMENT_JS_OK", 10)
            print("PASS dialog scroll and link activation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    exercise(args)
