"""Replay a single atomic replacement on an isolated exFAT fixture, without modifying the input.

Example (partition-only raw image, full disk blklogwrites log, byte offset):
  python3 tests/storage/version_cuts.py before.img writes.log /Users/me/cuts/a \
      old.bin new.bin --start 1048576 --require-version

Use an empty history store and a dedicated folder without links. For a full
version the only stored file must be the old bytes. This checks ordered sector
prefixes before mount recovery. With --reorder also test each sector reaching
disk ahead of other pending writes. This is not exhaustive cache reordering.
Deltas and unrelated trees are outside this fixture.
"""
import argparse
from contextlib import closing, ExitStack
import mmap
from pathlib import Path, PurePosixPath
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from linux_power_cut import DISCARD, FLUSH, FUA, Log, Volume


def require(ok, message):
    if not ok:
        raise ValueError(message)


class Snapshot(Volume):
    """Check the target folder and version store against the allocation map."""
    def __init__(self, disk):
        super().__init__(disk)
        require(disk[108] == 9 and disk[109] <= 16, "unsupported sector or cluster size")
        require((self.count * self.size + self.heap * 512) <= len(disk), "short volume")
        self.owners = {}
        root = []
        cluster = self.root
        while cluster < 0xfffffff8:
            require(2 <= cluster < self.count + 2 and cluster not in root, "broken root chain")
            root.append(cluster)
            cluster = struct.unpack_from("<I", disk, self.fat * 512 + cluster * 4)[0]
        raw = self.data(root)
        maps = [struct.unpack_from("<IQ", raw, i + 20) for i in range(0, len(raw), 32)
                if raw[i] == 0x81]
        require(len(maps) == 1, "expected one allocation bitmap")
        first, length = maps[0]
        require(length >= (self.count + 7) // 8, "short bitmap")
        self.bitmap = self.stream(first, length, False)
        self.claim(self.bitmap, "bitmap")
        self.claim(root, "/")
        self.root_entries = self.entries(raw)

    def stream(self, first, length, contiguous):
        require(length <= self.size * self.count, "stream too long")
        return self.chain(first, length, contiguous)

    def claim(self, chain, name):
        for c in chain:
            index, bit = divmod(c - 2, 8)
            block, offset = divmod(index, self.size)
            at = self.heap * 512 + (self.bitmap[block] - 2) * self.size + offset
            require(self.file[at] & (1 << bit), f"{name}: cluster {c} marked free")
            if c in self.owners:
                raise ValueError(f"cluster {c} shared by {name} and {self.owners[c]}")
            self.owners[c] = name

    @staticmethod
    def entries(raw):
        # Volume.folder skips bad checksums and collapses duplicate names.
        result = {}
        pos = 0
        while pos < len(raw) and raw[pos]:
            if raw[pos] != 0x85:
                pos += 32
                continue
            end = pos + 32 * (raw[pos + 1] + 1)
            item = raw[pos:end]
            pos = end
            require(len(item) >= 96 and end <= len(raw) and item[32] == 0xc0, "bad entry")
            total = 0
            for b in item[:2] + item[4:]:
                total = ((total >> 1 | total << 15) + b) & 0xffff
            require(total == int.from_bytes(item[2:4], "little"), "bad entry checksum")
            units = b"".join(item[i+2:i+32] for i in range(64, len(item), 32) if item[i] == 0xc1)
            name = units[:item[35] * 2].decode("utf-16le")
            require(name and name not in result, f"invalid or duplicate name {name}")
            valid, _, first, length = struct.unpack_from("<QIIQ", item, 40)
            require(valid <= length, f"{name}: bad valid length")
            result[name] = (first, length, bool(item[33] & 2), bool(item[4] & 16), valid)
        return result

    def files(self, entries, folder, wanted):
        for name, (first, size, contiguous, directory, valid) in entries.items():
            path = folder / name
            if not (path in wanted.parents or path.parent == wanted.parent
                    or path.parts[1] == ".anyos-versions"):
                continue
            chain = self.stream(first, size, contiguous)
            self.claim(chain, path)
            if directory:
                yield from self.files(self.entries(self.data(chain)), path, wanted)
            elif path == wanted or path.parts[1] == ".anyos-versions":
                require(valid == size, f"{path}: incomplete data")
                yield path, self.data(chain)[:size]

    def inspect(self, target, old, new):
        original, versions = None, []
        for path, data in self.files(self.root_entries, PurePosixPath("/"), target):
            if path == target:
                original = data
            else:
                versions.append(data)
        require(original in (old, new), "original is missing or has mixed content")
        require(not versions or versions == [old], "unexpected version content or count")
        return original == new, bool(versions)


def replay(image, log_path, target, old, new, start=0, require_version=False, reorder=False):
    target = PurePosixPath(target)
    require(target.is_absolute() and ".." not in target.parts and len(target.parts) >= 3,
            "use an absolute path in a dedicated subfolder")
    require(old != new and start >= 0 and start % 512 == 0, "invalid samples or partition offset")
    log = Log(log_path)
    with closing(log.file), image.open("rb") as src, ExitStack() as stack:
        def mapping():
            return stack.enter_context(mmap.mmap(src.fileno(), 0, access=mmap.ACCESS_COPY))

        disk = mapping()
        require(log.sector == 512, "expected 512-byte log sectors")
        require(Snapshot(disk).inspect(target, old, new) == (False, False), "unexpected initial state")
        # A second private mapping contains only completed barriers and FUA.
        # Probe one pending sector at a time against that durable prefix.
        durable = mapping() if reorder else None
        changed = saved = False
        sectors = flushes = 0
        pending = set()
        for index, (at, length, flags, offset) in enumerate(log.entries):
            require(not flags & DISCARD, "discard is not modelled")
            flushes += bool(flags & FLUSH)
            if reorder and flags & FLUSH:
                for pos in pending:
                    durable[pos:pos+512] = disk[pos:pos+512]
                pending.clear()
            log.file.seek(offset)
            for relative in range(at - start, at - start + length, 512):
                data = log.file.read(512)
                require(len(data) == 512, "truncated write")
                if not 0 <= relative < len(disk):
                    continue
                disk[relative:relative+512] = data
                sectors += 1
                try:
                    changed, saved = Snapshot(disk).inspect(target, old, new)
                    if reorder:
                        previous = durable[relative:relative+512]
                        durable[relative:relative+512] = data
                        Snapshot(durable).inspect(target, old, new)
                        if flags & FUA:
                            pending.discard(relative)
                        else:
                            durable[relative:relative+512] = previous
                            pending.add(relative)
                except ValueError as exc:
                    raise ValueError(f"cut {sectors}, entry {index}, sector {relative // 512}: {exc}") from exc
        require(changed, "new content never committed at end")
        require(saved or not require_version, "missing final version")
        return sectors + 1, flushes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("partition", type=Path)
    parser.add_argument("log", type=Path)
    parser.add_argument("target")
    parser.add_argument("old", type=Path)
    parser.add_argument("new", type=Path)
    parser.add_argument("--start", type=int, default=0, help="byte offset of the partition in the log")
    parser.add_argument("--require-version", action="store_true")
    parser.add_argument("--reorder", action="store_true")
    args = parser.parse_args()
    cuts, flushes = replay(args.partition, args.log, args.target, args.old.read_bytes(),
                           args.new.read_bytes(), args.start, args.require_version, args.reorder)
    print(f"PASS {cuts} ordered states, {flushes} flushes")


if __name__ == "__main__":
    main()
