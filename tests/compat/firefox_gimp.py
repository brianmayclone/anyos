# SPDX-License-Identifier: MIT
"""Open the original GIMP image from Finder on the disposable test desktop."""
import hashlib
import re
import time

import firefox_store
from run import check

SHA256 = "06404a375106b7613ba3a14c7d8d9a7cbe18b9b9e2b2050bb72f3162cbcfc395"
CONFIRM = rb"MXE_IMAGE_CONFIRM org\.gimp\.gimp\r?\n"
SAVED = rb"MXE_IMAGE_SAVED\r?\n"


def fixture(path):
    with open(path, "rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    check(digest == SHA256, "expected the GIMP 3.2.8 ARM64 image recorded in everyday-80")
    print("GIMP image", digest, flush=True)
    return [(path, "/check/GIMP.dmg")]


def prepare(guest, mouse):
    from mxe_user import FIRST_ICON

    guest.enter("/applications/finder.app/finder /check")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=884x552", 45)
    time.sleep(2)
    mouse(FIRST_ICON, "left-down", "left-up")
    time.sleep(1)
    mouse(FIRST_ICON, "left-down", "left-up", "left-down", "left-up")
    guest.wait(CONFIRM, 240)
    time.sleep(.8)
    guest.screenshot("gimp-confirm")


def begin(guest, mouse, unpack):
    from mxe_user import APPROVE, INSTALL

    guest.key("alt-tab")
    time.sleep(1)
    guest.screenshot("gimp-return")
    mouse(INSTALL, "left-down", "left-up")
    time.sleep(2)
    guest.screenshot("gimp-request")
    guest.wait(unpack, 900)
    mouse(APPROVE, "left-down", "left-up")
    time.sleep(1)
    guest.screenshot("copy")
    mouse((12, 225), "left-down", "left-up")
    time.sleep(.3)


def bundle_offsets(log, start, end):
    check(0 <= start < end <= len(log), "invalid GIMP interval")
    confirmed = list(re.finditer(CONFIRM, log))
    saved = list(re.finditer(SAVED, log))
    check(len(confirmed) == len(saved) == 1 and confirmed[0].end() <= start and end <= saved[0].start(),
          "expected one GIMP installation spanning the interval")
    targets = {}
    for match in re.finditer(
        rb"\[exfat-commit\] path=/Applications/\.mxe-(\d+)/Contents/([^\r\n\[]+) "
        rb"size=[1-9]\d* entry_dirty=true durable=true\r?\n", log[start:end]):
        targets.setdefault(match.groups(), match.start())
    check(len(targets) >= 2 and len({tid for tid, _ in targets}) == 1,
          "expected distinct files from one MXE copy")
    return targets.values()


def verify(log, start, end):
    return len(bundle_offsets(log, start, end))


def workload(log, start, end):
    """Prove overlapping writes independently of the Store installation result."""
    unpack = list(re.finditer(firefox_store.UNPACK, log))
    check(len(unpack) == 1 and unpack[0].end() <= start, "expected Inkscape unpack before typing")
    setup = re.search(firefox_store.SETUP, log)
    limit = min(setup.start(), end) if setup else end
    bundle = bundle_offsets(log, start, limit)
    package = firefox_store.package_offsets(log[start:limit])
    check(min(bundle) < max(package) and min(package) < max(bundle),
          "GIMP and Inkscape writes were sequential during typing")
    gimp, inkscape = len(bundle), len(package)
    print("Distinct GIMP and Inkscape targets during typing", gimp, inkscape, flush=True)
    return gimp, inkscape
