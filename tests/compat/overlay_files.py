"""Inject guest files into a fresh QCOW2 backed by a published anyOS UEFI image.

Install FATtools with uv pip install --target build/common-base/python FATtools==1.1.23.
"""
import json
import mmap
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile


class Partition:
    """A private copy-on-write mapping of the second GPT partition."""

    mode = "r+b"
    mbr = None

    def __init__(self, data):
        start, end = struct.unpack_from("<QQ", data, 1024 + 128 + 32)
        offset = 512 * start
        if (data[512:520] != b"EFI PART" or not 0 < start < end or
                512 * (end + 1) > len(data) or data[offset + 3:offset + 11] != b"EXFAT   " or
                data[offset + 108:offset + 110] != bytes([9, 3])):
            raise ValueError("expected an anyOS GPT disk with a 4 KiB exFAT partition")
        self.data = data
        self.offset = offset
        self.size = 512 * (end - start + 1)
        self.position = 0
        self.pages = set()
        # mkimage allocates the bitmap as one contiguous run, usually at
        # cluster 2. FATtools expects an explicit chain for the bitmap.
        fat, _, heap, count, root = struct.unpack_from("<5I", data, offset + 80)
        # Legacy mkimage computes its VBR checksum with the initial root
        # cluster 4, then relocates the root after reserving the bitmap.
        # Recognize only that format in the private view for FATtools.
        from FATtools.exFAT import boot_exfat
        boot = bytearray(data[offset:offset + 5632])
        checksum = boot_exfat.GetChecksum(boot)
        struct.pack_into("<I", boot, 96, 4)
        legacy = struct.pack("<I", boot_exfat.GetChecksum(boot)) * 128
        if data[offset + 5632:offset + 6144] == legacy:
            data[offset + 5632:offset + 6144] = struct.pack("<I", checksum) * 128
        self.fat = offset + fat * 512
        self.heap = offset + heap * 512
        self.count = count
        self.prepared = set()
        self.prepare_directory(root)
        bitmap = offset + 512 * (heap + (root - 2) * 8)
        first, length = struct.unpack_from("<IQ", data, bitmap + 20)
        if data[bitmap] != 0x81 or first < 2 or length != (count + 7) // 8:
            raise ValueError("unexpected anyOS allocation bitmap")
        clusters = (length + 4095) // 4096
        where = offset + 512 * fat + first * 4
        if not any(data[where:where + clusters * 4]):
            for i in range(clusters):
                link = first + i + 1 if i + 1 < clusters else 0xffffffff
                struct.pack_into("<I", data, where + i * 4, link)

    def prepare_directory(self, first):
        # mkimage leaves 0x00 padding at the end of each directory cluster.
        # FATtools treats this as the end of the *entire* directory and would
        # overwrite entries in the next cluster. Mark those slots unused.
        if first in self.prepared:
            return
        seen = set()
        cluster = first
        while True:
            if not 2 <= cluster < self.count + 2 or cluster in seen:
                raise ValueError("invalid directory chain")
            seen.add(cluster)
            nxt, = struct.unpack_from("<I", self.data, self.fat + 4 * cluster)
            if nxt >= 0xfffffff8 or not nxt:
                break
            start = self.heap + (cluster - 2) * 4096
            for pos in range(start, start + 4096, 32):
                if not self.data[pos]:
                    self.data[pos] = 1
                    self.pages.add(pos // 4096)
            cluster = nxt
        self.prepared.add(first)

    def seek(self, pos, whence=0):
        pos += (0, self.position, self.size)[whence]
        if not 0 <= pos <= self.size:
            raise ValueError("outside exFAT partition")
        self.position = pos
        return pos

    def tell(self):
        return self.position

    def read(self, size):
        pos = self.offset + self.position
        self.seek(size, 1)
        return bytearray(self.data[pos:pos + size])

    def write(self, buf):
        pos = self.offset + self.position
        self.seek(len(buf), 1)
        self.data[pos:pos + len(buf)] = buf
        self.pages.update(range(pos // 4096, (pos + len(buf) + 4095) // 4096))
        return len(buf)

    def commit(self, overlay):
        """Write the changed pages. One qemu-io takes many pieces: each of them flushes
        the disk when it ends, which takes long on a busy computer."""
        pages = sorted(self.pages)
        with tempfile.TemporaryDirectory(dir=Path(overlay).parent) as work:
            commands, size, i = [], 0, 0

            def write():
                if commands:
                    subprocess.run(["qemu-io", "-t", "unsafe", "-f", "qcow2", *commands, overlay], cwd=work, check=True)

            while i < len(pages):
                start = pages[i] * 4096
                end = start + 4096
                i += 1
                while i < len(pages) and pages[i] * 4096 == end and end - start < 8 << 20:
                    end += 4096
                    i += 1
                name = f"chunk{len(commands) // 2}"
                (Path(work) / name).write_bytes(self.data[start:end])
                commands += ["-c", f"write -q -s {name} {start} {end - start}"]
                size += end - start
                if len(commands) == 1000 or size >= 128 << 20:
                    write()
                    commands, size = [], 0
            write()


def _align(folder, name):
    # Keep entry sets inside one cluster, as required by the anyOS
    # per-cluster update and deletion paths.
    required = 2 + (len(name) + 14) // 15
    slots = folder.dirtable[folder.start]["slots_map"]
    for start in sorted(slots):
        count = slots[start]
        if count < required:
            continue
        remaining = (4096 - start % 4096) // 32
        if remaining >= required:
            return
        folder.stream.seek(start)
        folder.stream.write((b"\x01" + bytes(31)) * remaining)
        del slots[start]
        slots[start + remaining * 32] = count - remaining


def _native_mode(path, executable=False):
    # anyOS uses four bits per class (read, modify, delete, create).
    # In particular POSIX 0644 would deny read access to non-owners.
    if path == "/system/users/perm" or path.startswith("/system/users/perm/"):
        return 0xF00
    if executable and path.startswith(("/system/var/lxe/rootfs/", "/system/mxe/", "/applications/", "/users/")):
        return 0xF311  # LXE_EXEC_MODE in mkimage
    return 0xF11


def _install(root, src, dst):
    parts = dst.split("/")
    if parts[0] or len(parts) < 2 or any(
            p in ("", ".", "..") or "\\" in p or "\0" in p for p in parts[1:]):
        raise ValueError(f"invalid guest path: {dst!r}")
    folder = root
    link = os.readlink(src).encode() if src.is_symlink() else None
    is_dir = link is None and src.is_dir()
    current = ""
    for name in parts[1:] if is_dir else parts[1:-1]:
        current += "/" + name.lower()
        entry = folder.find(name)
        if entry and entry.IsDir() and not entry.IsContig():
            root.parent.prepare_directory(entry.Start())
        child = folder.opendir(name)
        if child is None:
            if folder.find(name):
                raise NotADirectoryError(name)
            _align(folder, name)
            child = folder.mkdir(name)
            if child is None:
                raise ValueError(f"invalid directory: {name}")
            # anyOS stores gid and mode in the creation timestamp field.
            child.handle.Entry.dwCTime = _native_mode(current) << 16
        folder = child
    if is_dir:
        for item in sorted(src.iterdir()):
            _install(root, item, dst + "/" + item.name)
        return
    if link is None and not src.is_file():
        raise FileNotFoundError(src)
    name = parts[-1]
    old = folder.find(name)
    if old and old.IsDir():
        raise IsADirectoryError(dst)
    uid = old.sReserved2 if old else bytes(2)
    mode = _native_mode(dst.lower(), src.lstat().st_mode & 0o111)
    # A file of the image keeps its rights, but a program must be one.
    gid_mode = old.dwCTime if old and mode != 0xF311 else mode << 16
    if not old:
        _align(folder, name)
    target = folder.create(name)
    try:
        target.Entry.sReserved2 = uid
        target.Entry.dwCTime = gid_mode
        if link is not None:
            # A symlink is a file with this attribute that holds its target.
            target.Entry.wFileAttributes |= 0x400
            target.write(link)
            return
        with src.open("rb") as stream:
            while chunk := stream.read(1024 * 1024):
                target.write(chunk)
    finally:
        target.close()


def inject(base: Path, overlay: Path, files: list[tuple[Path, str]]):
    """Populate files and directories in a new, stopped overlay."""
    try:
        from FATtools.Volume import openvolume
    except ModuleNotFoundError:
        packages = str(Path(__file__).resolve().parents[2] / "build/common-base/python")
        sys.path.append(packages)
        try:
            from FATtools.Volume import openvolume
        finally:
            sys.path.remove(packages)
    overlay = overlay.resolve(strict=True)
    info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", overlay]))
    if (info["format"] != "qcow2" or info.get("backing-filename-format") != "raw" or
            not base.samefile(info["full-backing-filename"]) or info["virtual-size"] != base.stat().st_size):
        raise ValueError("overlay must be backed by the supplied raw image")
    mapping = json.loads(subprocess.check_output(["qemu-img", "map", "--output=json", overlay]))
    if any(item["depth"] == 0 for item in mapping):
        raise ValueError("expected a fresh overlay")
    with base.open("rb") as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_COPY) as data:
        part = Partition(data)
        root = openvolume(part)
        try:
            for src, dst in files:
                _install(root, src, dst)
            # anyOS follows FAT links when scanning directory clusters.
            # FATtools may omit those links for newly contiguous directories.
            for record in root.dirtable.values():
                handle = record["Handle"]
                if not handle or not handle.File.nofat:
                    continue
                chain = handle.File
                last = chain.start + chain.size // 4096 - 1
                for cluster in range(chain.start, last + 1):
                    chain.fat[cluster] = cluster + 1 if cluster < last else 0xffffffff
                chain.nofat = False
        finally:
            root.close()
        part.commit(overlay)


class EspPartition(Partition):
    """Copy-on-write view of the first GPT partition, for kernel test overlays."""

    def __init__(self, data):
        if data[512:520] != b"EFI PART":
            raise ValueError("expected GPT")
        start, end = struct.unpack_from("<QQ", data, 1024 + 32)
        offset = start * 512
        if not 0 < start < end or 512 * (end + 1) > len(data):
            raise ValueError("invalid ESP bounds")
        if (data[offset + 54:offset + 62] not in (b"FAT16   ", b"FAT12   ")
                and data[offset + 82:offset + 90] != b"FAT32   "):
            raise ValueError("expected a FAT EFI partition")
        self.data, self.offset = data, offset
        self.size, self.position, self.pages = (end - start + 1) * 512, 0, set()

    def mirror(self):
        """FATtools writes the first FAT only. anyOS opens a partition whose copies
        differ for reading only, and then an update cannot replace the kernel."""
        sector, = struct.unpack_from("<H", self.data, self.offset + 11)
        reserved, copies = struct.unpack_from("<HB", self.data, self.offset + 14)
        length = (struct.unpack_from("<H", self.data, self.offset + 22)[0]
                  or struct.unpack_from("<I", self.data, self.offset + 36)[0]) * sector
        self.seek(reserved * sector)
        table = self.read(length)
        for _ in range(1, copies):
            self.write(table)


def _replace_esp_file(root, path: str, name: str, source: Path):
    folder = root
    for part in path.split("/"):
        folder = folder.opendir(part)
        if folder is None:
            raise ValueError(f"baseline ESP has no {path}")
    if folder.find(name) is None:
        raise ValueError(f"baseline ESP has no {name}")
    # FATtools 1.1.23's open() tests IsLabel against the first LFN slot
    # instead of the final short slot. Validate the actual short entry and
    # open its chain directly; keep its filename unchanged.
    from FATtools.FAT import Handle, Chain
    entry = folder.find(name)
    if entry.IsDir() or entry.chDOSPerms & 0x08:
        raise ValueError(f"invalid ESP entry {name}")
    target = Handle()
    target.IsValid, target.IsReadOnly = True, False
    target.File = Chain(folder.boot, folder.fat, entry.Start(), entry.dwFileSize)
    target.Entry, target.Dir = entry, folder
    folder.filetable.append(target)
    try:
        with source.open("rb") as binary:
            while chunk := binary.read(1024 * 1024):
                target.write(chunk)
        # FATtools counts -1 clusters to free if the file grew and ends with one.
        size = source.stat().st_size
        target.ftruncate(size, free=int(target.File.size > size))
        target.seek(0)
        if target.read(source.stat().st_size) != source.read_bytes():
            raise ValueError(f"ESP verification of {name} failed")
    finally:
        target.close()


def inject_esp_kernel(base: Path, overlay: Path, kernel: Path, loader: Path | None = None):
    """Replace only the ESP kernel in a stopped overlay; never write the base.

    UEFI scans filesystem handles in firmware order and may find the ESP copy
    before the data-partition copy. Kernel tests therefore replace both copies.
    The ordinary injector still handles the data partition and test programs.
    A loader replaces EFI/BOOT/BOOTX64.EFI as well.
    """
    packages = str(Path(__file__).resolve().parents[2] / "build/common-base/python")
    sys.path.append(packages)
    try:
        from FATtools.Volume import openvolume
    finally:
        sys.path.remove(packages)
    base, overlay, kernel = base.resolve(strict=True), overlay.resolve(strict=True), kernel.resolve(strict=True)
    if not kernel.is_file() or not 0 < kernel.stat().st_size < 24 << 20:
        raise ValueError("invalid flat kernel")
    info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", overlay]))
    if (info["format"] != "qcow2" or info.get("backing-filename-format") != "raw"
            or not base.samefile(info["full-backing-filename"])):
        raise ValueError("expected an overlay of the supplied baseline")
    with base.open("rb") as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_COPY) as data:
        part = EspPartition(data)
        mapping = json.loads(subprocess.check_output(["qemu-img", "map", "--output=json", overlay]))
        if any(item["depth"] == 0 and item["start"] < part.offset + part.size
               and item["start"] + item["length"] > part.offset for item in mapping):
            raise ValueError("ESP already changed; create a fresh overlay")
        root = openvolume(part)
        try:
            files = [("System", "kernel.bin", kernel)]
            if loader is not None:
                files.append(("EFI/BOOT", "BOOTX64.EFI", loader.resolve(strict=True)))
            for path, name, source in files:
                _replace_esp_file(root, path, name, source)
        finally:
            root.close()
        part.mirror()
        part.commit(overlay)
