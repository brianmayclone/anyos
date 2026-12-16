#!/usr/bin/env python3
"""Exercise AVM downloads inside anyOS. No host filesystems are mounted.

By default fetch just one 4 KiB range beyond the 4 GiB mark from each
publisher. --full linux or --full windows downloads the selected installer
onto an empty 8 GiB exFAT image through the AVM wizard. --verify checks a
completed test image without network access or booting another VM.
"""

import argparse
import hashlib
import tempfile
from pathlib import Path
import re
import struct
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from graphics.avm import open_app, write


# Reference bytes measured independently of the anyOS HTTP implementation.
IMAGES = {
    "linux": ("ubuntu.iso", 6482409472,
              "601e30fbf5d97759367c632e2c33630665039b7e2158fd068403da3ccf1bda1f",
              "da1f06cb2e60fd9a600e51ef35367b488faf46d8ee4660aa961469f93e8111e2"),
    "windows": ("windows.iso", 5091317760,
                "02d8367ced8381869d2c49d8cbf2d81376d60f9ce385c1843a152089673779a7",
                "d1c011bf28beb47d3e961197d1bba69f342d911d2b1dc69b5744d080e132d3d1"),
}


def verify(image, kind):
    """Independently follow the file on the fresh, single-file test volume."""
    assert image.is_file()
    subprocess.run(["fsck.exfat", "-n", image], check=True)
    name, size, expected, _ = IMAGES[kind]
    with image.open("rb") as f:
        boot = f.read(512)
        assert boot[3:11] == b"EXFAT   "
        sector = 1 << boot[108]
        cluster = sector << boot[109]
        fat, length, heap, count, root = struct.unpack_from("<5I", boot, 80)
        assert 512 <= sector <= 4096 and cluster <= 32 << 20
        assert (count + 2) * 4 <= length * sector

        def read(index):
            assert 2 <= index < count + 2
            f.seek(heap * sector + (index - 2) * cluster)
            data = f.read(cluster)
            assert len(data) == cluster
            return data

        directory = read(root)
        entries = [i for i in range(0, len(directory), 32) if directory[i] == 0x85]
        assert len(entries) == 1, "unexpected file count or leftover staging folder"
        start = entries[0] + 32
        stream = directory[start:start + 32]
        assert stream[0] == 0xc0 and directory[start + 32] == 0xc1
        raw = directory[start + 34:start + 34 + stream[3] * 2]
        assert raw.decode("utf-16-le") == name
        first, total = struct.unpack_from("<IQ", stream, 20)
        assert total == size == struct.unpack_from("<Q", stream, 8)[0]
        f.seek(fat * sector)
        table = f.read((count + 2) * 4)
        index = first
        left = total
        digest = hashlib.sha256()
        while left:
            buf = read(index)[:left]
            digest.update(buf)
            left -= len(buf)
            index = index + 1 if stream[1] & 2 else struct.unpack_from("<I", table, index * 4)[0]
        assert digest.hexdigest() == expected
        print(name, total, digest.hexdigest(), "PASS")


def probe(args):
    with desktop(args, network=True) as (guest, _):
        for kind, (_, _, _, expected) in IMAGES.items():
            guest.enter(f"avmfetch {kind} --probe")
            result = guest.wait(rb"AVMFETCH (?:ERROR .+|DONE)", 120)
            assert expected in result.decode(errors="ignore").replace(", ", ""), result[-400:]
            time.sleep(.8)
        guest.screenshot("probe")
        print("PASS both installer sources beyond 4 GiB")


def transfer(args, image, kind, checkpoint=None):
    """Stop at a durable checkpoint, cancel a resumed transfer or finish it."""
    drives = [f"if=none,id=data,format=raw,file={image}"]
    with desktop(args, network=True, memory_mib=3072, extra_drives=drives,
                 extra_devices=["ide-hd,drive=data,bus=ahci0.1"]) as (guest, mouse):
        open_app(guest)
        mouse.drag(230 if kind == "linux" else 510, 515)
        mouse.drag(469, 426)
        name, size, _, _ = IMAGES[kind]
        for y, value in [(364, "/Volumes/disk1"), (444, name)]:
            mouse.drag(465, y)
            guest.key("ctrl-a")
            write(guest, value)
        guest.screenshot("ready")
        mouse.drag(832, 623)
        if checkpoint == "resume":
            result = guest.wait(rb"AVMFETCH VERIFY \d+", 30)
            assert int(result.rsplit(b" ", 1)[1]) >= 64 << 20
        milestone = -1
        last = -1
        while True:
            result = guest.wait(rb"AVMFETCH (?:ERROR .+|DONE|PROGRESS \d+ \d+)", 180)
            if b"AVMFETCH DONE" in result:
                break
            match = re.search(rb"AVMFETCH PROGRESS (\d+) (\d+)", result)
            assert match, result[-250:]
            done, total = map(int, match.groups())
            assert last < done <= total == size
            last = done
            if checkpoint == "stop" and done >= 64 << 20:
                guest.screenshot("interrupted")
                guest.send("stop")
                return
            if checkpoint == "resume" and done >= 76 << 20:
                mouse.drag(667, 621)
                result = guest.wait(rb"avmmanager: Fetch exited 1", 60)
                assert b"Download cancelled." in result
                time.sleep(.8)
                guest.screenshot("cancelled")
                return
            if (done >> 30) > milestone:
                milestone = done >> 30
                print(done, total, flush=True)
                guest.screenshot(f"progress-{milestone}")
        guest.wait(rb"avmmanager: Fetch exited 0", 60)
        time.sleep(1)
        guest.screenshot("attached")
        guest.send("stop")


def create_volume(image):
    with image.open("xb") as f:
        f.truncate(8 << 30)
    subprocess.run(["mkfs.exfat", "-L", "AVM", image], check=True)


def restart(args):
    with tempfile.TemporaryDirectory() as work:
        image = Path(work) / "resume.img"
        create_volume(image)
        base = args.output.resolve()
        for step in ("stop", "resume"):
            args.output = base / step
            transfer(args, image, "linux", step)
            result = subprocess.check_output(["fsck.exfat", "-n", image], text=True)
            assert ("directories 2, files 2" if step == "stop"
                    else "directories 1, files 0") in result, result
    print("PASS clean partial file after reboot, verified resume and cancellation")


def download(args, kind):
    args.output.mkdir(exist_ok=True, parents=True)
    image = args.output.resolve() / "data.img"
    create_volume(image)
    transfer(args, image, kind)
    verify(image, kind)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    options(p, "build/diagnose/avm-media-test")
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--full", choices=IMAGES)
    mode.add_argument("--restart", action="store_true")
    p.add_argument("--verify", type=Path)
    args = p.parse_args()
    if args.verify:
        if not args.full:
            p.error("--verify needs --full linux or --full windows")
        verify(args.verify, args.full)
    elif args.restart:
        restart(args)
    elif args.full:
        download(args, args.full)
    else:
        probe(args)
