#!/usr/bin/env python3
"""Compare Windows shortcut icons in Installed and details on a clean English 1024x768 guest."""
from pathlib import Path
import time

from PIL import Image

from run import check
from store_keyboard import launch
from store_versions import run_guest


def fixture(work):
    files = []
    studio = Path(__file__).resolve().parents[2] / "apps/anycode/Icon.ico"
    for name, category, artwork in (
        ("Aaa", "Utilities", False),
        ("Aab", "Utilities", True),
        ("Aac", "Development", False),
        ("Aad", "Development", True),
    ):
        conf = work / f"{name}.conf"
        conf.write_text(
            f"id=org.wxe.{name}-lnk\nname={name}\nexec=Launch\ncategory={category}\n"
            f"wxe_link=ProgramData/Microsoft/Windows/Start Menu/Programs/{name}.lnk\n"
        )
        bundle = f"/Applications/{name}.app"
        files.append((conf, f"{bundle}/Info.conf"))
        if artwork:
            files.append((studio, f"{bundle}/Icon.ico"))
    return files


def check_icons(surface, icons):
    plain, studio, other_plain, other_studio = icons
    check(plain == other_plain, f"{surface} placeholder depends on category")
    check(studio == other_studio, f"{surface} local icon depends on category")
    colors = plain.getcolors(plain.width * plain.height)
    check(len(colors) > 2 and all(r == g == b for _, (r, g, b) in colors),
          f"{surface} expected a nonblank neutral placeholder")
    # Studio has a blue slash and white angle brackets on a dark background.
    colors = studio.getcolors(studio.width * studio.height)
    check(sum(n for n, (r, g, b) in colors if b - r > 80) > 40 and
          sum(n for n, (r, g, b) in colors if min(r, g, b) > 200) > 80,
          f"{surface} missing Studio artwork")


def exercise(guest, mouse):
    def page(label, x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))
        time.sleep(1)
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    launch(guest, True)
    listing = page("list", 110, 222)
    check_icons("Installed", [listing.crop((x, y, x + 40, y + 40))
                              for y in (190, 264) for x in (252, 625)])
    titles, icons = set(), []
    for i, name in enumerate(("Aaa", "Aab", "Aac", "Aad")):
        detail = page(name, (340, 715)[i % 2], 210 + 74 * (i // 2))
        titles.add(detail.crop((360, 115, 565, 160)).tobytes())
        icons.append(detail.crop((243, 115, 347, 219)))
        page("back-" + name, 278, 94)
    check(len(titles) == 4, "expected four distinct shortcuts")
    check_icons("Details", icons)
    print("PASS Windows placeholders and local Studio artwork in both categories and views")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
