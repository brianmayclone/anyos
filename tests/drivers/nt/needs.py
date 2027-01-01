#!/usr/bin/env python3
"""Which functions of the Windows kernel a driver imports, and which of them anyOS lacks.

    python3 -I tests/drivers/nt/needs.py DRIVER.sys... [--all] [--kind display]
    python3 -I tests/drivers/nt/needs.py FOLDER... --table [--also NAME=FILE.sys]
    python3 -I tests/drivers/nt/needs.py LIBRARY.dll... --names gdi32.dll

Reads the import tables only and runs nothing. Every name takes the way through
the tables of drivers/nt that the loader takes for this kind of driver:
  present  a function with code, or data. That says nothing about its behaviour
  stub     a function that only returns a constant
  missing  no table names it, the driver does not load
Functions that a driver looks up while it runs, or gets in a table, are not
seen here. --table compares all drivers of some folders, one row a function.
"""
import argparse
import functools
import hashlib
import mmap
from pathlib import Path
import re
import struct
import sys

HERE = Path(__file__).resolve().parents[3] / "drivers/nt"
MOST = 65536  # imports of one library
ARM = re.compile(r'((?:"[\w.-]+"\s*\|?\s*)+|\b_\s*)(if [^{}]*?)?=>')
DISPLAY = "\\Device\\DxgKrnl\0".encode("utf-16-le")


@functools.cache
def source(file):
    return re.sub(r"(?m)^\s*//.*$|\s//\s.*$", "", file.read_text())


def body(file, name):
    """The text of a function between its braces, or None"""
    start = re.search(rf'\bfn {name}\b[^{{;]*{{', source(file))
    if not start:
        return None
    depth, at = 1, start.end()
    while depth:
        depth += {"{": 1, "}": -1}.get(source(file)[at], 0)
        at += 1
    return source(file)[start.end():at - 1].strip()


@functools.cache
def table(file, function):
    """[(names, condition, answer)] of the match in a function, names None for the rest"""
    text = body(file, function)
    arms = list(ARM.finditer(text))
    ends = [arm.start() for arm in arms[1:]] + [len(text)]
    return [(re.findall(r'"([^"]+)"', arm[1]) or None, arm[2] or "", text[arm.end():end].strip().strip(",")) for arm, end in zip(arms, ends)]


def owner(module, function, near):
    """The file of `module::function`, seen from the file `near`"""
    if module == "wddm":
        module = "port"  # wddm/mod.rs passes the one of port.rs on
    for folder in dict.fromkeys((near.parent, near.with_suffix(""), HERE, HERE / "executive", HERE / "wddm")):
        file = folder / f"{module}.rs"
        if file.exists() and body(file, function) is not None:
            return file
    raise ValueError(f"{near.name}: no {module}::{function}")


def constant(file, target):
    """Whether a function does nothing but return a constant"""
    module, _, name = target.rpartition("::")
    if module:
        try:
            file = owner(module.rpartition("::")[2], name, file)
        except ValueError:
            return False  # handed on from elsewhere, so there is code
    text = body(file, name)
    text = re.sub(r"(?:crate::)?serial_println!\(.*?\);", "", text or "?", flags=re.S).strip()
    return re.fullmatch(r"(?:-?\d\w*|[A-Z][A-Z_\d]*|true|false)?", text) is not None


@functools.cache
def look(file, function, name):
    """(state, place) of a name in one table and the ones behind it"""
    for names, _, answer in table(file, function):
        if names and name not in names:
            continue
        calls = re.findall(r'(\w+)::(find\w*)\((name|"\w+")\)', answer)
        for module, other, what in calls:
            found = look(owner(module, other, file), other, name if what == "name" else what.strip('"'))
            if found:
                return found
        if calls or not names:
            return None
        target = re.search(r"([\w:]+) as \*const \(\)", answer)
        state = "stub" if target and constant(file, target[1]) else "present"
        return state, f"{file.relative_to(HERE)}: {target[1].rpartition('::')[2] if target else 'data'}"
    return None


def state(kind, library, name):
    """(state, place) of an import, as `run` in drivers/nt/mod.rs asks for it"""
    text = body(HERE / "mod.rs", "run")
    text = text[text.index("match module {"):]
    for arm, end in zip(arms := list(ARM.finditer(text)), [a.start() for a in arms[1:]] + [len(text)]):
        if library not in re.findall(r'"([^"]+)"', arm[1]):
            continue
        wanted = re.search(r'(class|name) == "(\w+)"', arm[2] or "")
        if wanted and wanted[2] != (kind if wanted[1] == "class" else name):
            continue
        for module, other in re.findall(r"(\w+)::(find\w*|recorder)\(name\)", text[arm.end():end]):
            file = owner(module, other, HERE / "mod.rs")
            if other == "recorder":
                if name.startswith(("WppAutoLog", "imp_WppRecorder")):
                    return "stub", f"{module}.rs: recorder"
            elif found := look(file, other, name):
                return found
        break
    return "missing", ""


def imports(data):
    """{library: [function]} of a program file"""
    def number(form, at):
        return struct.unpack_from("<" + form, data, at)[0]

    pe = number("I", 60)
    kind = number("H", pe + 24) if data[:2] == b"MZ" and data[pe:pe + 4] == b"PE\0\0" else 0
    if kind not in (0x10B, 0x20B):
        raise ValueError("no program file")
    form, width, directory = ("Q", 8, 112) if kind == 0x20B else ("I", 4, 96)
    sections = [struct.unpack_from("<IIII", data, pe + 24 + number("H", pe + 20) + 40 * i + 8) for i in range(number("H", pe + 6))]

    def place(address):
        for _, start, size, raw in sections:
            if start <= address < start + size:
                return raw + address - start
        raise ValueError("address outside the file")

    def text(address):
        at = place(address)
        return data[at:data.find(b"\0", at, at + 512)].decode("ascii")

    found, at = {}, number("I", pe + 24 + directory + 8)
    at = place(at) if at else None
    while at is not None and number("I", at + 12):
        names = place(number("I", at) or number("I", at + 16))
        functions = found.setdefault(text(number("I", at + 12)).lower(), [])
        for i in range(MOST):
            entry = number(form, names + width * i)
            if entry == 0:
                break
            functions.append(f"#{entry & 0xFFFF}" if entry >> (8 * width - 1) else text((entry & 0x7FFFFFFF) + 2))
        at += 20
    return found


def kind_of(data, found):
    """The kind of driver that anyOS takes a file for, see `model` in image.rs"""
    kernel = found.get("ntoskrnl.exe", []) + found.get("ndis.sys", [])
    if data.find(DISPLAY) >= 0:
        return "display"
    if "storport.sys" in found:
        return "storport"
    if {"NdisMRegisterMiniportDriver", "NdisMRegisterWdiMiniportDriver"} & set(kernel):
        return "ndis"
    if "IoAttachDeviceToDeviceStack" in kernel:
        return "wdm"
    return "wdf" if "wdfldr.sys" in found else "other"


def read(path):
    with path.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
        found = imports(data)
        return kind_of(data, found), found, len(data), hashlib.sha256(data).hexdigest()


def compare(files, kind):
    """Markdown: a row for each driver, then one for each function that is not there"""
    rows, wanted, seen = [], {}, {}
    for name, path in files:
        try:
            own, found, _, digest = read(path)
        except (ValueError, struct.error, UnicodeDecodeError) as why:
            print(f"{path}: {why}", file=sys.stderr)
            continue
        if own != kind or digest in seen:
            continue
        seen[digest] = name
        count = dict.fromkeys(("present", "stub", "missing"), 0)
        for library, functions in found.items():
            for function in set(functions):
                how, place = state(kind, library, function)
                count[how] += 1
                if how != "present":
                    wanted.setdefault((how, library, function, place), []).append(name)
        rows.append(f"| {name} | `{path.name}` | {sum(count.values())} | {count['present']} | {count['stub']} | {count['missing']} |")
    print("| Package | Driver | Imports | Present | Stub | Missing |", "|---|---|---:|---:|---:|---:|", *rows, sep="\n")
    print("\n| Function | State | Drivers | Packages | Place |\n|---|---|---:|---|---|")
    for (how, library, function, place), names in sorted(wanted.items(), key=lambda w: (w[0][0], -len(w[1]), w[0])):
        print(f"| `{library}!{function}` | {how} | {len(names)} | {', '.join(names)} | {place} |")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("driver", type=Path, nargs="+")
    parser.add_argument("--all", action="store_true", help="also name the functions that are present")
    parser.add_argument("--kind", choices=("display", "wdm", "wdf", "ndis", "storport", "other"), help="instead of what the file looks like")
    parser.add_argument("--table", action="store_true", help="compare the drivers of folders, one folder a package")
    parser.add_argument("--also", action="append", default=[], metavar="NAME=FILE", help="one more driver for --table")
    parser.add_argument("--names", metavar="LIBRARY", help="only list what the files import from this library")
    args = parser.parse_args()
    if args.table:
        files = [(folder.name, file) for folder in args.driver for file in sorted(folder.rglob("*.sys"))]
        files += [(name, Path(file)) for name, _, file in (a.partition("=") for a in args.also)]
        return compare(files, args.kind or "display")
    for path in args.driver:
        kind, found, size, _ = read(path)
        if args.names:
            print(f"{path.name}:", *sorted(found.get(args.names.lower(), ["nothing"])))
            continue
        kind = args.kind or kind
        print(f"{path.name}: {size >> 20} MiB, {kind}")
        for library, functions in sorted(found.items()):
            states = {name: state(kind, library, name)[0] for name in sorted(set(functions))}
            count = list(states.values()).count
            print(f"  {library}: {len(states)} imports, {count('stub')} stubs, {count('missing')} missing")
            for name, how in states.items():
                if args.all or how == "missing":
                    print(f"    {name}" + (f" {how}" if args.all else ""))


if __name__ == "__main__":
    main()
