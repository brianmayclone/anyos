#!/usr/bin/env python3
"""Compares the machine code of two x86-64 kernels function by function.

    compare-kernel.py OLD.elf NEW.elf [--list N]

Both have to come from "build-kernel.sh x86-compare". Addresses are replaced
by names, so code that only moved counts as equal. Constants without a name of
their own count by their contents. Other read-only data and variables are not
compared. Ends with 1 if there is a difference.
"""
import bisect
import collections
import hashlib
import re
import subprocess
import sys

HASH = re.compile(r"\s*\(?\.llvm\.\d+\)?")
LINE = re.compile(r"\s*([0-9a-f]+):\s+(\S+)\s*(.*)")
# The compiler names constants after the unit that holds them. Moving code
# between files changes that name, and sometimes the number, not the constant.
UNIT = re.compile(r"\banon\.[0-9a-f]{32}\.")
NUMBER = re.compile(r"-?0x[0-9a-f]+")


def run(*command):
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout


def joined(lines):
    """Puts a comment that has a line of its own behind its instruction."""
    last = ""
    for line in lines:
        if line.lstrip().startswith("#"):
            last = last.rstrip("\n") + " " + line.lstrip()
            continue
        if last:
            yield last
        last = line
    if last:
        yield last


class Kernel:
    def __init__(self, path):
        self.symbols = []
        for line in run("llvm-nm", "-C", "-n", "--defined-only", path).splitlines():
            address, _, name = line.split(" ", 2)
            self.symbols.append((int(address, 16), UNIT.sub("anon.", HASH.sub("", name))))
        self.starts = [address for address, _ in self.symbols]
        self.code = []
        self.constants = {}
        low, high = 1 << 64, 0
        for line in run("llvm-readelf", "-SW", path).splitlines():
            m = re.match(r"\s*\[\s*\d+\]\s+(\S+)\s+\S+\s+([0-9a-f]+)\s+[0-9a-f]+\s+([0-9a-f]+)\s+\S+\s+(\S*)", line)
            if m and int(m[2], 16) >= 1 << 63:
                start, size = int(m[2], 16), int(m[3], 16)
                low, high = min(low, start), max(high, start + size)
                if "X" in m[4]:
                    self.code.append((start, start + size))
        self.low, self.high = low, high
        self.constants = self.read_constants(path)
        self.functions = collections.defaultdict(list)
        self.read(path)

    def read_constants(self, path):
        """The digest of every constant that has only a number."""
        with open(path, "rb") as file:
            image = file.read()
        parts = []
        for line in run("llvm-readelf", "-lW", path).splitlines():
            m = re.match(r"\s*LOAD\s+0x([0-9a-f]+)\s+0x([0-9a-f]+)\s+0x[0-9a-f]+\s+0x([0-9a-f]+)", line)
            if m:
                parts.append(tuple(int(x, 16) for x in m.groups()))
        found = {}
        for line in run("llvm-nm", "-S", "--defined-only", path).splitlines():
            fields = line.split()
            if len(fields) != 4 or not UNIT.search(fields[3]):
                continue
            start, size = int(fields[0], 16), int(fields[1], 16)
            for offset, address, length in parts:
                if address <= start and start + size <= address + length:
                    data = image[offset + start - address :][:size]
                    found[start] = f"constant:{self.contents(data)}"
        return found

    def contents(self, data):
        """Addresses inside a constant are replaced by names as well."""
        digest = hashlib.sha1()
        for i in range(0, len(data), 8):
            word = data[i : i + 8]
            value = int.from_bytes(word, "little")
            if len(word) == 8 and self.low <= value < self.high:
                name = self.name(value)
                word = ("data" if name.startswith("anon.") else name).encode()
            digest.update(word)
        return digest.hexdigest()

    def name(self, address):
        i = bisect.bisect_right(self.starts, address) - 1
        if i < 0:
            return "data"
        start, name = self.symbols[i]
        if any(a <= address < b for a, b in self.code):
            return f"{name}+{address - start:#x}"
        # Constants have no names of their own, so only exact hits count.
        return self.constants.get(start, name) if start == address else "data"

    def read(self, path):
        name, start, digest, size = None, 0, None, 0

        def number(m):
            value = int(m[0], 16) & 0xFFFFFFFFFFFFFFFF
            if not self.low <= value < self.high:
                return m[0]
            if start <= value < start + 0x100000 and self.name(value).startswith(name + "+"):
                return f"here+{value - start:#x}"
            return self.name(value)

        process = subprocess.Popen(["llvm-objdump", "-d", "-C", "--no-show-raw-insn", path], stdout=subprocess.PIPE, text=True)
        for line in joined(process.stdout):
            if line.endswith(">:\n"):
                if name:
                    self.functions[name].append((digest.hexdigest(), size))
                address, title = line.split(" ", 1)
                name, start = HASH.sub("", title[1:-3]), int(address, 16)
                digest, size = hashlib.sha1(), 0
                continue
            m = LINE.match(line)
            if not m or not name:
                continue
            # Fills the gap to the next function, however long that is.
            if m[2] == "int3":
                continue
            operands, _, target = m[3].partition("#")
            # "imm = ..." only repeats the number, the address comes after it.
            target = target.rpartition("#")[2]
            if target and "(%rip)" in operands:
                operands = re.sub(r"-?0x[0-9a-f]+\(%rip\)", target.split("<")[0].strip(), operands)
            else:
                operands = operands.split("<")[0]
            digest.update(f"{m[2]} {NUMBER.sub(number, operands).strip()}\n".encode())
            size += 1
        if process.wait():
            sys.exit(f"llvm-objdump failed for {path}")
        if name:
            self.functions[name].append((digest.hexdigest(), size))


def main():
    arguments = sys.argv[1:]
    show = 40
    if "--list" in arguments:
        i = arguments.index("--list")
        show = int(arguments[i + 1])
        del arguments[i : i + 2]
    if len(arguments) != 2:
        sys.exit(__doc__)
    old, new = (Kernel(path).functions for path in arguments)
    changes = []
    for name in sorted(old.keys() | new.keys()):
        a, b = sorted(old.get(name, [])), sorted(new.get(name, []))
        if a != b:
            kind = "new" if not a else "gone" if not b else "changed"
            changes.append((kind, sum(n for _, n in a), sum(n for _, n in b), name))
    count = collections.Counter(kind for kind, *_ in changes)
    print(f"{len(old)} names before, {len(new)} after: {count['changed']} changed, {count['new']} new, {count['gone']} gone")
    for kind, before, after, name in changes[:show]:
        print(f"  {kind:7} {before:6} -> {after:6} instructions  {name[:150]}")
    if len(changes) > show:
        print(f"  and {len(changes) - show} more")
    return 1 if changes else 0


if __name__ == "__main__":
    sys.exit(main())
