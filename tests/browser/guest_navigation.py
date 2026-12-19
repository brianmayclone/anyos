#!/usr/bin/env python3
"""Exercise repeated address-bar navigation in a single Surf tab.

This explicitly online check depends on the state of four public sites.
Run the offline worker lifetime regression independently of this check.
"""
import argparse
from pathlib import Path
import re
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from linux_gui import boot
from qmp_mouse import pointer
from run import check

SITES = ("spiegel.de", "heise.de", "bild.de", "youtube.de") * 5


def enter(guest, text):
    keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
    for c in text:
        guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
    guest.key("ret")


def capture(guest, stem):
    path = guest.log.with_suffix(".ppm")
    guest.send(f'screendump "{path}"')
    with Image.open(path) as frame:
        frame.save(path.with_name(stem + ".png"))


def exercise(args):
    qmp = str(args.output / "qmp")
    with boot(args, args.disk, fresh=True, online=True, standard_user=True, qmp=qmp) as guest:
        with pointer(guest, qmp) as mouse:
            guest.open_terminal()
            for index, site in enumerate(SITES):
                print(f"{index + 1}/{len(SITES)} {site}", flush=True)
                if index:
                    mouse((410, 73), "left-down", "left-up")
                    time.sleep(.2)
                    guest.key("ctrl-a")
                prefix = "" if index else "/Applications/Surf.app "
                enter(guest, prefix + "https://" + site)
                for delay, elapsed in [(1, 1), (4, 5), (3, 8)]:
                    time.sleep(delay)
                    capture(guest, f"{index}-{elapsed}")
            time.sleep(12)
            capture(guest, "idle")


def verify(output):
    log = (output / "verify.log").read_bytes()
    check(not re.search(rb"PANIC|EXCEPTION:|failed to spawn .*worker|out of mmap", log),
          "guest fault or worker exhaustion")
    generations = re.findall(rb"nav done: tab=0 status=200 bytes=\d+ gen=(\d+)", log)
    check(list(map(int, generations)) == list(range(1, len(SITES) + 1)),
          "expected one HTTP 200 result per navigation")
    previous = None
    for index in range(len(SITES)):
        with Image.open(output / f"{index}-8.png") as frame:
            # Exclude browser chrome, pointer, scrollbars and desktop clock.
            pixels = frame.crop((94, 125, 920, 632)).resize((96, 64))
            check(len(set(pixels.tobytes())) > 12, f"blank viewport at step {index + 1}")
            check(pixels.tobytes() != previous, f"unchanged viewport at step {index + 1}")
            previous = pixels.tobytes()
    # Optional trace builds report retired stacks independently of the
    # number of starts, which includes workers still serving the last page.
    trace = re.findall(rb"worker stacks released=(\d+) live=(\d+)", log)
    if trace:
        # The network and cached tiles can still progress while an obsolete
        # document monopolises the single JS worker. Check each generation.
        pages = re.split(rb"nav done: tab=0 status=200 bytes=\d+ gen=\d+", log)[1:]
        stalled = [i + 1 for i, page in enumerate(pages) if b"JS worker result(s)" not in page]
        check(not stalled, f"no JS worker results on visits {stalled}")
        released = sum(int(size) for size, _ in trace)
        print(f"Released {released} stack bytes, last reported live count {int(trace[-1][1])}")
    print(f"PASS {len(SITES)} responses and changing viewports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--disk", type=Path, help="boot this private overlay with networking")
    source.add_argument("--verify-only", action="store_true", help="reuse a completed run")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    if args.disk:
        args.output.mkdir(parents=True, exist_ok=True)
        exercise(args)
    verify(args.output)
