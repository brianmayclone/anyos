#!/usr/bin/env python3
"""Build Metal on Vulkan for mxe-host from system/mxe/metal, and its compiler from system/mxe/msl.

build_mxe_metal.py OUTPUT MESA VENUS
OUTPUT receives libmetal.a. MESA is what build_mxe_mesa.py made, VENUS what build_mxe_venus.py made.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import tempfile

from build_a64 import musl_flags
from build_axe_tree import run
from build_mxe_mesa import CLANG

SOURCE = Path(__file__).resolve().parents[1] / "system/mxe"
# What a program that only reads C++ and makes LLVM's code needs of Clang.
PARTS = ("Frontend", "CodeGen", "Serialization", "Sema", "Parse", "Analysis", "AnalysisLifetimeSafety", "Edit", "ASTMatchers", "AST", "APINotes", "Lex", "Driver", "Basic", "Support")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("mesa", type=Path)
    parser.add_argument("venus", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        c, extra, _ = musl_flags(args.cache.resolve(), work)

        text = (SOURCE / "msl/metal_stdlib.h").read_bytes()
        (work / "metal_stdlib.inc").write_text(",".join(str(c if c < 128 else c - 256) for c in text) + ",\n")

        def compiled(source):
            out = work / f"{source.stem}.o"
            run(f"{CLANG}++", *extra, *c, "-std=c++20", "-O2", "-fPIC", "-fno-rtti", "-fno-exceptions", "-isystem", args.mesa / "include", "-I", work,
                "-c", source, "-o", out)
            return out

        with ThreadPoolExecutor(args.jobs) as pool:
            objects = list(pool.map(compiled, [*sorted(SOURCE.glob("metal/*.cpp")), *sorted(SOURCE.glob("msl/*.cpp"))]))
        library = work / "libmetal.a"
        clang = [p for p in (args.mesa / f"clang/libclang{n}.a" for n in PARTS) if p.exists()]
        script = [f"CREATE {library}", *(f"ADDMOD {o}" for o in objects), *(f"ADDLIB {p}" for p in (*clang, args.venus / "libvenus.a")), "SAVE", "END"]
        run("ar", "-M", input="\n".join(script) + "\n", text=True)
        (args.output / "libmetal.a").write_bytes(library.read_bytes())


if __name__ == "__main__":
    main()
