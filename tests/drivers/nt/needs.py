#!/usr/bin/env python3
"""Which functions of the Windows kernel a driver imports, and which of them anyOS lacks.

    python3 -I tests/drivers/nt/needs.py DRIVER.sys... [--all]

Reads the import tables only and runs nothing. A name counts as present if a
table in drivers/nt names it. That says nothing about its behaviour. Functions
that a driver looks up while it runs, or gets in a table, are not seen here.
"""
import argparse
import mmap
from pathlib import Path
import re
import struct

HERE = Path(__file__).resolve().parents[3] / "drivers/nt"
MOST = 65536  # imports of one library


def offered():
    """Names on the left side of a match, in any file of the layer"""
    names = set()
    for file in HERE.glob("*.rs"):
        for arm in re.findall(r'((?:"[A-Za-z_]\w*"\s*\|?\s*)+)(?:if [^=]*)?=>', re.sub(r"//[^\n]*", "", file.read_text())):
            names.update(re.findall(r'"(\w+)"', arm))
    return names


def imports(data):
    """{library: [function]} of a 64-bit image"""
    def number(form, at):
        return struct.unpack_from("<" + form, data, at)[0]

    pe = number("I", 60)
    if data[:2] != b"MZ" or data[pe:pe + 4] != b"PE\0\0" or number("H", pe + 24) != 0x20B:
        raise ValueError("no 64-bit program file")
    sections = [struct.unpack_from("<IIII", data, pe + 24 + number("H", pe + 20) + 40 * i + 8) for i in range(number("H", pe + 6))]

    def place(address):
        for _, start, size, raw in sections:
            if start <= address < start + size:
                return raw + address - start
        raise ValueError("address outside the file")

    def text(address):
        at = place(address)
        return data[at:data.find(b"\0", at, at + 512)].decode("ascii")

    found, at = {}, number("I", pe + 24 + 120)
    at = place(at) if at else None
    while at is not None and number("I", at + 12):
        names = place(number("I", at) or number("I", at + 16))
        functions = found.setdefault(text(number("I", at + 12)).lower(), [])
        for i in range(MOST):
            entry = number("Q", names + 8 * i)
            if entry == 0:
                break
            functions.append(f"#{entry & 0xFFFF}" if entry >> 63 else text((entry & 0x7FFFFFFF) + 2))
        at += 20
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("driver", type=Path, nargs="+")
    parser.add_argument("--all", action="store_true", help="also name the functions that are present")
    args = parser.parse_args()
    known = offered()
    for path in args.driver:
        with path.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
            pe = struct.unpack_from("<I", data, 60)[0]
            size = struct.unpack_from("<I", data, pe + 24 + 56)[0]
            print(f"{path.name}: {len(data) >> 20} MiB, {size >> 20} MiB in memory")
            for library, functions in sorted(imports(data).items()):
                missing = sorted(f for f in set(functions) if f not in known)
                print(f"  {library}: {len(functions)} imports, {len(missing)} missing")
                for name in sorted(set(functions)) if args.all else missing:
                    print(f"    {name}" + (" present" if name in known else ""))


if __name__ == "__main__":
    main()
