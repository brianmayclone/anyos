#!/usr/bin/env python3
"""Cut the power of a VM at many moments while Linux programs write.

QEMU logs every write and flush of one run. Each cut then builds the disk as it
could have been at that moment: all up to a flush, and of the later writes
either all until the cut (a simple drive) or any part of them (a drive that
sorts its cache). On each such disk
  - data that was synced is there, and a replaced file is the old or the new one
  - no file shows data of another or a deleted file
  - no cluster belongs to two files, and fsck.exfat finds no damage
Lost files, missing ends and lost space are fine without fsync.
"""
import argparse
import json
from pathlib import Path
import random
import struct
import subprocess
import time

from linux_gui import HERE, boot, check, parser, stage

FOLDER = "/var/tmp/power"
WITHIN = ["System", "var", "lxe", "rootfs", "var", "tmp", "power"]
MARK, PARTS = 0x54554350, 800
FLUSH, FUA, DISCARD = 1, 2, 4


class Volume:
    """Just enough of exFAT to look at a folder."""
    def __init__(self, file):
        self.file = file
        boot = self.read(0, 512)
        check(boot[3:11] == b"EXFAT   ", "no exFAT volume")
        self.fat, _, self.heap, self.count, self.root = struct.unpack_from("<5I", boot, 80)
        self.size = 512 << boot[109]

    def read(self, at, size):
        self.file.seek(at)
        return self.file.read(size)

    def chain(self, first, size, contiguous):
        need = -(-size // self.size)
        cluster, out = first, []
        while len(out) < need:
            if not 2 <= cluster < self.count + 2:
                raise ValueError(f"cluster {cluster:#x} out of range")
            out.append(cluster)
            if contiguous:
                cluster += 1
            else:
                cluster = struct.unpack("<I", self.read(self.fat * 512 + cluster * 4, 4))[0]
        return out

    def data(self, clusters):
        return b"".join(self.read(self.heap * 512 + (c - 2) * self.size, self.size) for c in clusters)

    def folder(self, clusters):
        """name -> (first, size, valid, contiguous)"""
        raw, at, found = self.data(clusters), 0, {}
        while at < len(raw) and raw[at]:
            if raw[at] != 0x85:
                at += 32
                continue
            n = raw[at + 1]
            entry = raw[at:at + 32 * (n + 1)]
            total = 0
            for i, byte in enumerate(entry):
                if i not in (2, 3):
                    total = ((total >> 1 | total << 15) + byte) & 0xffff
            at += 32
            if total != struct.unpack_from("<H", entry, 2)[0] or entry[32] != 0xc0:
                continue
            name = b"".join(entry[i + 2:i + 32] for i in range(64, len(entry), 32) if entry[i] == 0xc1)
            valid, _, first, size = struct.unpack_from("<QIIQ", entry, 40)
            found[name.decode("utf-16le", "replace")[:entry[35]]] = (first, size, valid, bool(entry[33] & 2))
            at += 32 * n
        return found

    def walk(self, names):
        clusters, first = [], self.root
        while 2 <= first < 0xfffffff7:
            clusters.append(first)
            first = struct.unpack("<I", self.read(self.fat * 512 + first * 4, 4))[0]
        here = self.folder(clusters)
        for name in names:
            match = {k.lower(): v for k, v in here.items()}.get(name.lower())
            if not match:
                return None
            here = self.folder(self.chain(match[0], match[1], match[3]))
        return here


class Log:
    """What `blklogwrites` of QEMU wrote (the format of dm-log-writes)."""
    def __init__(self, path):
        self.file = path.open("rb")
        magic, version, count, self.sector = struct.unpack("<QQQI", self.file.read(28))
        check(magic == 0x6a736677736872 and version == 1, "unknown log of writes")
        self.entries, at = [], self.sector
        for _ in range(count):
            self.file.seek(at)
            sector, length, flags, extra = struct.unpack("<4Q", self.file.read(32))
            size = 0 if flags & DISCARD else length * self.sector
            self.entries.append((sector * self.sector, size, flags, at + self.sector))
            at += self.sector + size

    def data(self, entry):
        self.file.seek(entry[3])
        return self.file.read(entry[1])


def look(volume, told):
    """What is wrong with the files of linux_power_cut."""
    bad, seen, count = [], {}, [0, 0, 0]
    try:
        folder = volume.walk(WITHIN)
        small = volume.walk(WITHIN + ["small"])
    except ValueError as error:
        return [f"FOLDER {error}"], count
    if folder is None:
        return ["the folder is gone"], count
    files = [(name, None, entry) for name, entry in folder.items() if name in ("replaced", "appended")]
    files += [(name, int(name, 16), entry) for name, entry in (small or {}).items()]
    names = {name for name, _, _ in files}
    if told[0] > 1 and "replaced" not in names:
        bad.append("LOST replaced")
    for name, number, (first, size, valid, contiguous) in files:
        try:
            clusters = volume.chain(first, size, contiguous) if size else []
        except ValueError as error:
            bad.append(f"CHAIN {name}: {error}")
            continue
        for cluster in clusters:
            if seen.setdefault(cluster, name) != name:
                bad.append(f"SHARED cluster {cluster}: {seen[cluster]} and {name}")
                break
        data = volume.data(clusters)[:min(size, valid)]
        want = {"replaced": 1, "appended": 2}.get(name, number)
        own, gens = 0, set()
        for at in range(0, len(data), 512):
            part = data[at:at + 512]
            if not any(part):
                # The load never writes zeros. Nobody wrote this place, which
                # on a used disk still has the data of a deleted file.
                bad.append(f"STALE {name} at {at} of {len(data)}")
                break
            mark, owner, gen, _ = struct.unpack_from("<4I", part.ljust(16, b"\0"))
            if mark != MARK or owner != want:
                bad.append(f"FOREIGN {name} at {at}: " + (f"data of {owner:#x}" if mark == MARK else part[:8].hex()))
                break
            own += len(part)
            gens.add(gen)
        if name == "replaced":
            gen = max(gens, default=0)
            if len(gens) != 1 or own != size or size != (1 + gen * 37 % 200) * 512 or gen < told[0] - 1:
                bad.append(f"REPLACED generations {sorted(gens)[:4]} of {told[0]}, {own} of {size} bytes")
        elif name == "appended":
            if own < told[1] * 1536:
                bad.append(f"APPENDED {own} of {told[1] * 1536} bytes")
        else:
            count[0 if own == (1 + (number * 13 & 0xffffffff) % 60 if number % 50 else PARTS) * 512 else 1 if own else 2] += 1
    return bad, count


def fsck(volume):
    out = subprocess.run(["fsck.exfat", "-n", volume], capture_output=True, text=True)
    return [line for line in (out.stdout + out.stderr).splitlines() if "ERROR" in line]


def system_partition(image):
    """Replace the image of a disk by that of its system partition. Gives the start."""
    part = json.loads(subprocess.check_output(["sfdisk", "--json", image]))["partitiontable"]["partitions"][1]
    volume = image.with_suffix(".volume")
    subprocess.run(["dd", f"if={image}", f"of={volume}", "bs=4M", "iflag=skip_bytes,count_bytes",
                    f"skip={part['start'] * 512}", f"count={part['size'] * 512}", "conv=sparse", "status=none"], check=True)
    volume.replace(image)
    return part["start"] * 512


def replay(volume, start, log, cuts, seed, checks=6):
    """Cut the power `cuts` times and return what was wrong."""
    rng, log, failed = random.Random(seed), Log(log), []
    # Only moments with the load at work: after the sync that ends the filling.
    begin = next((i for i, e in enumerate(log.entries) if e[1] >= 512 and
                  struct.unpack_from("<2I", log.data(e)) == (MARK, 1)), None)
    check(begin is not None, "the load did not write")
    writes = len(log.entries)
    points = sorted(rng.sample(range(begin + 1, writes), min(cuts, writes - begin - 1)))
    flushes = [i for i, e in enumerate(log.entries) if e[2] & FLUSH]
    print(f"{writes - begin} writes and flushes under load, {sum(i >= begin for i in flushes)} flushes", flush=True)
    end, scanned = volume.stat().st_size, begin
    with volume.open("r+b") as disk:
        def put(entry, data, undo=None):
            if not 0 <= entry[0] < end:
                return
            disk.seek(entry[0])
            if undo is not None:
                undo.append((entry, disk.read(entry[1])))
                disk.seek(entry[0])
            disk.write(data)
        applied, told, kinds = 0, [0, 0], {}
        for number, point in enumerate(points):
            safe = max((i for i in flushes if i < point), default=begin)
            while applied <= safe:
                at, *rest = log.entries[applied]
                entry = (at - start, *rest)
                if entry[1]:
                    put(entry, log.data(entry))
                applied += 1
            # Who writes generation n has the sync of n - 1 behind it.
            for i in range(scanned, point):
                entry = log.entries[i]
                for at in range(0, min(entry[1], 1 << 20), 512) if entry[1] else ():
                    log.file.seek(entry[3] + at)
                    mark, owner, gen = struct.unpack("<3I", log.file.read(12))
                    if mark == MARK and owner in (1, 2):
                        told[owner - 1] = max(told[owner - 1], gen)
            scanned = point
            sorting = number % 2
            undo = []
            for i in range(applied, point):
                at, *rest = log.entries[i]
                entry = (at - start, *rest)
                if entry[1] and (not sorting or entry[2] & FUA or rng.random() < .5):
                    put(entry, log.data(entry), undo)
            disk.flush()
            bad, count = look(Volume(disk), told)
            if number % max(1, len(points) // checks) == 0:
                bad += fsck(volume)
            for kind in {b.split()[0] for b in bad}:
                key = (kind, "sorting" if sorting else "simple")
                kinds[key] = kinds.get(key, 0) + 1
            if bad:
                failed.append(f"cut {number} at write {point} ({'sorting' if sorting else 'simple'} drive): " + "; ".join(bad[:3]))
            if number % 25 == 0:
                print(f"cut {number}: generation {told[0]}, appended {told[1]}, small files whole/partial/without data {count}", flush=True)
            for entry, data in reversed(undo):
                put(entry, data)
    print(f"{len(points)} cuts, {len(failed)} with damage", {" ".join(k): v for k, v in sorted(kinds.items())}, flush=True)
    return failed


def record(args, disk, seconds):
    """Run the load on `disk` and log its writes. Gives the disk of before."""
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
    args.persistent_overlay, args.adjust_qemu = True, adjust
    with boot(args, disk, fresh=True) as guest:
        guest.open_terminal()
        time.sleep(5)
        guest.enter(f"lxe run /opt/linux_power_cut load {FOLDER}")
        print(guest.wait(rb"CUT filled \d+ MiB", 400).decode(errors="replace")[-20:].strip(), flush=True)
        time.sleep(seconds)
        try:
            guest.send("quit")
        except (OSError, RuntimeError):
            pass
        guest.process.wait(60)
    return image, system_partition(image), log


def prepare(root, opt):
    subprocess.run(["cc", "-O2", "-static", HERE / "linux_power_cut.c", "-o", opt / "linux_power_cut"], check=True)


def options(cli):
    cli.add_argument("--cuts", type=int, default=100)
    cli.add_argument("--seconds", type=int, default=20, help="how long the load writes")
    cli.add_argument("--seed", type=int, default=1)
    return cli


def run(args, disk):
    volume, start, log = record(args, disk, args.seconds)
    try:
        failed = replay(volume, start, log, args.cuts, args.seed)
    finally:
        if not getattr(args, "keep", False):
            volume.unlink()
            log.unlink()
    check(not failed, "\n".join(failed[:12]))
    print("Power cuts with busy Linux programs passed")


def main():
    cli = options(parser())
    cli.description = __doc__
    cli.formatter_class = argparse.RawDescriptionHelpFormatter
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    run(args, stage(args, prepare))


if __name__ == "__main__":
    main()
