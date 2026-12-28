"""The check before a release finds the builder's name, also in packed files, and does not repeat it."""
import io
import lzma
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import check_private

WORDS = {"home folder": "/home/jdoe", "account": "jdoe", "computer": "oak7"}


def pack(name, content):
    """A tar archive in xz, with the owner that tar writes down."""
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as archive:
        entry = tarfile.TarInfo(name)
        entry.size = len(content)
        archive.addfile(entry, io.BytesIO(content))
    return lzma.compress(raw.getvalue())


def zipped(content):
    raw = io.BytesIO()
    with zipfile.ZipFile(raw, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("inner", content)
    return raw.getvalue()


CASES = [
    (b"\0/home/jdoe/.cargo/registry\0", {"home folder", "account"}),
    (b"\0/build/anyos/kernel/src/main.rs\0", set()),
    ("C:\\Users\\JDoe\\".encode("utf-16-le"), {"account"}),
    (b"built on oak7.", {"computer"}),
    (b"jdoes soak7 oak77 /home/jdoes", set()),
    (pack("a", b"by jdoe " * 9), {"account"}),
    (pack("a", b"nobody"), set()),
    (zipped(pack("a", zipped(b"/home/jdoe/x"))), {"home folder", "account"}),
    (b"\x1f\x8b no archive, jdoe", {"account"}),
    (b"PK\x03\x04 no archive", set()),
    (b"", set()),
]
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    for number, (content, expected) in enumerate(CASES):
        file = folder / f"{number}"
        file.write_bytes(content)
        count, found = check_private.check([file], WORDS)
        assert count == 1 and {label for _, label in found} == expected, (number, found)
    assert check_private.check([folder], WORDS)[0] == len(CASES)
    clean = folder / "clean"
    clean.mkdir()
    (clean / "link").symlink_to("/home/jdoe/file")
    (clean / "notes-jdoe").touch()
    assert {label for _, label in check_private.check([clean], WORDS)[1]} == {"home folder", "account"}
print(f"{len(CASES)} files with and without private data")
