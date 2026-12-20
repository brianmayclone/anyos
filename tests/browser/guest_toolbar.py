#!/usr/bin/env python3
"""Verify Surf's toolbar in the default 1024x768 guest without network access."""
import argparse
from pathlib import Path
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


def exercise(args):
    fixtures = []
    for name, color in (("a", "5b93ab"), ("b", "b97a4e")):
        path = args.output / f"{name}.html"
        path.write_text(f'<title>{name}</title><body style="background:#{color}"><h1>{name}</h1>')
        fixtures.append((path, f"/System/{name}.html"))
    if args.surf:
        fixtures.append((args.surf, "/Applications/Surf.app/Surf"))
    disk = args.output / "guest.qcow2"
    overlay(ROOT / "current", disk, fixtures)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=False, standard_user=True, qmp=qmp) as guest, \
            pointer(guest, qmp) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")
            time.sleep(.35)

        def shot(name):
            mouse((480, 360))
            time.sleep(.5)
            capture(guest, name)

        guest.open_terminal()
        enter(guest, "/Applications/Surf.app")
        time.sleep(1.7)
        shot("base")
        for name in ("a", "b"):
            click(395, 73)
            guest.key("ctrl-a")
            enter(guest, f"file:///System/{name}.html")
            shot(name)
        for x, name in ((86, "back"), (122, "forward"), (158, "reload")):
            click(x, 73)
            shot(name)
        click(944, 108)
        shot("new")
        guest.key("ctrl-w")
        shot("closed")
        guest.key("ctrl-t")
        shot("shortcut")
        click(447, 108)
        shot("cross")
        click(938, 73)
        capture(guest, "menu")
        click(921, 198)
        shot("fullscreen")
        guest.key("esc")
        shot("exit")
        mouse((960, 692), "left-down", (910, 662), (828, 610), "left-up")
        shot("resized")


def verify(output):
    def frame(name):
        return Image.open(output / f"{name}.png").convert("RGB")

    blank, first, second = (255, 255, 255), (91, 147, 171), (185, 122, 78)
    for expected, names in [
        (blank, ["base", "new", "shortcut"]),
        (first, ["a", "back"]),
        (second, ["b", "forward", "reload", "closed", "cross", "exit", "resized"]),
    ]:
        for name in names:
            check(frame(name).getpixel((340, 300)) == expected, f"wrong page after {name}")
    # Icon brightness in the default dark theme, sampled away from focus rings.
    def active(name, x):
        icon = frame(name).crop((x - 10, 63, x + 10, 83)).convert("L")
        return icon.getextrema()[1] > 160

    for name, states in [("base", (False, False, False)), ("a", (False, False, True)),
                         ("b", (True, False, True)), ("back", (False, True, True)),
                         ("new", (False, False, False)), ("cross", (True, False, True))]:
        check(tuple(active(name, x) for x in (86, 122, 158)) == states, f"toolbar state on {name}")
    check(frame("fullscreen").getpixel((500, 70)) == second, "menu did not enter fullscreen")
    check(frame("exit").getpixel((500, 70)) != second, "Escape did not restore toolbar")
    check(frame("resized").getpixel((870, 300)) != second, "window did not shrink")
    print("PASS navigation, toolbar state, new/close tabs, menu fullscreen, Escape and resize")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()
    args.output = args.output.resolve()
    if not args.verify_only:
        args.output.mkdir(parents=True, exist_ok=True)
        exercise(args)
    verify(args.output)
