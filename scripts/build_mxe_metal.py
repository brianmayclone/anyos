#!/usr/bin/env python3
"""Build Metal on Vulkan for mxe-host from system/mxe/metal.

build_mxe_metal.py OUTPUT MESA
OUTPUT receives libmetal.a. MESA is what build_mxe_mesa.py made.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import tempfile

from build_a64 import musl_flags
from build_axe_tree import run
from build_mxe_mesa import CLANG

SOURCE = Path(__file__).resolve().parents[1] / "system/mxe/metal"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("mesa", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        c, extra, _ = musl_flags(args.cache.resolve(), work)

        def compiled(source):
            out = work / f"{source.stem}.o"
            run(f"{CLANG}++", *extra, *c, "-std=c++20", "-O2", "-fPIC", "-fno-rtti", "-fno-exceptions", "-isystem", args.mesa / "include",
                "-c", source, "-o", out)
            return out

        with ThreadPoolExecutor(args.jobs) as pool:
            objects = list(pool.map(compiled, sorted(SOURCE.glob("*.cpp"))))
        library = work / "libmetal.a"
        run("ar", "rcs", library, *objects)
        (args.output / "libmetal.a").write_bytes(library.read_bytes())


if __name__ == "__main__":
    main()
