"""Private VM overlay receipts and a read-only retention audit."""
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import stat
import struct
import time

SUFFIX = ".anyos-run.json"


def receipt(disk):
    return disk.with_name(disk.name + SUFFIX)


def record(disk, base, disposable=False):
    """Only call after publishing a new overlay. Never adopt an existing disk."""
    info = disk.stat()
    with receipt(disk).open("x") as stream:
        json.dump(dict(device=info.st_dev, inode=info.st_ino, owner=info.st_uid,
                       base=str(base.resolve()), created=time.time(),
                       state="new" if disposable else "retained"), stream)


def read_record(stream, disk):
    info = disk.lstat()
    marker = os.fstat(stream.fileno())
    if not stat.S_ISREG(marker.st_mode) or marker.st_nlink != 1 or marker.st_uid != os.getuid():
        raise ValueError("unmatched receipt identity")
    data = json.load(stream)
    if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or
            info.st_uid != os.getuid() or
            (data["device"], data["inode"], data["owner"]) !=
            (info.st_dev, info.st_ino, info.st_uid)):
        raise ValueError("unmatched disk identity")
    return data


@contextmanager
def session(disk, persistent):
    """Serialize tracked runs. Interrupted or failed runs stay protected."""
    path = receipt(disk)
    if not path.exists():
        yield
        return
    with os.fdopen(os.open(path, os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK), "r+") as stream:
        fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        data = read_record(stream, disk)

        def save(state):
            data.update(state=state, updated=time.time())
            stream.seek(0)
            json.dump(data, stream)
            stream.truncate()
            stream.flush()

        if persistent or data["state"] not in ("new", "success"):
            save("retained")
            yield
            return
        save("running")
        try:
            yield
        except BaseException:
            save("failed")
            raise
        else:
            save("success")


def backing(disk):
    """Inspect local qcow headers without opening disks referenced by a guest."""
    with disk.open("rb") as stream:
        header = stream.read(20)
        if header[:4] != b"QFI\xfb":
            return None
        version, offset, length = struct.unpack(">IQI", header[4:])
        if version not in (2, 3) or bool(offset) != bool(length) or length > 1023:
            raise ValueError("unexpected qcow header")
        if not length:
            return None
        stream.seek(offset)
        name = os.fsdecode(stream.read(length))
        if len(os.fsencode(name)) != length or ":" in name:
            raise ValueError("unsupported backing name")
        return (disk.parent / name).resolve(strict=True)


def audit(root, min_age):
    """Return possible candidates only for a complete scan of the given tree."""
    root = root.resolve(strict=True)
    parents, candidates, errors = set(), {}, []
    device = root.stat().st_dev
    for directory, dirs, names in os.walk(root, onerror=errors.append):
        folder = Path(directory)
        try:
            if folder.stat().st_dev != device:
                dirs.clear()
                continue
        except OSError as error:
            errors.append(error)
            continue
        for name in names:
            disk = folder / name
            try:
                info = disk.lstat()
                if not stat.S_ISREG(info.st_mode) or info.st_dev != device:
                    continue
                # A child can have any extension. Even a retained or legacy
                # overlay must protect its parent. A v2 header needs 72 bytes.
                if info.st_size < 72 and disk.suffix.lower() != ".qcow2":
                    continue
                parent = backing(disk)
                if parent is None:
                    continue
                parents.add(parent)
                path = receipt(disk)
                if (disk.suffix.lower() not in (".qcow2", ".img") or
                        not path.exists() or path.is_symlink() or
                        disk.with_name(name + ".keep").exists()):
                    continue
                with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)) as stream:
                    try:
                        fcntl.flock(stream, fcntl.LOCK_SH | fcntl.LOCK_NB)
                    except BlockingIOError:
                        continue
                    data = read_record(stream, disk)
                    if (data["state"] == "success" and data["base"] == str(parent)
                            and max(info.st_mtime, data["updated"]) <= time.time() - min_age):
                        candidates[disk] = info.st_blocks * 512
            except (OSError, ValueError, KeyError, TypeError, struct.error, RuntimeError) as error:
                errors.append((disk, error))
    return ({} if errors else {p: n for p, n in candidates.items() if p not in parents}), errors
