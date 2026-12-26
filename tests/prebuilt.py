#!/usr/bin/env python3
"""Finished parts of the build: only the expected file is used, everything else is built."""
import os
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import build_axe_tree
import pack_update
import prebuilt

NAME = "llvm-musl-" + "a" * 24
prebuilt.read(prebuilt.LIST)  # the real list has no wrong line
for name in ("ANYOS_PREBUILT", "ANYOS_AXE_OFFLINE", "ANYOS_PARTS_OUT"):
    os.environ.pop(name, None)
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    parts, builds = folder / "parts", []
    prebuilt.LIST, prebuilt.ADDRESS, prebuilt.PROTOCOLS = folder / "prebuilt.tsv", parts.as_uri(), "=file"

    def build(work, out):
        builds.append(1)
        (out / "bin").mkdir()
        (out / "bin/tool").write_text("tool\n")
        (out / "bin/tool").chmod(0o755)
        (out / "link").symlink_to("bin/tool")

    def result(name):
        """Whether an empty cache gets the part by building it."""
        (folder / name).mkdir()
        before = len(builds)
        kept = build_axe_tree.keep(folder / name, "own-name", build, NAME)
        assert (kept / "link").read_text() == "tool\n" and (kept / "link").is_symlink()
        assert os.access(kept / "bin/tool", os.X_OK)
        assert [p.name for p in (folder / name).iterdir()] == ["own-name"]
        return len(builds) > before

    os.environ["ANYOS_PARTS_OUT"] = str(parts)
    assert result("unlisted")
    del os.environ["ANYOS_PARTS_OUT"]
    other, old = "mesa-musl-" + "b" * 24, "llvm-musl-" + "c" * 24
    prebuilt.write(prebuilt.LIST, {other: "0" * 64, old: "1" * 64})
    prebuilt.update(parts / "prebuilt.tsv")
    assert set(prebuilt.read(prebuilt.LIST)) == {NAME, other}
    assert prebuilt.listed(NAME) and not prebuilt.listed(old)
    assert not result("download")
    os.environ["ANYOS_PREBUILT"] = "0"
    assert result("from-source")
    del os.environ["ANYOS_PREBUILT"]
    archive = next(parts.glob("*.tar.xz"))
    archive.write_bytes(archive.read_bytes() + b"x")
    assert result("changed-file")
    archive.unlink()
    assert result("missing-file")
# A release stops if a part is missing.
with tempfile.TemporaryDirectory() as folder:
    for name in pack_update.PARTS:
        file = Path(folder, name)
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text("x")
    pack_update.complete(Path(folder))
    Path(folder, "System/share/wxe/d3d12.dll").unlink()
    try:
        pack_update.complete(Path(folder))
    except SystemExit as stop:
        assert "d3d12.dll" in str(stop)
    else:
        raise AssertionError("a release without Direct3D 12")
print("finished parts: ok")
