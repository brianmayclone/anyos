#!/usr/bin/env python3
"""Check both arrows and thumbnails in Installed on a clean English 1024x768 guest.

Use --base build/common-base/clean --nvme --output build/gallery-navigation.
Requires Pillow. The offline overlay preloads both project images. This checks
selection after loading, not pointer capture during a background update.
"""
from hashlib import sha256
from pathlib import Path
import re
import time

from PIL import Image, ImageChops, ImageStat

from run import check
from store_keyboard import launch
from store_versions import run_guest

ROOT = Path(__file__).resolve().parents[2]
SHOTS = ("anyos-studio.png", "anyos-studio-home.png")


def fixture(work):
    editorial = (ROOT / "apps/store/src/metadata/editorial.rs").read_text()
    prefix = re.search(r'const SHOTS: &str = "([^"]+)"', editorial)
    check(prefix, "missing native screenshot source")
    files = []
    for name in SHOTS:
        key = sha256(f"{prefix[1]}/{name}".encode()).digest()
        data = (ROOT / "assets/screenshots" / name).read_bytes()
        cache = work / f"photo-{key[0] % 16:x}.bin"
        check(not cache.exists(), "Studio screenshots share a gallery cache slot")
        cache.write_bytes(key + sha256(data).digest() + data)
        # Standard test account created by the compatibility runner.
        files.append((cache, f"/Users/brian/.cache/store/{cache.name}"))
    return files


def matches(frame, index):
    # Compare the fitted image without its surrounding bars. Downsampling
    # tolerates differences between the guest scaler and Pillow.
    box = ((247, 322, 669, 559), (286, 312, 630, 570))[index]
    actual = frame.crop(box).resize((24, 14))
    with Image.open(ROOT / "assets/screenshots" / SHOTS[index]) as source:
        expected = source.convert("RGB").resize(actual.size)
    return max(ImageStat.Stat(ImageChops.difference(actual, expected)).mean) < 8


def exercise(guest, mouse):
    def page(label, x, y, delay=1):
        mouse((x, y), "left-down", "left-up", (950, 725))
        time.sleep(delay)
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    launch(guest, True)
    listing = page("list", 110, 222)
    initial = page("studio", 715, 345, 4)
    check(matches(initial, 0), "expected Studio editor in Installed details")
    for label, x, y, index in (
        ("next", 659, 590, 1),
        ("first", 293, 629, 0),
        ("second", 414, 629, 1),
        ("previous", 593, 590, 0),
    ):
        check(matches(page(label, x, y), index), f"{label} expected {SHOTS[index]}")
    back = page("back", 278, 94)
    rows = (254, 181, 810, 395)
    check(listing.crop(rows) == back.crop(rows), "Installed list not restored")
    print("PASS Studio gallery, both arrows, both thumbnails and Back")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
