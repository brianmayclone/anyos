#!/usr/bin/env python3
"""Open an Android app on the ARM64 desktop and look at its window. See README.md."""
import argparse
import importlib.util
from pathlib import Path
import shutil
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
spec = importlib.util.spec_from_file_location("image", HERE.parent / "wxe-arm64/image.py")
image = importlib.util.module_from_spec(spec)
spec.loader.exec_module(image)

BLUE = bytes((26, 35, 126))  # The background of the clock.


def pixels(guest, work, color):
    """How many pixels of the screen have exactly this color."""
    file = work / "screen.ppm"
    file.unlink(missing_ok=True)
    guest.send(f'screendump "{file}"')
    time.sleep(1)
    _, _, _, body = file.read_bytes().split(b"\n", 3)
    return sum(body[i:i + 3] == color for i in range(0, len(body), 3))


def clock(guest, work, shot):
    image.sign_in(guest)
    guest.enter("axe window clock")
    guest.wait(rb"AXE_WINDOW_READY \d+x\d+", 90)
    print("PASS the app has a window", flush=True)
    time.sleep(8)
    guest.key("esc")  # It asks for the music of the user. No.
    time.sleep(2)
    if shot:
        guest.send(f'screendump "{shot}" -f png')
        time.sleep(1)
    count = pixels(guest, work, BLUE)
    if count < 100_000:
        raise RuntimeError(f"only {count} pixels show the clock")
    print(f"PASS the window shows the clock, {count} pixels", flush=True)


if __name__ == "__main__":
    build = Path("build/arm64")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", type=Path, default=build / "kernel.elf")
    parser.add_argument("--image", type=Path, default=build / "anyos-axe.img")
    parser.add_argument("--log", type=Path, help="keep the serial log here")
    parser.add_argument("--screenshot", type=Path)
    options = parser.parse_args()
    shot = options.screenshot and options.screenshot.resolve()
    with tempfile.TemporaryDirectory(prefix="axe-arm64-") as tmp:
        work = Path(tmp)
        (work / "test.img").symlink_to(options.image.resolve())  # The guest changes a snapshot.
        try:
            image.check(work, options.kernel, lambda guest: clock(guest, work, shot), cpu="max", memory="3G")
        finally:
            if options.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", options.log)
