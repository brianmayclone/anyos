#!/usr/bin/env python3
"""Measure the independent Debian llama.cpp CPU harness inside LXE."""
from hashlib import sha256
from pathlib import Path
import re
import shutil
import subprocess

from linux_gui import HERE, boot, check, parser, stage

# These are the greedy token IDs for the TinyStories fixtures in libinfer.
FIXTURES = {
    "stories260K.gguf": (
        "270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d",
        b"432 383 286 261 376 298 315 421 395 317 426 338 401 396 267 337 410 408 419 292 411 322 265 282"),
    "stories15M-q8_0.gguf": (
        "2eda49203f2f044f3dddf29a7dd7cc861ef5a0340f518a19613d73ba6d9c06b6",
        b"29892 727 471 263 2217 7826 4257 365 2354 29889 2296 18012 304 1708 5377 297 278 6575 845 457 29889 3118 2462 29892"),
}


def prepare(args, opt):
    prefix = args.models / "llama/usr"
    lib = prefix / "lib/x86_64-linux-gnu"
    target = opt / "ggml-test"
    target.mkdir(parents=True)
    subprocess.run(["cc", "-std=c99", "-O2", "-march=x86-64-v2", "-I", prefix / "include",
                    "-I", prefix / "include/llama", HERE.parents[1] / "libs/libinfer/tests/llama_cpu.c",
                    "-L", lib / "llama", "-L", lib, "-Wl,-rpath-link," + str(lib), "-lllama",
                    "-lggml", "-o", target / "llama_cpu"], check=True)
    backend = f"libggml-cpu-{args.backend}.so"
    # Keep this Linux runtime private. Never replace the guest's libc or loader.
    for source in [lib / "llama/libllama.so.0", lib / "libggml.so.0", lib / "libggml-base.so.0",
                   lib / "ggml/backends0" / backend]:
        shutil.copyfile(source, target / source.name)
    for name in ["ld-linux-x86-64.so.2", "libc.so.6", "libm.so.6", "libstdc++.so.6",
                 "libgcc_s.so.1", "libgomp.so.1"]:
        shutil.copyfile(args.runtime / name, target / name)
    for name, (digest, _) in FIXTURES.items():
        path = args.models / name
        check(sha256(path.read_bytes()).hexdigest() == digest, f"unexpected checksum for {name}")
        shutil.copyfile(path, target / name)
    (opt / "bench.sh").write_text(f"""set -eu
cd /opt/ggml-test
for model in {' '.join(FIXTURES)}; do
    ./ld-linux-x86-64.so.2 --library-path /opt/ggml-test ./llama_cpu "$model" /opt/ggml-test/{backend}
done
""")


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--models", type=Path, help="TinyStories files and extracted llama/usr")
    cli.add_argument("--runtime", type=Path, default=Path("/usr/lib/x86_64-linux-gnu"))
    cli.add_argument("--backend", choices=["haswell", "sse42"], default="haswell")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    if not args.image and not args.models:
        cli.error("Supply --models or an already prepared --image")
    if args.image:
        disk = args.image
    else:
        disk = stage(args, lambda root, opt: prepare(args, opt))
        with boot(args, disk, install=True) as guest:
            guest.bootstrap()
    with boot(args, disk) as guest:
        data = guest.command("lxe run /bin/sh /opt/bench.sh", 180)
        check(b"EXCEPTION:" not in data, "guest exception")
        for model, (_, ids) in FIXTURES.items():
            marker = f"model {model} backend /opt/ggml-test/libggml-cpu-{args.backend}.so"
            block = data.partition(marker.encode())[2].partition(b"\nmodel ")[0]
            check(b"generated ids " + ids in block, f"unexpected {model} result")
            measured = re.search(rb"total [0-9.]+ ms, [0-9.]+ tokens/s across 744 tokens", block)
            median = re.search(rb"median [0-9.]+ ms,", block)
            check(measured and median, f"incomplete measurements for {model}")
            print(model, args.backend, median[0].decode(), measured[0].decode(), flush=True)
        guest.screenshot("results")


if __name__ == "__main__":
    main()
