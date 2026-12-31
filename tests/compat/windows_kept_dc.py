# SPDX-License-Identifier: MIT
"""Pictures through a DC that is older than the size of its window, see windows_kept_dc.c.

check(guest, "kept.exe") runs the program from drive C and returns one line per wrong pixel."""
from PIL import Image

COLORS = [(0x20, 0xC0, 0x68), (0x20, 0x68, 0xC0)]
# The middle, and near the corner that only the larger client area has.
POINTS = [(100 + 350, 100 + 220), (100 + 680, 100 + 425)]


def check(guest, name):
    wrong = []
    guest.enter("wxe run c:/" + name)
    for number, color in enumerate(COLORS):
        guest.wait(f"KEPT_{number}".encode(), 30)
        shot = f"kept-{number}"
        guest.screenshot(shot)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{shot}.png")) as picture:
            for point in POINTS:
                seen = picture.convert("RGB").getpixel(point)
                if max(abs(a - b) for a, b in zip(seen, color)) > 8:
                    wrong.append(f"picture {number} at {point}: {seen} instead of {color}")
    return wrong
