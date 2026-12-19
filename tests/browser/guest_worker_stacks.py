#!/usr/bin/env python3
"""Check Surf worker retirement on a disposable common-base overlay.

Stage worker_stacks.html at /System/wakes.html and optionally replace
/Applications/Surf.app/Surf with the binary under test via common_base.py.
"""
import argparse
from pathlib import Path
import re
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from linux_gui import boot
from run import check


def run(args):
    with boot(args, args.disk, fresh=True, standard_user=True) as guest:
        guest.open_terminal()
        keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
        for c in "/Applications/Surf.app file:///System/wakes.html":
            guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
        guest.key("ret")
        guest.wait(rb"SURF_WAKE_COMPLETE|failed to spawn worker thread|out of mmap", 190)
        time.sleep(2)
        log = guest.log.read_bytes()
        starts = len(re.findall(rb"worker thread started \(stack=8388608 bytes\)", log))
        check(not re.search(rb"failed to spawn worker thread|out of mmap|PANIC|EXCEPTION:", log),
              f"worker exhaustion or fault after {starts} starts")
        check(b"SURF_WAKE_COMPLETE" in log and starts >= 36, f"only {starts} worker starts")
        path = guest.log.with_suffix(".ppm")
        guest.send(f'screendump "{path}"')
        with Image.open(path) as frame:
            frame.save(path.with_suffix(".png"))
            check(frame.getpixel((440, 350)) == (22, 116, 92), "last frame not painted")
        guest.open_terminal()
        # Surf maps all stacks on its main thread. The sixth column of
        # anyOS ps vax reports that thread's page count, in 4 KiB pages.
        output = guest.command("ps vax")
        rows = [line.split() for line in output.splitlines() if line.rstrip().endswith(b" Surf")]
        check(len(rows) == 1 and len(rows[0]) == 9, "Surf page count unavailable")
        pages = int(rows[0][5])
        # Allow ample headroom above the idle 31 MiB working set. Leaking
        # every stack would add at least 288 MiB, even with 4 missed wakes.
        check(0 < pages < 128 * 256, f"Surf retained {pages} pages after {starts} wakes")
        print(f"PASS {starts} worker starts, final paint and {pages} idle pages")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    run(args)
