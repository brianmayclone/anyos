#!/usr/bin/env python3
"""Without the Android system files the Store must not offer an Android app.

Needs a system image and Internet. The Android files, if the image has some, are
moved away on the disposable copy of the disk.
"""
import re

from linux_gui import boot, parser
from run import check

AEGIS = "com.beemdevelopment.aegis"
OPT = "/System/var/lxe/rootfs/opt"
PACKED = "/System/share/axe"


def exercise(guest):
    guest.open_terminal()
    guest.command(f"mkdir -p {OPT}/axe {PACKED}")
    guest.command(f"mv {PACKED} {PACKED}-away")
    guest.command(f"mv {OPT}/axe {OPT}/axe-away")
    guest.command("axe catalog", 240)
    out = guest.command(f"axe install {AEGIS}", 240, expected_status=1)
    check(b"The support for Android apps is missing on this computer." in out, "no clear message")
    row = guest.command(f"grep {AEGIS} /System/axe/store/catalog.tsv")
    # Neither installed nor offered: the columns before the source.
    check(re.search(rb"\t0\t0\tfdroid", row) or re.search(rb" 0 +0 +fdroid", row), "Aegis is still offered")
    print("PASS no Android app is offered without the Android system files")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, args.image.resolve(strict=True), fresh=True, online=True) as guest:
        exercise(guest)
