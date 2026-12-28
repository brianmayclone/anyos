#!/usr/bin/env python3
"""cache.py WORK: translated code that is kept in a file, after check.sh.

Every program runs without a file, fills one, uses it in a new process and
compares it there with new translations. Then the file gets damaged."""
import hashlib
import os
import random
import re
import struct
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

work = Path(sys.argv[1])
FIX = 16  # sizeof(StoredFix)


def run(program, cache=None, **more):
    env = {**os.environ, **more}
    if cache:
        env.update(A64_CACHE=str(cache), A64_COUNTS="1")
    r = subprocess.run([work / "run", work / program[0], *program[1:]], env=env, capture_output=True)
    if r.returncode:
        sys.exit(f"{program[0]}: {r.returncode} {r.stderr[-300:]}")
    count = re.search(rb"(\d+) reused, (\d+) added", r.stderr)
    return r.stdout, *(map(int, count.groups()) if count else (0, 0))


def program(p):
    file = work / f"{p[0]}.cache"
    file.unlink(missing_ok=True)
    plain = run(p)[0]
    out, _, made = run(p, file)
    assert out == plain and made, p
    out, reused, added = run(p, file)
    assert out == plain and reused >= made and not added, (p, reused, made, added)
    out, compared, _ = run(p, file, A64_VERIFY="1")
    assert out == plain and compared >= made, p
    # Blocks with exact faults go into the same file, beside the others.
    out, _, exact = run(p, file, A64_EXACT="1")
    assert out == plain and exact, p
    for more in ({}, {"A64_EXACT": "1"}):
        out, reused, added = run(p, file, A64_VERIFY="1", **more)
        assert out == plain and reused >= made and not added, (p, more)
    return f"{p[0]} {made} blocks"


def sealed(p):
    """The same with a key, and what only a sealed file has to hold off."""
    plain, file, key = run(p)[0], work / f"{p[0]}.sealed.cache", {"A64_KEY": "one"}
    file.unlink(missing_ok=True)
    out, _, made = run(p, file, **key)
    assert out == plain and made, p
    out, reused, added = run(p, file, **key)
    assert out == plain and reused >= made and not added, (p, reused, made, added)
    out, compared, _ = run(p, file, A64_VERIFY="1", **key)
    assert out == plain and compared >= made, p
    before = file.read_bytes()
    least = made if len(p) == 1 else 1  # threads do some of the work twice, or not
    out, reused, added = run(p, file, A64_FORGET="1", **key)
    assert out == plain and reused >= made and not added and file.read_bytes() == before, p
    for other in ({"A64_KEY": "two"}, {}):  # another key, and as a file without seal
        copy = work / f"{p[0]}.other{len(other)}.cache"
        copy.write_bytes(before)
        out, _, added = run(p, copy, **other)
        assert out == plain and added >= least, (p, other)
        copy.unlink()
    # A file without seal, where a sealed one is expected
    copy = work / f"{p[0]}.unsealed.cache"
    copy.write_bytes((work / f"{p[0]}.cache").read_bytes())
    out, _, added = run(p, copy, **key)
    assert out == plain and added >= least, p
    copy.unlink()
    return f"{p[0]} {made} blocks"


def forged(seed):
    """Somebody who knows the format but not the key changes translated code
    and corrects everything that can be computed without the key."""
    rnd = random.Random(seed)
    data = bytearray((work / "atomics.sealed.cache").read_bytes())
    count, size = struct.unpack_from("<QQ", data, 32 + 8)
    entries = 32 + 32 + 32
    sums, code = entries + count * 32, entries + count * 64
    blocks = range(count) if seed % 2 else rnd.sample(range(count), 1)
    for i in blocks:
        _, at, guest, native, fixes, _ = struct.unpack_from("<QQIIII", data, entries + i * 32)
        start = code + at + (guest + 7 & ~7)
        whole = (guest + 7 & ~7) + fixes * FIX + native + 7 & ~7
        start = code + at + whole - (native + 7 & ~7)
        data[start:start + 2] = b"\x0f\x0b"  # ud2: ends the process if it runs
        if seed % 4 > 1:
            data[sums + i * 32:sums + i * 32 + 32] = hashlib.blake2b(data[code + at:code + at + whole], digest_size=32).digest()
    file = work / f"forged{seed}.cache"
    file.write_bytes(data)
    out, reused, added = run(("atomics",), file, A64_KEY="one")
    file.unlink()
    return out == expected and added >= len(blocks)


def damage(seed, key=None):
    rnd = random.Random(seed)
    data = bytearray((work / f"atomics{'.sealed' if key else ''}.cache").read_bytes())
    more = {"A64_KEY": key} if key else {}
    kind = seed % 4
    if kind == 0:  # anywhere
        for _ in range(rnd.choice((1, 10, 1000))):
            data[rnd.randrange(len(data))] ^= 1 << rnd.randrange(8)
    elif kind == 1:  # head, start of a part and its first entries
        data[rnd.randrange(200)] ^= 1 << rnd.randrange(8)
    elif kind == 2:  # cut off
        del data[rnd.randrange(len(data)):]
    else:  # a hole, as after a loss of power
        at = rnd.randrange(len(data))
        end = min(len(data), at + 4096)
        data[at:end] = bytes(end - at)
    file = work / f"damaged{seed}{key or ''}.cache"
    file.write_bytes(data)
    good = run(("atomics",), file, **more)[0] == expected
    # The second start works with what the first one repaired.
    out, reused, added = run(("atomics",), file, **more)
    file.unlink()
    return good and out == expected and reused and not added


with ThreadPoolExecutor(8) as pool:
    for line in pool.map(program, [("atomics",), ("instructions1",), ("instructions24",), ("blocks",), ("threads", "4")]):
        print("kept code:", line)
    expected = run(("atomics",))[0]
    results = list(pool.map(damage, range(80)))
    for line in pool.map(sealed, [("atomics",), ("instructions1",), ("blocks",), ("threads", "4")]):
        print("sealed code:", line)
    results += pool.map(lambda seed: damage(seed, "one"), range(80))
    results += pool.map(forged, range(40))
assert all(results), [i for i, good in enumerate(results) if not good]
print("damaged and forged files:", len(results), "ok")
