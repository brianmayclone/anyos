#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Private FAT media and host checks for USB storage removal during a copy.

Run directly for a host-only check. No input disk or guest is needed.
"""
from contextlib import contextmanager
from pathlib import Path
import re
import subprocess
import tempfile
import time

from fat_files import SECTORS, add, files, payload

OLD = b"anyOS detached source sector"
NEW = b"anyOS replacement source sector"


@contextmanager
def media():
    with tempfile.TemporaryDirectory(prefix="usb-unplug-") as work:
        pair = Path(work) / "old.img", Path(work) / "new.img"
        for image, marker in zip(pair, (OLD, NEW)):
            with image.open("xb") as disk:
                disk.truncate(32 << 20)
            subprocess.run(["mkfs.fat", "-F", "16", "-s", "8", "-n", image.stem.upper(), image],
                           stdout=subprocess.DEVNULL, check=True)
            add(image, "SOURCE.BIN", payload(marker))
        yield pair


def partial_copy(image):
    # The source already contains one marker in every sector. Do not follow
    # either FAT while the guest is writing or after an unclean removal.
    data = image.read_bytes()
    source = payload(OLD)
    start = data.find(source)
    if start < 0 or start % 512:
        return False
    # This fresh image has contiguous free space. Demand a second aligned
    # run matching a strict prefix, including the sector numbers and padding.
    copies = [m.start() for m in re.finditer(OLD, data)
              if not start <= m.start() < start + len(source)]
    if not 0 < len(copies) < SECTORS or copies[0] % 512:
        return False
    size = len(copies) * 512
    return data[copies[0]:copies[0] + size] == source[:size]


def check_replacement(image):
    # Also look outside allocated files for late writes from the old medium.
    if OLD in image.read_bytes():
        raise ValueError("old data on replacement")
    subprocess.run(["fsck.fat", "-n", image], check=True, stdout=subprocess.DEVNULL)
    expected = payload(NEW)
    if files(image) != {"SOURCE.BIN": expected, "COPY.BIN": expected}:
        raise ValueError("replacement file mismatch")


def expect_rejection(image, reason):
    try:
        check_replacement(image)
    except ValueError as error:
        if str(error) != reason:
            raise
    else:
        raise RuntimeError(f"missed {reason}")


# Each slice starts immediately before one monitor command. A disk number
# may be reused, so an earlier mount must never satisfy a later device_add.
REGISTER = rb"USB Storage: registered as disk ([0-9]+) \(hd([0-9]+)\)"
REMOVE = rb"USB Storage: disk ([0-9]+) \(hd([0-9]+)\) removed"


def registration(data):
    registered = list(re.finditer(REGISTER, data))
    if len(registered) != 1 or re.search(REMOVE, data):
        raise ValueError("ambiguous USB registration")
    match = registered[0]
    disk, hd = match.groups()
    if disk != hd or not 1 <= int(disk) < 32:
        raise ValueError("unexpected USB disk number")
    return match


def mounted_disk(data, *, bits=16, sectors=None, boot=False):
    """A stick that is there at boot is mounted later, together with the system disk."""
    match = registration(data)
    disk = match[1]
    path = rb"/Volumes/disk" + disk
    # Match the whole-disk names emitted by BlockDevice::name().
    name = b"sd" + (b"a" if int(disk) >= 26 else b"") + bytes([97 + int(disk) % 26])
    before = data if boot else data[:match.start()]
    opens = list(re.finditer(rb"vfs: " + path + rb" has Fat" + str(bits).encode() + rb"\b", before))
    mounts = list(re.finditer(rb"\[auto-mount\] " + name + rb" -> " + path + rb" \(([0-9]+)\)", before))
    if len(opens) != 1 or len(mounts) != 1 or opens[0].end() > mounts[0].start():
        raise ValueError(f"missing or ambiguous FAT{bits} mount before USB registration")
    public = mounts[0][1]
    if sectors is not None:
        entries = list(re.finditer(rb"\[blockdev\] registered: id=(\d+) disk=" + disk +
                                   rb" part=None start=(\d+) size=(\d+)\b", before))
        if (len(entries) != 1 or entries[0].end() > opens[0].start()
                or entries[0].groups() != (public, b"0", str(sectors).encode())):
            raise ValueError("unexpected USB disk extent or public ID")
    return int(disk), int(public)


def check_removed(data, disk):
    number = str(disk).encode()
    if re.findall(REMOVE, data) != [(number, number)] or re.search(REGISTER, data):
        raise ValueError("unexpected USB removal")


def monitor(guest, command):
    response = guest.send(command)
    if b"Error:" in response or b"unknown command" in response:
        raise RuntimeError(f"monitor failed: {response[-256:]!r}")


DD_START = rb"spawn: '/System/bin/dd' -> T(\d+) "
DD_SUMMARY = rb"\b(\d+) bytes \([^\r\n)]*\) copied,"


def replacement_complete(output, done):
    # Guest.command checks the shell child's status. Also tie the success
    # to this dd and require its final count between spawn and exit.
    starts = list(re.finditer(DD_START, output))
    totals = list(re.finditer(DD_SUMMARY, output))
    exits = list(re.finditer(done, output))
    return (len(starts) == len(totals) == len(exits) == 1
            and starts[0].end() <= totals[0].start() < exits[0].start()
            and b"tid=" + starts[0][1] + b" " in exits[0][0]
            and int(totals[0][1]) == SECTORS * 512 and b"dd: " not in output)


def interrupt_copy(guest, image, disk):
    """Remove only the fixture named old, while its foreground copy is incomplete."""
    folder = f"/Volumes/disk{disk}"
    start = guest.log.stat().st_size
    guest.enter(f"dd if={folder}/SOURCE.BIN of={folder}/COPY.BIN bs=64k conv=fsync")
    finished = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
    failure = rb"dd: (read|write) error"
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        progress = partial_copy(image)
        log = guest.log.read_bytes()
        if any(re.search(pattern, log[start:]) for pattern in (finished, REMOVE, failure)):
            raise RuntimeError("copy or removal already finished")
        if progress:
            break
        time.sleep(.1)
    else:
        raise TimeoutError("no partial USB copy observed")

    # The driver may report removal before or after dd returns its error.
    # Require both in a fresh slice, never consume one while awaiting the other.
    spawned = re.findall(DD_START, log[start:])
    if len(spawned) != 1:
        raise RuntimeError("expected exactly one foreground dd")
    offset = len(log)
    monitor(guest, "device_del old")
    guest.offset = offset
    guest.wait(REMOVE, 30)
    guest.offset = offset
    guest.wait(finished, 30)
    after = guest.log.read_bytes()[offset:]
    check_removed(after, disk)
    exits = list(re.finditer(finished, after))
    if len(exits) != 1 or b"tid=" + spawned[0] + b" " not in exits[0][0]:
        raise RuntimeError("wrong foreground process exited")
    output = after[:exits[0].start()]
    error = re.search(failure, output)
    if exits[0][1] != b"1" or not error:
        raise RuntimeError("expected dd I/O failure after unplug")
    # dd counts only complete write_all calls. A partial final block can be missing.
    # This counter says nothing about how many sectors reached the medium.
    summaries = list(re.finditer(DD_SUMMARY, output))
    if len(summaries) != 1 or summaries[0].start() < error.end():
        raise RuntimeError("expected one dd summary after the I/O error")
    reported = int(summaries[0][1])
    if reported > SECTORS * 512:
        raise RuntimeError("dd reported more bytes than the source contains")
    if not partial_copy(image):
        raise RuntimeError("incomplete copy no longer visible after unplug")
    return reported


def check_events():
    fat = b"vfs: /Volumes/disk1 has Fat16\n"
    mount = b"[auto-mount] sdb -> /Volumes/disk1 (7)\n"
    register = b"USB Storage: registered as disk 1 (hd1)\n"
    remove = b"USB Storage: disk 1 (hd1) removed\n"
    attach = fat + mount + register
    disk, public = mounted_disk(attach)
    check_removed(remove, disk)
    if (disk, public) != (1, 7) or mounted_disk(attach) != (disk, public):
        raise RuntimeError("disk number reuse failed")
    root = attach.replace(b"disk1", b"disk0").replace(b"disk 1 (hd1)", b"disk 0 (hd0)")
    for bad in (root, register, mount + fat + register, attach + remove, attach * 2,
                attach.replace(b"disk1", b"disk10"), attach.replace(b"hd1", b"hd2"),
                attach.replace(b"Fat16", b"Fat32")):
        try:
            mounted_disk(bad)
        except ValueError:
            continue
        raise RuntimeError(f"accepted invalid attachment {bad!r}")
    for bad in (b"", remove * 2, remove.replace(b"1", b"2"), remove + register):
        try:
            check_removed(bad, disk)
        except ValueError:
            continue
        raise RuntimeError(f"accepted invalid removal {bad!r}")
    print("PASS synthetic disk reuse and rejection of stale or mismatched events")


def host_check():
    check_events()
    with media() as (old, new):
        # On this fresh FAT16 volume the guest allocates from cluster 2.
        # Require the source to occupy it so the remaining space is contiguous.
        data = old.read_bytes()
        word = lambda i: int.from_bytes(data[i:i + 2], "little")
        first = (word(14) + data[16] * word(22)) * word(11) + word(17) * 32
        if not data.startswith(payload(OLD), first):
            raise RuntimeError("gap before FAT16 source")
        if partial_copy(old):
            raise RuntimeError("untouched source counted as a copy")
        add(old, "COPY.BIN", payload(OLD)[:65536])
        if not partial_copy(old):
            raise RuntimeError("partial copy missed")
        # These changes leave the total marker count unchanged.
        start = old.read_bytes().rindex(OLD)
        original = payload(OLD)[65536 - 512:65536]
        with old.open("r+b", buffering=0) as disk:
            for fault, sector in [
                ("duplicate", payload(OLD)[:512]),
                ("out of order", payload(OLD)[65536:65536 + 512]),
                ("corrupt", original[:-1] + b"x"),
            ]:
                disk.seek(start)
                disk.write(sector)
                if partial_copy(old):
                    raise RuntimeError(f"{fault} sector accepted")
            disk.seek(start)
            disk.write(original)
        add(old, "REST.BIN", payload(OLD)[65536:])
        if partial_copy(old):
            raise RuntimeError("complete payload counted as partial")
        expect_rejection(new, "replacement file mismatch")
        add(new, "COPY.BIN", payload(NEW))
        check_replacement(new)
        with new.open("r+b") as disk:
            disk.seek(-512, 2)
            disk.write(OLD)
        expect_rejection(new, "old data on replacement")
    if old.exists() or new.exists():
        raise RuntimeError("temporary media left behind")
    print("PASS partial copy, duplicate, order, corruption, replacement and late sector checks")


if __name__ == "__main__":
    host_check()
