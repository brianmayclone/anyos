#!/usr/bin/env python3
"""Pack the Android tree for AXE into a few files that installers and updates
can carry: pack_android.py TREE DEST

DEST gets `android.list` and archives. The license texts of TREE stay out, the
image has them where people can read them. anyOS unpacks them once, see
bin/axe/src/unpack.rs. The same tree always gives the same files."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

PART = 32 << 20  # Raw bytes of an archive, unless a single file is larger.
MAGIC = "ANYOS-ANDROID-1"


def entries(tree):
    """All files and links with their paths. Folders follow from them."""
    for folder, folders, files in os.walk(tree):
        folders.sort()
        if Path(folder) == tree and "licenses" in folders:
            folders.remove("licenses")
        links = [name for name in folders if os.path.islink(os.path.join(folder, name))]
        for name in sorted(files + links):
            path = Path(folder, name)
            yield path.relative_to(tree).as_posix(), path


def check(tree, name, path):
    if not name.isascii() or not name.isprintable() or "\\" in name or ":" in name or len(name) > 200:
        raise SystemExit(f"This name cannot be packed: {name!r}")
    if name.startswith("tree/apex/com.android.media.swcodec/lib64/") and name.endswith(".so.disabled"):
        if path.is_symlink() or not path.is_file() or os.path.lexists(path.with_suffix("")):
            raise SystemExit(f"Invalid disabled codec marker: {name}")
    if path.is_symlink():
        target = os.readlink(path)
        inside = os.path.normpath(os.path.join(os.path.dirname(name), target))
        if target.startswith("/") or inside == ".." or inside.startswith("../"):
            raise SystemExit(f"This link leads out of the tree: {name} -> {target}")


def parts(tree):
    group, size, seen = [], 0, set()
    for name, path in entries(tree):
        check(tree, name, path)
        if name.lower() in seen:
            raise SystemExit(f"Two names differ only in case: {name}")
        seen.add(name.lower())
        length = path.lstat().st_size
        if group and size + length > PART:
            yield group
            group, size = [], 0
        group.append((name, path))
        size += length
    if group:
        yield group


def archive(group, raw):
    with tarfile.open(raw, "w", format=tarfile.USTAR_FORMAT) as tar:
        for name, path in group:
            info = tar.gettarinfo(path, name)
            if info.islnk():  # Two names of one file
                info.type, info.linkname, info.size = tarfile.REGTYPE, "", path.stat().st_size
            info.uid = info.gid = info.mtime = 0
            info.uname = info.gname = ""
            info.mode = 0o755 if info.issym() or info.mode & 0o111 else 0o644
            if info.isreg():
                with path.open("rb") as stream:
                    tar.addfile(info, stream)
            else:
                tar.addfile(info)


def pack(job):
    number, group, folder = job
    raw = folder / f"{number}.tar"
    archive(group, raw)
    packed = folder / f"android-{number:02}.tar.xz"
    with packed.open("wb") as out:
        subprocess.run(["xz", "-c", "-6", "-T1", "--check=crc32", raw], stdout=out, check=True)
    size = sum(path.lstat().st_size for _, path in group if not path.is_symlink())
    raw.unlink()
    with packed.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    return packed, f"{digest} {packed.stat().st_size} {size} {len(group)} {packed.name}\n"


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("tree", type=Path)
    cli.add_argument("dest", type=Path)
    cli.add_argument("--jobs", type=int, default=4)
    args = cli.parse_args()
    if not (args.tree / "enter").is_file():
        raise SystemExit("The tree has no launcher")
    args.dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.dest.parent, prefix=".android") as work:
        work = Path(work)
        out = work / "out"
        out.mkdir()
        jobs = [(number, group, work) for number, group in enumerate(parts(args.tree))]
        with ThreadPoolExecutor(args.jobs) as pool:
            done = list(pool.map(pack, jobs))
        lines = "".join(line for _, line in done)
        for path, _ in done:
            path.rename(out / path.name)
        head = f"{MAGIC} {hashlib.sha256(lines.encode()).hexdigest()}\n"
        (out / "android.list").write_text(head + lines)
        shutil.rmtree(args.dest, ignore_errors=True)
        out.chmod(0o755)
        out.rename(args.dest)
    total = sum(path.stat().st_size for path in args.dest.iterdir())
    print(f"Packed Android into {len(done)} archives, {total} bytes")


if __name__ == "__main__":
    main()
