#!/usr/bin/env python3
"""cache.py WORK: translated code that is kept in a file, after check.sh.

Every program runs without a file, fills one, uses it in a new process and
compares it there with new translations. Then the file gets damaged."""
import os
import random
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

work = Path(sys.argv[1])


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


def damage(seed):
    rnd = random.Random(seed)
    data = bytearray((work / "atomics.cache").read_bytes())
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
    file = work / f"damaged{seed}.cache"
    file.write_bytes(data)
    good = run(("atomics",), file)[0] == expected
    # The second start works with what the first one repaired.
    out, reused, added = run(("atomics",), file)
    file.unlink()
    return good and out == expected and reused and not added


with ThreadPoolExecutor(8) as pool:
    for line in pool.map(program, [("atomics",), ("instructions1",), ("instructions24",), ("blocks",), ("threads", "4")]):
        print("kept code:", line)
    expected = run(("atomics",))[0]
    results = list(pool.map(damage, range(80)))
assert all(results), [i for i, good in enumerate(results) if not good]
print("damaged files:", len(results), "ok")
