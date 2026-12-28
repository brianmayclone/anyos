#!/usr/bin/env python3
"""Cut the power at any single write while the folder for Linux programs of an
administrator changes its user. On each such disk the next start has to know
how far the change is: only with every file changed may the folder look as if
the last step were left. Nothing is lost, and no cluster belongs to two files,
except where the next mount puts hard links in order. With such disks and some
others the computer starts, ends the change and has to have all files.
--build has to hold the system to test."""
import json
import random
import struct
import subprocess
import time

from linux_admin_cuts import FILL, STATE, state as files_now
from linux_admin_user import prepare
from linux_gui import boot, parser
from linux_power_cut import FLUSH, FUA, Log, Volume, fsck, system_partition
from run import check

HOME = ["System", "var", "lxe", "rootfs", "home"]
BEFORE, AFTER, CLOSED = 1000, 59999, 0xC100  # rights 0500 of a folder
FOLDER, SYMLINK, LINK = 0x10, 0x400, 0x800


class Owners(Volume):
    def folder(self, clusters):
        """name -> (first, size, contiguous, attributes, uid, gid, mode)"""
        raw, at, found = self.data(clusters), 0, {}
        while at < len(raw) and raw[at]:
            if raw[at] != 0x85:
                at += 32
                continue
            entry = raw[at:at + 32 * (raw[at + 1] + 1)]
            at += len(entry)
            if len(entry) < 96 or entry[32] != 0xc0:
                raise ValueError("damaged entry")
            total = 0
            for i, byte in enumerate(entry):
                if i not in (2, 3):
                    total = ((total >> 1 | total << 15) + byte) & 0xffff
            if total != struct.unpack_from("<H", entry, 2)[0]:
                raise ValueError("wrong checksum")
            name = b"".join(entry[i + 2:i + 32] for i in range(64, len(entry), 32) if entry[i] == 0xc1)
            first, size = struct.unpack_from("<IQ", entry, 52)
            found[name.decode("utf-16le", "replace")[:entry[35]]] = (first, size, bool(entry[33] & 2), *struct.unpack_from("<4H", entry, 4))
        return found

    def top(self):
        clusters, first = [], self.root
        while 2 <= first < 0xfffffff7:
            clusters.append(first)
            first = struct.unpack("<I", self.read(self.fat * 512 + first * 4, 4))[0]
        return self.folder(clusters)

    def inside(self, entry):
        return self.folder(self.chain(entry[0], entry[1], entry[2]))


def look(volume):
    """State of the folder, entries of the old user in it, all names, faults,
    and what the next mount has to put in order."""
    root = volume.top()
    entry = next(v for k, v in root.items() if k == HOME[0])
    for name in HOME[1:] + ["lxe-0"]:
        entry = volume.inside(entry)[name]
    uid, mode = entry[4], entry[6]
    state = "open" if uid == BEFORE else "closed" if (uid, mode) == (0, CLOSED) else "last" if uid == 0 else "done" if uid == AFTER else "?"
    store = {}
    links = volume.inside(root[".anyos-links"])
    dirty = "dirty" in links
    for part in links.values():
        if part[3] & FOLDER:
            store.update(volume.inside(part))
    old, names, owner, faults, order = 0, set(), {}, [], set()
    waiting = [("", entry)]
    while waiting:
        path, folder = waiting.pop()
        for name, found in volume.inside(folder).items():
            here = f"{path}/{name}"
            names.add(here)
            if found[3] & LINK:
                number = found[4] | found[5] << 16
                found = store.get(f"{number:08x}")
                if not found:
                    # A name can be stored before its object. The next mount
                    # restores it if the store says that it was in use.
                    if dirty:
                        order.add("a name before its contents")
                    else:
                        faults.append(f"{here} has no contents")
                    continue
                here = f"link {number:x}"
            old += found[4] == BEFORE
            if found[1]:
                for cluster in volume.chain(found[0], found[1], found[2]):
                    other = owner.setdefault(cluster, here)
                    if other != here and dirty and here.startswith("link ") != other.startswith("link "):
                        order.add("a second name before the change of the first")
                    elif other != here:
                        faults.append(f"{here} and {owner[cluster]} have the same cluster")
            if found[3] & FOLDER and not found[3] & SYMLINK:
                waiting.append((here, found))
    return state, old, names, faults, order


def main():
    cli = parser()
    cli.add_argument("--folders", type=int, default=60, help="with 100 files each")
    cli.add_argument("--cuts", type=int, default=300)
    cli.add_argument("--seed", type=int, default=1)
    args = cli.parse_args()
    disk = prepare(args, {"fill": FILL.replace("FOLDERS", str(args.folders)), "state": STATE})
    with boot(args, disk, fresh=True) as guest:
        guest.open_terminal()
        guest.command("lxe run --user /bin/true")
        check(b"filled" in guest.command("lxe run /bin/sh /opt/fill.sh", 3000), "the files are missing")
        before = files_now(guest)
        guest.command("sync")
    image, log = args.output / "before.img", args.output / "writes.log"
    subprocess.run(["qemu-img", "convert", "-O", "raw", disk, image], check=True)
    log.touch()

    def adjust(cmd):
        at = next(i for i, part in enumerate(cmd) if part.startswith("if=none,id=os"))
        file = {"driver": "file", "cache": {"no-flush": True}}
        node = {"driver": "blklogwrites", "node-name": "os", "log": {**file, "filename": str(log)},
                "file": {"driver": "qcow2", "cache": {"no-flush": True}, "file": {**file, "filename": str(disk)}}}
        return cmd[:at - 1] + ["-blockdev", json.dumps(node)] + cmd[at + 1:]
    args.adjust_qemu = adjust
    with boot(args, disk) as guest:
        guest.command("lxe run --user /bin/true", 900)
        guest.command("sync")
        time.sleep(1)
        try:
            guest.send("quit")
        except (OSError, RuntimeError):
            pass  # The monitor ends with it.
        guest.process.wait(60)
    whole = args.output / "whole.img"
    subprocess.run(["cp", "--sparse=always", image, whole], check=True)
    start = system_partition(image)
    kept = {}

    def keep(kind):
        """Make a disk to start from of this state."""
        if kind in kept:
            return
        kept[kind] = args.output / f"state{len(kept)}.qcow2"
        subprocess.run(["dd", f"if={image}", f"of={whole}", "bs=4M", f"seek={start}", "oflag=seek_bytes",
                        "conv=notrunc", "status=none"], check=True)
        subprocess.run(["qemu-img", "convert", "-O", "qcow2", whole, kept[kind]], check=True)
    failed = replay(args, image, start, Log(log), keep)
    for file in (image, log, whole):
        file.unlink()
    check(not failed, "\n".join(failed[:12]))
    args.adjust_qemu = None
    for kind, state in kept.items():
        state.replace(disk)
        with boot(args, disk) as guest:
            guest.command("lxe run --user /bin/true", 900)
            after = files_now(guest)
        check(after["old"] == "0" and after["rights"] == "59999:700", f"{kind}: not finished: {after}")
        check((after["files"], after["sum"]) == (before["files"], before["sum"]), f"{kind}: files changed: {after}")
        print(f"PASS a start with {kind}: {after['files']} files", flush=True)
    print("PASS a power cut at any write", flush=True)


def replay(args, image, start, log, keep):
    chance, failed, seen, partly = random.Random(args.seed), [], {}, 0
    end = image.stat().st_size
    entries = [(at - start, size, flags, data) for at, size, flags, data in log.entries]
    with image.open("r+b") as file:
        def put(entry, data, undo=None):
            if 0 <= entry[0] < end:
                file.seek(entry[0])
                if undo is not None:
                    undo.append((entry, file.read(entry[1])))
                    file.seek(entry[0])
                file.write(data)

        def now():
            file.flush()
            return look(Owners(file))
        state, all_old, names, faults, _ = now()
        check(state == "open" and all_old and not faults, f"wrong start: {state} {all_old} {faults[:3]}")
        # The part of the log in which the change happens
        first = last = None
        undo = []
        step = max(1, len(entries) // 200)
        for i, entry in enumerate(entries):
            if entry[1]:
                put(entry, log.data(entry), undo)
            if i % step == 0 or i == len(entries) - 1:
                state, *_ = now()
                if state == "open":
                    first = i
                if state == "done" and last is None:
                    last = i
        check(last is not None, "the change did not end in this log")
        for entry, data in reversed(undo):
            put(entry, data)
        first = first or 0
        points = sorted(chance.choices(range(first + 1, last + 2), k=args.cuts))
        print(f"{len(entries)} writes and flushes, the change is in {first} to {last}, {all_old} entries of the old user", flush=True)
        flushes, applied = [i for i, e in enumerate(entries) if e[2] & FLUSH], 0
        for number, point in enumerate(points):
            safe = max((i for i in flushes if i < point), default=-1)
            while applied <= safe:
                if entries[applied][1]:
                    put(entries[applied], log.data(entries[applied]))
                applied += 1
            sorting, undo = number % 2, []
            for entry in entries[applied:point]:
                if entry[1] and (not sorting or entry[2] & FUA or chance.random() < .5):
                    put(entry, log.data(entry), undo)
            try:
                state, old, found, bad, order = now()
                half = state == "closed" and 0 < old < all_old
                for kind in order | ({f"a part of the files ({'sorting' if sorting else 'simple'} drive)"} if half else set()):
                    keep(kind)
                if state == "?" or state in ("last", "done") and old:
                    bad.append(f"the folder looks {state} with {old} entries of the old user")
                if names - found:
                    bad.append(f"{len(names - found)} names are gone")
                seen[state] = seen.get(state, 0) + 1
                partly += half
            except (ValueError, KeyError, StopIteration) as error:
                bad = [repr(error)]
            if number % 50 == 0:
                # A file that grew has its clusters before its new size.
                bad += [line for line in fsck(image) if "more clusters are allocated" not in line]
            if bad:
                failed.append(f"cut {number} at write {point} ({'sorting' if sorting else 'simple'} drive): " + "; ".join(bad[:3]))
            for entry, data in reversed(undo):
                put(entry, data)
    print(f"{len(points)} cuts, {len(failed)} wrong, states {seen}, {partly} with a part of the files changed", flush=True)
    return failed


if __name__ == "__main__":
    main()
