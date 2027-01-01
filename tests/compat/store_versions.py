#!/usr/bin/env python3
"""Check installed versions in the offline Store on a clean English 1024x768 guest.

Use --base build/common-base/clean --nvme --output build/store-versions.
Requires Pillow. Only the disposable overlay receives synthetic apkg records.
"""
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

    # Source moves down by one row for Version, two for Installed + Available.
    def source(name, row):
        y = 4 + 33 * row
        return info[name].crop((0, y, 273, y + 23))

    reference = source("Aaa", 0)
    check(reference.convert("L").getextrema()[1] > 110, "missing Source row")
    for name, row in [("Aac", 1), ("Aad", 1), ("Aaf", 2)]:
        check(source(name, row) == reference, f"unexpected version row count for {name}")
    print("PASS omitted, blank, explicit zero, older, equal and newer versions")


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--store", type=Path)
    cli.add_argument("--libanyui", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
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
        with boot(args, disk, online=False, fresh=True, qmp=socket, standard_user=True) as guest:
            with pointer(guest, socket) as mouse:
                exercise(guest, mouse)


if __name__ == "__main__":
    main()
