"""Reads files from the disk of a stopped test guest, without changing it.

The serial port is shared with the kernel, so the output of a program is only
certain in a file of the guest: redirect it there, run `sync`, stop the guest
and read the file with `read()`.
"""

from contextlib import ExitStack
import struct
import tempfile
import types
from pathlib import Path

from selfhost.extract import directory_entries, entry_metadata, entry_type, extract


class Overlay:
    """A qcow2 file over a raw disk, as `overlay()` makes them."""

    def __init__(self, path):
        with ExitStack() as files:
            self.file = files.enter_context(open(path, "rb"))
            magic, _, name, length, self.bits, self.size, crypt, entries, table = struct.unpack(">4sIQIIQIIQ", self.file.read(48))
            if magic != b"QFI\xfb" or crypt or not name:
                raise ValueError(f"{path} is not an overlay")
            self.file.seek(name)
            backing = Path(path).parent / self.file.read(length).decode()
            self.base = files.enter_context(open(backing, "rb"))
            if self.base.read(4) == b"QFI\xfb":
                raise ValueError(f"{backing} is not a raw disk")
            self.file.seek(table)
            self.first = struct.unpack(f">{entries}Q", self.file.read(8 * entries))
            self.second = {}
            self.position = 0
            self._files = files.pop_all()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        pass

    def close(self):
        self._files.close()

    def seek(self, position, *_):
        self.position = position

    def cluster(self, number):
        """The place of a cluster in the overlay, 0 for zeros, None if the base has it."""
        place = 0x00FF_FFFF_FFFF_FE00
        count = (1 << self.bits) // 8
        table, index = divmod(number, count)
        start = self.first[table] & place
        if not start:
            return None
        if table not in self.second:
            self.file.seek(start)
            self.second[table] = struct.unpack(f">{count}Q", self.file.read(8 * count))
        entry = self.second[table][index]
        if entry >> 62 & 1:
            raise ValueError("compressed clusters are not supported")
        return 0 if entry & 1 else entry & place or None

    def read(self, size):
        size = min(size, max(0, self.size - self.position))
        out = []
        while size:
            number, offset = divmod(self.position, 1 << self.bits)
            part = min(size, (1 << self.bits) - offset)
            place = self.cluster(number)
            if place == 0:
                data = bytes(part)
            else:
                source, at = (self.base, self.position) if place is None else (self.file, place + offset)
                source.seek(at)
                data = source.read(part).ljust(part, b"\0")
            out.append(data)
            self.position += part
            size -= part
        return b"".join(out)


class Image:
    """What `extract()` expects of a path."""

    def __init__(self, disk):
        self.disk = disk

    def open(self, *_):
        return self.disk

    def stat(self):
        return types.SimpleNamespace(st_size=self.disk.size)


def entry_types(disk, paths):
    """Classify paths on a stopped overlay without reading file contents."""
    return _lookup(disk, paths, entry_type)


def names(disk, directory):
    """List a directory on a stopped overlay, preserving case and duplicates."""
    return _lookup(disk, [directory], directory_entries)[directory]


def metadata(disk, paths):
    """Read exact basenames, uid, gid and raw anyOS mode on a stopped overlay."""
    return _lookup(disk, paths, entry_metadata)


def _lookup(disk, paths, lookup):
    overlay = Overlay(disk)
    try:
        image = Image(overlay)
        return {path: lookup(image, path) for path in paths}
    finally:
        overlay.close()


def read(disk, paths):
    """The contents of the files that exist, by their path in the guest."""
    overlay, found = Overlay(disk), {}
    try:
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "file"
            for path in paths:
                target.unlink(missing_ok=True)
                try:
                    extract(Image(overlay), path, target)
                except FileNotFoundError:
                    continue
                found[path] = target.read_bytes()
    finally:
        overlay.close()
    if paths and not found:
        raise ValueError("none of the files is on the disk; was the guest started with args.persistent_overlay?")
    return found
