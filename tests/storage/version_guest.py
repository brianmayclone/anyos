"""File versions in a guest: loss of power under load, and a full disk (#3203).

  version_guest.py cuts --base BASE --kernel FLAT --output DIR
  version_guest.py full --base BASE --kernel FLAT --output DIR
  version_guest.py speed --base BASE --kernel FLAT --output DIR
  version_guest.py open --base BASE --kernel FLAT --output DIR

`cuts` logs every write of one run with QEMU. Each cut builds the disk as it
could have been at that moment, for a simple drive and for one that sorts its
cache, and looks at it before any mount:
  - a file saved by rename is whole and not older than the last sync
  - every version is one whole generation of its file
  - no cluster has two owners, and none in use is marked free

`open` has files open and mapped while they change or go into an update copy.

`speed` replaces files with versions and twice without, within one start, so
the load of the host meets all. The two without versions are compared as well:
they tell how sure the result can be. The disk of the test does not wait for
flushes. With --output on a memory disk no other work on the disk disturbs it.
Two names of one file after an interrupted rename are #2445 and are counted.
"""
import argparse
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from linux_power_cut import FLUSH, FUA, Log, Volume, fsck, system_partition  # noqa: E402

MARK, EACH = 0x33524556, 4
FOLDER = ["Users", "root", "Versions3203"]
STORE = ".anyos-versions"


def size_of(generation):
    return (1 + generation * 37 % 60) * 512


class Look(Volume):
    def __init__(self, disk):
        super().__init__(disk)
        raw = self.data(self.root_chain())
        at = next(i for i in range(0, len(raw), 32) if raw[i] == 0x81)
        first, length = struct.unpack_from("<IQ", raw, at + 20)
        self.used = self.data(self.chain(first, length, False))
        self.owners, self.bad, self.twins, self.versions = {}, [], 0, 0

    def root_chain(self):
        clusters, first = [], self.root
        while 2 <= first < 0xfffffff7:
            clusters.append(first)
            first = struct.unpack("<I", self.read(self.fat * 512 + first * 4, 4))[0]
        return clusters

    def content(self, name, entry):
        """(owner, generation) of a whole file, None for an empty one"""
        first, size, valid, contiguous = entry
        if not size:
            return None
        try:
            clusters = self.chain(first, size, contiguous)
        except ValueError as error:
            self.bad.append(f"CHAIN {name}: {error}")
            return False
        for c in clusters:
            if not self.used[(c - 2) // 8] >> (c - 2) % 8 & 1:
                self.bad.append(f"FREE {name}: cluster {c}")
                return False
            other = self.owners.setdefault(c, name)
            if other != name:
                if {other.removesuffix(".new").removesuffix("~")} == {name.removesuffix(".new").removesuffix("~")}:
                    self.twins += 1
                    break
                self.bad.append(f"SHARED cluster {c}: {other} and {name}")
                return False
        data = self.data(clusters)[:min(size, valid)]
        marks = {struct.unpack_from("<3I", data, at) for at in range(0, len(data) - 15, 512)}
        if len(marks) != 1:
            return False
        mark, owner, generation = marks.pop()
        whole = mark == MARK and valid == size == size_of(generation)
        return (owner, generation) if whole else False

    def check(self, synced):
        folder = self.walk(FOLDER)
        if folder is None:
            if synced:
                self.bad.append("LOST folder")
            return
        for name, entry in folder.items():
            got = self.content(name, entry)
            # Emptying and writing again are two changes, as they always were.
            if name.startswith("ren") and name.endswith(".txt"):
                if not got:
                    self.bad.append(f"HALF {name}")
                elif got[1] < synced or got[0] != int(name[3:-4]):
                    self.bad.append(f"OLD {name}: {got}, synced {synced}")
        for owner in range(EACH) if synced else ():
            if f"ren{owner}.txt" not in folder:
                self.bad.append(f"LOST ren{owner}.txt")
        for part in range(16):
            for name, entry in (self.walk([STORE, f"{part:x}"]) or {}).items():
                self.versions += 1
                if not self.content(name, entry):
                    self.bad.append(f"VERSION {name} is not whole")


def replay(volume, start, log, cuts, seed, checks=5):
    rng, log, failed = random.Random(seed), Log(log), []
    entries = [(at - start, size, flags, place) for at, size, flags, place in log.entries]
    told = []  # per entry: the highest generation that was written up to it
    highest = 0
    for entry in log.entries:
        for at in range(0, entry[1], 512) if 512 <= entry[1] <= 1 << 20 else ():
            log.file.seek(entry[3] + at)
            mark, _, generation = struct.unpack("<3I", log.file.read(12))
            if mark == MARK:
                highest = max(highest, generation)
        told.append(highest)
    begin = next(i for i, n in enumerate(told) if n)
    points = sorted(rng.sample(range(begin + 1, len(entries)), min(cuts, len(entries) - begin - 1)))
    flushes = [i for i, e in enumerate(entries) if e[2] & FLUSH]
    print(f"{len(entries) - begin} writes and flushes under load, {highest} generations", flush=True)
    end, applied, twins, most = volume.stat().st_size, 0, 0, 0
    with volume.open("r+b", buffering=0) as disk:
        def put(entry, undo=None):
            if not entry[1] or not 0 <= entry[0] < end:
                return
            if undo is not None:
                disk.seek(entry[0])
                undo.append((entry[0], disk.read(entry[1])))
            data = log.data(entry)
            disk.seek(entry[0])
            disk.write(data)
        for number, point in enumerate(points):
            safe = max((i for i in flushes if i < point), default=begin)
            while applied <= safe:
                put(entries[applied])
                applied += 1
            undo, sorting = [], number % 2
            for entry in entries[applied:point]:
                if not sorting or entry[2] & FUA or rng.random() < .5:
                    put(entry, undo)
            look = Look(disk)
            look.check(max(0, told[point - 1] - 1))
            if number % max(1, len(points) // checks) == 0 and not look.twins:
                # A file that was growing can have clusters behind its end.
                look.bad += [line for line in fsck(volume) if "more clusters are allocated" not in line]
            twins += bool(look.twins)
            most = max(most, look.versions)
            if look.bad:
                failed.append(f"cut {number} at {point} ({'sorting' if sorting else 'simple'}): " + "; ".join(look.bad[:3]))
            for at, data in reversed(undo):
                disk.seek(at)
                disk.write(data)
    print(f"{len(points)} cuts, {len(failed)} with damage, up to {most} versions, {twins} with two names of one file (#2445)", flush=True)
    return failed


def prepare(args):
    from common_base import overlay
    from guest_probe import build_probe
    from overlay_files import inject_esp_kernel
    base = args.base.resolve(strict=True)
    args.kernel, args.output = args.kernel.resolve(strict=True), args.output.resolve()
    args.output.mkdir(parents=True)
    os.environ.update(CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="4")
    tool = build_probe(args.output, base / "buildsystem/anyelf", Path(__file__).with_suffix(".rs"), "versionguest")
    disk = args.output / "guest.qcow2"
    files = [(tool, "/System/bin/versionguest"), (args.kernel, "/System/kernel.bin")]
    if args.mode == "open":
        mapper = args.output / "linux_map_changes"
        subprocess.run(["cc", "-static", "-O2", "-Wall", "-Werror", "-o", mapper, ROOT / "tests/compat/linux_map_changes.c"], check=True)
        files.append((mapper, "/System/var/lxe/rootfs/opt/linux_map_changes"))
    overlay(base, disk, files)
    inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel)
    args.persistent_overlay = True
    return disk


def run_simple(args, disk):
    from linux_gui import boot
    with boot(args, disk, fresh=True, online=False) as guest:
        out = guest.command("versionguest " + args.mode, timeout=1500, expected_status=0)
    lines = [line.decode(errors="replace").strip() for line in out.splitlines() if b"VG3203" in line]
    print("\n".join(lines))
    if not lines or lines[-1] != f"VG3203 {args.mode.upper()}_OK":
        raise SystemExit(args.mode + " failed")


def run_speed(args, disk):
    from linux_gui import boot
    from statistics import median
    with boot(args, disk, fresh=True, online=False) as guest:
        out = guest.command(f"versionguest speed {args.rounds}", timeout=2200, expected_status=0)
    if b"VG3203 SPEED_OK" not in out:
        raise SystemExit("the speed check did not end")
    times = {}
    for line in out.splitlines():
        if line.startswith(b"VG3203 TIME "):
            name, turn, on, ms = line.decode().split()[2:]
            times.setdefault(name, {}).setdefault(int(turn), {})[int(on)] = max(1, int(ms))
    slow, unsure = [], []
    draw = random.Random(1)

    def compare(ratios):
        # How far the median moves when the rounds are drawn again
        again = sorted(median(draw.choices(ratios, k=len(ratios))) for _ in range(4000))
        return median(ratios), again[100], again[-101]
    for name, rounds in times.items():
        middle, low, high = compare([(t[0] * t[2]) ** .5 / t[1] for t in rounds.values()])
        same = compare([t[0] / t[2] for t in rounds.values()])
        print(f"{name}: {middle:.3f} of the throughput without versions (95 %: {low:.3f} to {high:.3f}), "
              f"{[median(t[turn] for t in rounds.values()) for turn in (0, 1, 2)]} ms, {len(rounds)} rounds; "
              f"twice without: {same[0]:.3f} ({same[1]:.3f} to {same[2]:.3f})", flush=True)
        if high < .97:
            slow.append(name)
        elif low < .97:
            unsure.append(name)
    if slow:
        raise SystemExit("more than 3 % slower: " + ", ".join(slow))
    if unsure:
        raise SystemExit("the load of the host allows no sure answer for: " + ", ".join(unsure))


def run_cuts(args, disk):
    from linux_gui import boot
    image, log = args.output / "before.img", args.output / "writes.log"
    subprocess.run(["qemu-img", "convert", "-O", "raw", disk, image], check=True)
    log.touch()

    def adjust(cmd):
        at = next(i for i, part in enumerate(cmd) if part.startswith("if=none,id=os"))
        node = {"driver": "blklogwrites", "node-name": "os", "file": {
                    "driver": "qcow2", "cache": {"no-flush": True},
                    "file": {"driver": "file", "filename": str(disk), "cache": {"no-flush": True}}},
                "log": {"driver": "file", "filename": str(log), "cache": {"no-flush": True}}}
        return cmd[:at - 1] + ["-blockdev", json.dumps(node)] + cmd[at + 1:]
    args.adjust_qemu = adjust
    with boot(args, disk, fresh=True, online=False) as guest:
        out = guest.command(f"versionguest load {args.seconds}", timeout=args.seconds * 4 + 720, expected_status=0)
        print(next(line for line in out.splitlines() if b"LOAD_OK" in line).decode(), flush=True)
        try:
            guest.send("quit")
        except (OSError, RuntimeError):
            pass
        guest.process.wait(60)
    start = system_partition(image)
    try:
        failed = replay(image, start, log, args.cuts, args.seed)
    finally:
        if not args.keep:
            image.unlink()
            log.unlink()
    if failed:
        raise SystemExit("\n".join(failed[:12]))
    print("Losses of power with file versions passed")


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("mode", choices=["cuts", "full", "open", "speed"])
    for option in ("base", "kernel", "output"):
        cli.add_argument("--" + option, type=Path, required=True)
    cli.add_argument("--cuts", type=int, default=300)
    cli.add_argument("--rounds", type=int, default=150)
    cli.add_argument("--seconds", type=int, default=15)
    cli.add_argument("--seed", type=int, default=1)
    cli.add_argument("--keep", action="store_true")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    args = cli.parse_args()
    disk = prepare(args)
    try:
        {"cuts": run_cuts, "full": run_simple, "open": run_simple, "speed": run_speed}[args.mode](args, disk)
    finally:
        if not args.keep:
            disk.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
