#!/usr/bin/env python3
"""Verify offline that only the system catalog can offer an update.

Use --base build/common-base/clean --nvme --output build/system-index.
Requires Pillow and a clean English 1024x768 guest. No installs or updates.
"""
from functools import partial
import json
import time

from PIL import Image

from store_keyboard import launch
from store_versions import check_update, check_version, run_guest


def fixture(work, *, case):
    def index(version):
        return json.dumps({"packages": [{
            "name": "Aaa", "type": "app", "category": "utils",
            "filename": "aaa.tar.gz", "version": version,
        }]})

    system = work / "system.json"
    system.write_text(index("3.0.0" if case == "system-newer" else "2.0.0"))
    installed = work / "installed.json"
    installed.write_text(json.dumps({"packages": {"Aaa": {"version": "2.0.0", "files": []}}}))
    personal = work / "personal.json"
    data = index("1.0.0" if case == "system-newer" else "3.0.0")
    personal.write_text(data[:-2] if case == "truncated" else data)
    return [
        (system, "/System/etc/apkg/index.json"),
        (installed, "/System/etc/apkg/installed.json"),
        (personal, "/Users/brian/.cache/apkg/index.json"),
    ]


def exercise(guest, mouse, *, case):
    launch(guest, True)
    for x, y in [(110, 222), (340, 210)]:
        mouse((x, y), "left-down", "left-up", (950, 725))
        time.sleep(1)
    guest.screenshot("detail")
    with Image.open(guest.log.with_name(f"{guest.log.stem}-detail.png")) as image:
        info = image.convert("RGB").crop((690, 340, 963, 437))
    if case == "system-newer":
        check_update(info)
    else:
        check_version(info, 0, "2.0.0", "Version")
    print("PASS system catalog determines version and update availability", case)


if __name__ == "__main__":
    for case in ("personal-newer", "truncated", "system-newer"):
        run_guest(__doc__, partial(fixture, case=case),
                  partial(exercise, case=case), case=case)
