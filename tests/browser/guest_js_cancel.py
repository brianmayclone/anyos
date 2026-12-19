#!/usr/bin/env python3
"""Check that obsolete JS cannot block the next page or the surviving tab."""
import argparse
from pathlib import Path
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer


def exercise(args):
    qmp = str(args.output / "qmp")
    with boot(args, args.disk, fresh=True, standard_user=True, qmp=qmp) as guest:
        with pointer(guest, qmp) as mouse:
            def click(x, y):
                mouse((x, y), "left-down", "left-up")
                time.sleep(.4)

            def navigate(page):
                click(410, 73)
                guest.key("ctrl-a")
                enter(guest, "file:///System/" + page + ".html")

            guest.open_terminal()
            enter(guest, "/Applications/Surf.app file:///System/spin.html")
            for mode in ("navigate", "close"):
                if mode == "close":
                    navigate("spin")
                guest.wait(rb"worker thread started \(stack=", 20)
                time.sleep(1)
                if mode == "close":
                    # Open a second tab while the first script still runs.
                    click(936, 73)
                    click(914, 106)
                navigate("next")
                guest.wait(rb"loaded local file: /System/next.html", 10)
                if mode == "close":
                    # Changing focus alone must not cancel the original tab.
                    time.sleep(.8)
                    check(guest.log.read_bytes().count(b"REPLACEMENT_JS_OK") == 1,
                          "the old tab was cancelled before being closed")
                    click(154, 108)
                    click(936, 73)
                    click(914, 133)
                guest.wait(rb"REPLACEMENT_JS_OK", 8)
                time.sleep(1.5)
                capture(guest, mode)
                with Image.open(args.output / (mode + ".png")) as frame:
                    check(frame.getpixel((440, 350)) == (22, 116, 92), "missing replacement paint")
                print(f"PASS {mode} during script execution", flush=True)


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
