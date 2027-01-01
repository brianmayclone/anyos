# SPDX-License-Identifier: MIT
"""A prepared disk: a run packs what is new or has changed, and nothing else."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import prepared_disk as prepared

with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    base, disk = folder / "base.img", folder / "set.img"
    base.write_bytes(b"\1" * 65536 + bytes(1 << 20))
    a, b, app = folder / "a", folder / "b", folder / "app"
    a.write_text("a"), b.write_text("b"), app.mkdir(), (app / "x").write_text("x")
    files = [(a, "/A"), (b, "/A"), (b, "/B"), (app, "/App")]

    def inject(image, layer, got):
        assert got == files and image.exists()
        subprocess.run(["qemu-io", "-c", "write -P 7 0 4096", layer], check=True, stdout=subprocess.DEVNULL)

    assert prepared.missing(base, files) == files
    prepared.prepare(base, disk, files, inject)
    assert disk.read_bytes()[:4096] == b"\7" * 4096 and disk.read_bytes()[4096:] == base.read_bytes()[4096:]
    assert base.read_bytes()[:1] == b"\1", "the first disk stays as it was"
    assert sorted(p.name for p in folder.iterdir()) == ["a", "app", "b", "base.img", "set.files.json", "set.img"]
    assert prepared.missing(disk, files) == []
    # Another source for the same place, a changed file and a new one
    b.write_text("B")
    assert prepared.missing(disk, files + [(a, "/C")]) == [(b, "/A"), (b, "/B"), (a, "/C")]
    (app / "x").unlink()
    try:
        prepared.missing(disk, files)
        raise AssertionError("a folder that has changed")
    except SystemExit:
        pass

    # If packing fails there is no disk, and none that looks whole.
    def broken(*_):
        raise ValueError("full")
    try:
        prepared.prepare(base, disk, files[:3], broken)
        raise AssertionError("it has failed")
    except ValueError:
        assert not disk.exists() and not prepared.listing(disk).exists()
print("prepared disk: PASS")
