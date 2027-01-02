#!/usr/bin/env python3
"""Check installed versions in the offline Store on a clean English 1024x768 guest.

Use --base build/common-base/clean --nvme --output build/store-versions.
Requires Pillow. Only the disposable overlay receives synthetic apkg records.
"""
import hashlib
import json
from pathlib import Path
import tempfile
import time

from PIL import Image

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check
from store_keyboard import launch

# Name, installed version, catalog version. None omits the field altogether.
CASES = [
    ("Aaa", None, None),
    ("Aab", "  ", ""),
    ("Aac", "0.0.0", "0.0.0"),
    ("Aad", "2.0.0", "1.0.0"),
    ("Aae", "2.0.0", "2.0.0"),
    ("Aaf", "2.0.0", "3.0.0"),
]


def fixture(work):
    index, installed = work / "index.json", work / "installed.json"
    offers, records = [], {}
    for name, local, offered in CASES:
        row = {"name": name, "type": "app", "category": "utils"}
        if offered is not None:
            row["version"] = offered
        offers.append(row)
        records[name] = {"files": []}
        if local is not None:
            records[name]["version"] = local
    index.write_text(json.dumps({"packages": offers}))
    installed.write_text(json.dumps({"packages": records}))
    return [(index, "/System/etc/apkg/index.json"), (installed, "/System/etc/apkg/installed.json")]


# Visually checked English 1024x768 guest. Match the label and number
# independently, ignoring small differences in antialiasing and colour.
LABELS = {
    "Version": "7429d22eba61609c22583d1fe4af71661adcdb30aad945aa2725f32ff601e258",
    "Installed": "2bcce4efad77cb82c741871927cd0bf235d8ed2ceecbd5a1e3502a7854137f93",
    "Available": "40cb31b5ba2c864c2db9bbffcf80d7efaca2c9dfac0f0048610e64f0d652181f",
}
NUMBERS = {
    "0.0.0": (
        ".####.......####........####.",
        "##..##.....##..##......#...#.",
        "#....#.....##...##....##...##",
        "#....##....#....##....##....#",
        "#....##....#....##....##....#",
        "#....#.....#....##....##....#",
        "#....#.....##...##....##...##",
        "##..##..#...#..##...#..##..#.",
        ".####...##..####...##...###..",
    ),
    "2.0.0": (
        ".####.......####........####.",
        "##..##.....##..##......##..##",
        "....##.....##...##.....#....#",
        "....##.....#....##....##....#",
        "...##......#....##....##....#",
        "..##.......#....##....##....#",
        ".##........##...##.....#....#",
        "##......#...#..##...#..##..##",
        "######..##..####...##...####.",
    ),
    "3.0.0": (
        ".####.......####........####.",
        "##..##.....##..##......#...#.",
        ".....#.....##...##....##...##",
        "....##.....#....##....##....#",
        "..###......#....##....##....#",
        "....##.....#....##....##....#",
        ".....#.....##...##....##...##",
        "##..##..#...#..##..#...##..#.",
        ".####...#...####...##...###..",
    ),
}


def check_version(info, row, expected, label=None):
    y = 4 + 33 * row
    stripe = info.crop((0, y, 273, y + 23)).convert("L")
    if label:
        mask = stripe.crop((0, 0, 135, 23)).point(lambda c: 255 if c > 90 else 0)
        check(hashlib.sha256(mask.tobytes()).hexdigest() == LABELS[label], f"expected {label}")
    value = stripe.crop((135, 0, 273, 23)).point(lambda c: 255 if c > 125 else 0)
    message = f"expected {label or 'Version'} {expected}"
    check(value.getbbox() == (104, 7, 133, 16), message)
    pixels = value.crop(value.getbbox()).tobytes()
    check(pixels == bytes(255 if c == "#" else 0 for line in NUMBERS[expected] for c in line), message)


def check_update(info):
    check_version(info, 0, "2.0.0", "Installed")
    check_version(info, 1, "3.0.0", "Available")


def exercise(guest, mouse):
    def page(label, x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))
        time.sleep(1)
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    launch(guest, True)
    rows = (254, 181, 810, 390)
    listing = page("list", 110, 222).crop(rows)
    titles, info = set(), {}
    for i, (name, _, _) in enumerate(CASES):
        detail = page(name, (340, 715)[i % 2], 210 + 74 * (i // 2))
        titles.add(detail.crop((346, 115, 565, 160)).tobytes())
        info[name] = detail.crop((690, 340, 963, 437))
        back = page("back-" + name, 278, 94)
        check(back.crop(rows) == listing, f"Installed list not restored after {name}")
    check(len(titles) == len(CASES), "expected distinct details")
    check(info["Aaa"] == info["Aab"], "missing and blank versions differ")
    check(info["Aad"] == info["Aae"], "older catalog replaced the installed version")
    check(info["Aac"] != info["Aad"], "explicit zero and 2.0.0 look identical")

    check_version(info["Aac"], 0, "0.0.0")
    check_version(info["Aae"], 0, "2.0.0")
    check_update(info["Aaf"])

    # Source moves down by one row for Version, two for Installed + Available.
    def source(name, row):
        y = 4 + 33 * row
        return info[name].crop((0, y, 273, y + 23))

    reference = source("Aaa", 0)
    check(reference.convert("L").getextrema()[1] > 110, "missing Source row")
    for name, row in [("Aac", 1), ("Aad", 1), ("Aaf", 2)]:
        check(source(name, row) == reference, f"unexpected version row count for {name}")
    print("PASS omitted, blank, explicit zero, older, equal and newer versions")


def run_guest(description, fixture, exercise, *, case="", online=False):
    cli = parser()
    cli.description = description
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--store", type=Path)
    cli.add_argument("--libanyui", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve() / case
    args.output.mkdir(parents=True, exist_ok=True)
    args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        files = fixture(work)
        if args.store:
            files.append((args.store.resolve(), "/Applications/App Store.app/App Store"))
        if args.libanyui:
            files.append((args.libanyui.resolve(), "/Libraries/libanyui.so"))
        base = args.base.resolve()
        print(json.loads((base / "manifest.json").read_text())["commit"])
        disk = work / "test.qcow2"
        overlay(base, disk, files)
        socket = str(work / "qmp")
        with boot(args, disk, online=online, fresh=True, qmp=socket, standard_user=True) as guest:
            with pointer(guest, socket) as mouse:
                exercise(guest, mouse)


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
