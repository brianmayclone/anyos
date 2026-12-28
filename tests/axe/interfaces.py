#!/usr/bin/env python3
"""Does the Android of an image still have what AXE relies on?

interfaces.py TREE    the folder `tree` that scripts/build_axe_tree.py makes

AXE answers in the place of Android's services and replaces some functions, by
name. A name that Android no longer has fails only when an app needs it. This
compares three things with the files of the tree: methods and fields that the
native code names, C++ functions that it replaces or looks up, and the methods
of the services that are written in Java.
"""
from pathlib import Path
import re
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[2]
RUNTIME = ROOT / "bin/axe/runtime"
sys.dont_write_bytecode = True
sys.path.insert(0, str(RUNTIME))
from stubs import Dex

JAVA = RUNTIME / "java/org/anyos/axe"


def members(dex):
    """Per class: methods as (name, prototype) and fields as (name, type)."""
    for i in range(dex.nclasses):
        at = dex.c + 32 * i
        name, data = dex.type(dex.u32(at)).decode()[1:-1], dex.u32(at + 24)
        methods, fields = set(), set()
        if data:
            counts = []
            for _ in range(4):
                count, data = dex.leb(data)
                counts.append(count)
            for kind, count in enumerate(counts):
                index = 0
                for _ in range(count):
                    step, data = dex.leb(data)
                    _, data = dex.leb(data)
                    index += step
                    if kind < 2:
                        field = dex.f + 8 * index
                        fields.add((text(dex.string(dex.u32(field + 4))), text(dex.type(dex.u16(field + 2)))))
                    else:
                        _, data = dex.leb(data)
                        method = dex.m + 8 * index
                        methods.add((text(dex.string(dex.u32(method + 4))), text(dex.proto(dex.u16(method + 2)))))
        yield name, methods, fields


def text(raw):
    return raw.decode("utf8", "replace")


def classes(jars):
    methods, fields = {}, {}
    for jar in jars:
        with zipfile.ZipFile(jar) as archive:
            for name in archive.namelist():
                if name.endswith(".dex"):
                    for owner, own_methods, own_fields in members(Dex(archive.read(name))):
                        methods.setdefault(owner, set()).update(own_methods)
                        fields.setdefault(owner, set()).update(own_fields)
    return methods, fields


def native_names(methods, fields):
    known = set().union(*methods.values())
    known_fields = set().union(*fields.values())
    for path in sorted(RUNTIME.rglob("*.cpp")):
        source = path.read_text()
        for name, proto in re.findall(r'"([A-Za-z_]\w*|<init>)",\s*"(\([^"]*\)[^"]+)"', source):
            if (name, proto) not in known:
                yield f"{path.name}: method {name}{proto}"
        for name in re.findall(r'(?:FindClass\(|bind\(e, )"([^"]+)"', source):
            if not name.startswith("[") and name not in methods:
                yield f"{path.name}: class {name}"
        for name, kind in re.findall(r'Get(?:Static)?FieldID\([^"]*"(\w+)",\s*"([^"]+)"', source):
            if (name, kind) not in known_fields:
                yield f"{path.name}: field {name} {kind}"


def symbols(files, *options):
    out = subprocess.run(["nm", "-D", *options, *files], capture_output=True, text=True).stdout
    return {line.split()[-1].split("@")[0] for line in out.splitlines() if len(line.split()) >= 2 and not line.endswith(":")}


def native_symbols(tree):
    own = tree / "system/lib64/libaxe.so"
    others = [p for p in tree.rglob("*.so") if not p.is_symlink() and not p.name.startswith(("libaxe", "vulkan."))]
    known = symbols(others)
    named = {name: path.name for path in sorted((RUNTIME / "native").glob("*.cpp")) for name in re.findall(r'"(_ZN?\w+)"', path.read_text())}
    # Functions of AXE that stand in for Android's have the names of Android's.
    exported = symbols([own], "--defined-only")
    for name in exported:
        if name.startswith("_ZN7android"):
            named.setdefault(name, own.name)
    for name, place in sorted(named.items()):
        # The code puts some names together from a common beginning.
        if name not in known and (name in exported or not any(k.startswith(name) for k in known)):
            yield f"{place}: function {name}"


def arguments(proto):
    return re.findall(r"\[*(?:L[^;]+;|[ZBCSIJFD])", proto[1:proto.index(")")])


def services(methods):
    for path in sorted(JAVA.glob("*.java")):
        source = path.read_text()
        imported = {name.rsplit(".", 1)[-1]: name for name in re.findall(r"^import ([\w.]+);", source, re.M)}
        wide = [name.replace(".", "/") for name in re.findall(r"^import ([\w.]+)\.\*;", source, re.M)]
        found = re.findall(r'Services\.add\("([\w.$]+)",\s*new ([\w.]+)', source)
        found += [(imported.get(name, name), own) for name, own in re.findall(r"Services\.bind\(([\w.]+)\.class,\s*new ([\w.]+)", source)]
        for interface, own in found:
            if own == "Object":  # answers nothing
                continue
            interface, own = interface.replace(".", "/"), own.replace(".", "$")
            mine = next((m for name, m in methods.items() if re.fullmatch(rf"org/anyos/axe/((\w+\$)*{path.stem}\$(\w+\$)*)?{re.escape(own)}", name)), None)
            theirs = methods.get(interface) or next((methods[f"{p}/{interface}"] for p in wide if f"{p}/{interface}" in methods), None)
            short = interface.rsplit("/", 1)[-1]
            if not mine or not theirs:
                yield f"{path.name}: {short if mine else own} is not there"
                continue
            shapes = {}
            for name, proto in theirs:
                shapes.setdefault(name, set()).add(len(arguments(proto)))
            for name, proto in sorted(mine):
                if name in shapes and len(arguments(proto)) not in shapes[name]:
                    yield f"{path.name}: {short}.{name} has {sorted(shapes[name])} arguments, not {len(arguments(proto))}"


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    tree = Path(sys.argv[1]).resolve()
    line = next(l for l in (RUNTIME / "environment").read_text().splitlines() if l.startswith("BOOTCLASSPATH="))
    methods, fields = classes(tree / jar.lstrip("/") for jar in line.split("=", 1)[1].split(":"))
    wrong = [*native_names(methods, fields), *native_symbols(tree), *services(methods)]
    for problem in wrong:
        print("FAIL", problem)
    if wrong:
        raise SystemExit(1)
    print(f"PASS Android has everything that AXE names, {len(methods)} classes compared")


if __name__ == "__main__":
    main()
