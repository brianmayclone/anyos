#!/usr/bin/env python3
"""Exercise LXE setup with an incomplete cached Bookworm index in a disposable VM."""
import argparse
from pathlib import Path
import re
import shutil

from linux_gui import boot, stage
from run import check
from signed_index import sign


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", required=True, type=Path,
                        help="uncompressed bookworm/main/binary-amd64/Packages")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--build", default=Path("build"), type=Path)
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)

    def prepare(root, _opt):
        cache = root / "System/var/lxe/cache/bookworm"
        cache.mkdir(parents=True, exist_ok=True)
        paragraphs = args.packages.read_bytes().split(b"\n\n")
        broken = [p for p in paragraphs if not p.startswith(b"Package: libapt-pkg6.0\n")]
        check(len(broken) + 1 == len(paragraphs), "expected a single libapt-pkg6.0 record")
        lxe = root / "System/bin/lxe"
        program, index = sign(args.output, lxe, b"\n\n".join(broken))
        for source, target in [(program, "/System/bin/lxe"), *index]:
            (root / target[1:]).unlink(missing_ok=True)
            shutil.copy(source, root / target[1:])

    disk = stage(args, prepare)
    with boot(args, disk, online=True, fresh=True) as guest:
        # The first lookup intentionally reports a recoverable error.
        guest.enter("lxe --progress setup")
        log = guest.wait(guest.done, 1800)
        check(b"package 'libapt-pkg6.0' not found" in log, "fixture did not exercise the cache")
        check(log.count(b"refreshing index after incomplete bootstrap") == 1, "expected one refresh")
        check(b"bootstrap complete" in log, "bootstrap did not recover")
        for phase in (b"fetch", b"unpack"):
            check(re.search(rb"LXE-PROGRESS " + phase + rb" [1-9]\d* [1-9]\d*", log),
                  f"missing {phase!r} progress")
        guest.command("lxe run /usr/bin/apt --version")


if __name__ == "__main__":
    main()
