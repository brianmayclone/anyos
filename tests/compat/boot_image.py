#!/usr/bin/env python3
"""Start a finished UEFI image without changing it and wait for the login screen.

boot_image.py IMAGE OUTPUT [--desktop]
OUTPUT receives the serial log and screenshots. Needs KVM.
"""
import argparse
import os
from pathlib import Path
import time

os.environ.setdefault("GUEST_MEMORY", "4096")
import linux_gui
from PIL import Image


def shot(guest, target):
    raw = target.with_suffix(".ppm")
    guest.send(f'screendump "{raw}"')
    for _ in range(50):
        time.sleep(.2)
        try:
            with Image.open(raw) as picture:
                picture.save(target)
            break
        except (OSError, SyntaxError):  # not written completely yet
            continue
    else:
        raise RuntimeError("no screenshot")
    raw.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--desktop", action="store_true", help="also log in as root and open a terminal")
    parser.add_argument("--ovmf", default="/usr/share/ovmf/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    begin = time.monotonic()

    class Reached(Exception):
        pass

    wait = linux_gui.Guest.wait_login_ready

    def ready(guest, *a, **k):
        wait(guest, *a, **k)
        print(f"login screen after {time.monotonic() - begin:.0f} s", flush=True)
        time.sleep(1)
        shot(guest, args.output / "login.png")
        if not args.desktop:
            raise Reached

    linux_gui.Guest.wait_login_ready = ready
    try:
        with linux_gui.boot(args, args.image, fresh=True) as guest:
            print(f"desktop after {time.monotonic() - begin:.0f} s", flush=True)
            shot(guest, args.output / "desktop.png")
    except Reached:
        pass


if __name__ == "__main__":
    main()
