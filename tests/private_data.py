"""The check before a release finds the builder's name, also in packed files, and does not repeat it."""
import bz2
import io
import lzma
import re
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
        # A fixed date. At a few times of day the clock spelled the short word.
        archive.writestr(zipfile.ZipInfo("inner"), content, zipfile.ZIP_DEFLATED)
    return raw.getvalue()


def damaged(entries, broken):
    """A zip whose part `broken` cannot be unpacked."""
    raw = io.BytesIO()
    with zipfile.ZipFile(raw, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, content in entries:
            archive.writestr(name, content)
        at = archive.getinfo(broken).header_offset + 30 + len(broken)
    data = bytearray(raw.getvalue())
    data[at] = 0xff
    return bytes(data)


def chance():
    """A clean zip whose compressed bytes happen to spell a short word."""
    text = " ".join(str(n * n) for n in range(3000)).encode()
    data = zipped(text)
    return data, re.search(rb"(?<![A-Za-z0-9])[A-Za-z]{2}(?![A-Za-z0-9])", data[100:-100])[0].decode()


def long_archive(compress):
    # Keep the trailing account name beyond the first KiB of compressed data.
    payload = " ".join(str(n * n) for n in range(3000)).encode()
    data = compress(payload)
    assert len(data) > 1024
    return data + b" built by jdoe "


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
    (damaged([("bad", b"x" * 99), ("good", b"by jdoe " * 9)], "bad"), {"account"}),
    (damaged([("bad", b"x" * 99), ("jdoe", b"x" * 99)], "bad"), {"account"}),
    (lzma.compress(b"clean") + b"/home/jdoe/x", {"home folder", "account"}),
    (long_archive(lzma.compress), {"account"}),
    (long_archive(bz2.compress), {"account"}),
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
    data, word = chance()
    (clean / "link").unlink()
    (clean / "notes-jdoe").rename(clean / "pack")
    (clean / "pack").write_bytes(data)
    assert not check_private.check([clean], {"computer": word})[1]
    # The same bytes count again as soon as they cannot be unpacked.
    (clean / "pack").write_bytes(b"no" + data)
    assert check_private.check([clean], {"computer": word})[1]
print(f"{len(CASES)} files with and without private data")
