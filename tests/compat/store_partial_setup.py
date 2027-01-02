"""Partial Linux setups on the English 1024x768 desktop with LXE installed.

Use --nvme --base build/common-base/current --output build/partial-setup.
Set TEST_LXE_EXPIRY=1 to also leave a second removal unanswered for 90 seconds.
Only the disposable overlay receives placeholder files. Decline the terms
and cancel removal at the approval dialog. Never approve changes.
"""
import hashlib
import os
from pathlib import Path
import time

from PIL import Image

from run import check
from store_keyboard import launch
from store_lxe import cancel_removal
from store_versions import run_guest


def fixture(work):
    dummy = work / "fixture"
    dummy.write_bytes(b"partial")
    catalog = work / "catalog.tsv"
    data = Path("apps/store/catalog.tsv").read_text()
    # Sort these three first without changing the package IDs.
    for prefix, name in zip(("Aaa", "Aab", "Aac"), ("Blender", "GIMP", "LibreOffice")):
        original = f"\t{name}\t"
        check(original in data, f"missing {name} in catalog")
        data = data.replace(original, f"\t{prefix} {name}\t")
    catalog.write_text(data)
    # Keep only application binaries. Missing dependencies must not hide
    # either action, even when the shared LXE image provides some of them.
    paths = ["usr/bin/blender", "usr/bin/gimp-2.10", "usr/lib/libreoffice/program/soffice.bin"]
    files = [(dummy, "/System/var/lxe/rootfs/" + p) for p in paths]
    return files + [(catalog, "/System/share/store/catalog.tsv")]


# Thresholded English button labels from the visually checked Blender page.
GET = "a2a7737b28e213dc0ea28ad5d1292c59a1a8174d7621b2aa5b87d007fa8e245d"
REMOVE = "6ee9683dff8b03e804f11ee0c0bc2faa802b366987b813cefb9dd9c14266eecc"


TITLES = {
    "blender": "01531578b73dda63ba91d91e0342301374d2bcf5973aea7d30831e1574aeb54e",
    "gimp": "12c420d42d2ca94d000827fb4beec3917900da7bf72a464eab06ecbacbb6bcf7",
    "office": "3682153ce97271a9cf02796e35d46a86fd3ffce70082daf5f6bfeafe3b4fbe70",
}


def label_y(image, left, width, height, expected):
    strip = image.crop((left, 80, left + width, 677)).convert("L").point(lambda c: 255 if c > 160 else 0)
    for y in range(strip.height - height + 1):
        pixels = strip.crop((0, y, width, y + height)).tobytes()
        if hashlib.sha256(pixels).hexdigest() == expected:
            return y + 80
    return None


def has_label(image, left, width, height, expected):
    return label_y(image, left, width, height, expected) is not None


def exercise(guest, mouse):
    def capture(name):
        time.sleep(1)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    def page(name, x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))
        return capture(name)

    rows = (244, 130, 975, 310)
    first = launch(guest, True)
    listing = page("installed", 110, 222).crop(rows)
    terms = page("terms", 110, 147)
    mouse((770, 662), "left-down", "left-up")
    guest.wait(rb"lxe exit: tid=" + first + rb" parent=\d+ code=0 ", 12)
    reopened = launch(guest, False)
    check(reopened != first, "expected a new Store process")
    check(page("reopened", 110, 222).crop(rows) == listing, "Installed changed on restart")
    for name, x, y in (("blender", 340, 210), ("gimp", 715, 210), ("office", 340, 284)):
        detail = page(name, x, y)
        title = detail.crop((357, 116, 625, 155)).convert("L").point(lambda c: 255 if c > 160 else 0)
        check(hashlib.sha256(title.tobytes()).hexdigest() == TITLES[name], f"expected {name}")
        check(has_label(detail, 885, 22, 9, GET), f"missing Get for {name}")
        mouse((800, 420), *(["wheel-down"] * 20), (950, 725))
        bottom = capture(name + "-bottom")
        mouse((800, 420), *(["wheel-up"] * 20), (950, 725))
        check(page(name + "-back", 278, 94).crop(rows) == listing, f"Back failed for {name}")
        check(has_label(bottom, 728, 66, 13, REMOVE), f"missing Remove for {name}")
    print("PASS partial setups retain Get and Remove after Store restart", flush=True)

    # The short Blender page places Remove above the fold at 1024x768.
    detail = page("before-cancel", 340, 210)
    check(has_label(detail, 728, 66, 13, REMOVE), "Remove missing before cancellation")
    def click(x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))

    cancel_removal(guest, click, reopened)
    restored = capture("restored")
    check(has_label(restored, 885, 22, 9, GET), "Get missing after cancellation")
    check(has_label(restored, 728, 66, 13, REMOVE), "Remove missing after cancellation")
    if os.environ.get("TEST_LXE_EXPIRY") == "1":
        cancel_removal(guest, click, reopened, expire=True)
        expired = capture("restored-after-expiry")
        check(has_label(expired, 885, 22, 9, GET), "Get missing after expiry")
        check(has_label(expired, 728, 66, 13, REMOVE), "Remove missing after expiry")
        status = (245, 643, 830, 675)
        check(restored.crop(status) != detail.crop(status), "missing refusal status")
        check(expired.crop(status) == restored.crop(status), "different outcome after expiry")
    start = guest.log.stat().st_size
    retry = page("retry-terms", 896, 167)
    body = (263, 140, 938, 305)
    check(retry.crop(body) == terms.crop(body), "retry did not return to first-use terms")
    check(b"spawn: '/System/bin/lxe'" not in guest.log.read_bytes()[start:],
          "retry started before accepting the terms")
    print("PASS cancelled removal restores actions and retry still requires the terms")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
