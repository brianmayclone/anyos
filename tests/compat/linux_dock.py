#!/usr/bin/env python3
"""Check an unbundled X11 client's live Dock artwork on the default desktop."""
from pathlib import Path
import subprocess
import tempfile
import time

from linux_gui import HERE, boot, check, parser, stage
from qmp_mouse import pointer


def prepare(root, opt):
    subprocess.run(["cc", "-O2", HERE / "linux_dock.c", "-lxcb", "-o", opt / "docktest"],
                   check=True)


def measure(guest, name, color, tall, zoom):
    # Sample actual screen pixels after the hover animation settles.
    # A pointer can obscure the middle of the magnified icon.
    path = guest.log.with_suffix(".ppm")
    time.sleep(.65)
    try:
        for _ in range(40):
            guest.send(f'screendump "{path}"')
            data = path.read_bytes()
            header = b"P6\n1024 768\n255\n"
            check(data.startswith(header), "unexpected screen geometry")
            start = len(header) + 620 * 1024 * 3
            points = []
            while (at := data.find(color, start)) >= 0:
                pixel, offset = divmod(at - len(header), 3)
                if not offset:
                    points.append(divmod(pixel, 1024))
                start = at + 1
            if len(points) > 200:
                break
            time.sleep(.25)
        guest.screenshot(name)
        check(len(points) > 200, f"missing {name} icon")
        ys, xs = zip(*points)
        width = max(xs) - min(xs) + 1
        height = max(ys) - min(ys) + 1
        long, short = (height, width) if tall else (width, height)
        check(abs(long - short * 3) <= 4, f"stretched {name} icon")
        check((long > 56) == zoom, f"incorrect {name} magnification")
        center = ((min(xs) + max(xs)) // 2, (min(ys) + max(ys)) // 2)
        print(name, width, height, center, flush=True)
        return center
    finally:
        path.unlink(missing_ok=True)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(exist_ok=True, parents=True)
    disk = args.image or stage(args, prepare)
    if not args.image:
        with boot(args, disk, install=True) as guest:
            guest.command("lxe apt install -y base-files libc-bin coreutils libxcb1", 900)
            guest.command("sync")

    wide = bytes.fromhex("ca19f5")
    tall = bytes.fromhex("27de79")
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            guest.enter("lxe gui /opt/docktest")
            guest.wait(rb"first_present tid=\d+ win=\d+ size=306x144", 60)
            base = measure(guest, "wide", wide, False, False)
            mouse(base)
            enlarged = measure(guest, "wide-zoom", wide, False, True)
            guest.key("spc")
            changed = measure(guest, "tall-zoom", tall, True, True)
            mouse((32, 32))
            restored = measure(guest, "tall", tall, True, False)
            for before, after in ((base, restored), (enlarged, changed)):
                check(all(abs(a - b) <= 2 for a, b in zip(before, after)), "off-center icon")
            guest.key("spc")
            guest.wait(guest.done, 30)
    print("LXE Dock icon changes and aspect ratios PASS")


if __name__ == "__main__":
    main()
