#!/usr/bin/env python3
"""Packages whose archives try to write outside of the folder of the app.

paths.py BASE.apk FOLDER    BASE is any small test app, like tests/axe/uses

Every file in them that must never appear on the disk has `axe-escape` in its name. Sign the packages
that end in `.unsigned` with a test key, install them with `axe install-local` as an ordinary user
and look for the name on the whole disk, for example with `find / -name '*axe-escape*'`. AXE may
refuse a package or start the app without these files. `big` has a library of 2 GB that is only a
few MB in the package: it must not fill the disk without a word.
"""
from pathlib import Path
import stat
import sys
import zipfile

LIB = "lib/x86_64/"
# Up from the folder of the app, with an absolute path, with other separators and with empty parts
NAMES = [LIB + "../../../../../../libaxe-escape1.so", LIB + "../libaxe-escape2.so", "/tmp/libaxe-escape3.so",
         LIB + "/tmp/libaxe-escape4.so", LIB + "..\\..\\libaxe-escape5.so", LIB + "sub/libaxe-escape6.so",
         "assets/../../../libaxe-escape7.so", LIB + "libaxe-escape8.so/../../x.so", "../../../axe-escape9.dex"]


def package(base, path, add):
    with zipfile.ZipFile(base) as old, zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as new:
        for item in old.infolist():
            if not item.filename.startswith("META-INF/"):
                new.writestr(item, old.read(item))
        add(new)


def names(archive):
    for name in NAMES:
        archive.writestr(name, b"\x7fELF escape")


def link(archive):
    item = zipfile.ZipInfo(LIB + "libaxe-escape-link.so")
    item.create_system = 3
    item.external_attr = (stat.S_IFLNK | 0o777) << 16
    archive.writestr(item, "/System/users/passwd")


def big(archive):
    with archive.open(LIB + "libbig.so", "w", force_zip64=False) as file:
        for _ in range(1900):
            file.write(bytes(1 << 20))


def main(base, folder):
    folder.mkdir(parents=True, exist_ok=True)
    for add in (names, link, big):
        package(base, folder / f"{add.__name__}.unsigned", add)
    # A bundle of several APKs, with the signed app itself in it
    with zipfile.ZipFile(folder / "bundle.apks", "w") as bundle:
        bundle.write(base, "base.apk")
        for name in ("../../../axe-escape10.apk", "/tmp/axe-escape11.apk", "split/../../axe-escape12.apk"):
            bundle.write(base, name)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
