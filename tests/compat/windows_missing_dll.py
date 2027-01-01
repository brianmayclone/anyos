#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Static import failure and paired controls for #3002 in a disposable WXE guest."""
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

NOT_FOUND = 0xC0000135


def verify(log, path, bits, missing):
    abi = {32: b"pe32", 64: b"pe32+"}[bits]
    launches = re.findall(rb"wxe spawn: '" + re.escape(path.encode()) +
                          rb"' -> T(\d+) \(" + re.escape(abi) + rb",", log)
    check(len(launches) == 1, f"missing or ambiguous launch of {path}")
    tid = launches[0]
    exits = re.findall(rb"wxe run: process (\d+) exited with (\d+)\b", log)
    expected = NOT_FOUND if missing else 0
    check(exits == [(tid, str(expected).encode())], f"{path} expected {expected:#x}, got {exits}")
    errors = re.findall(rb'wxe loader: T(\d+) missing required DLL "([^"]+)" \(0xc0000135\)', log)
    check(errors == ([(tid, b"probe3002.dll")] if missing else []), f"{path}: {errors}")
    print("PASS", path, int(tid), hex(expected))


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        folder = Path(tmp)
        subprocess.run(["bash", Path(__file__).with_suffix(".sh"), folder], check=True)
        files = [(f, "/check/" + f.relative_to(folder).as_posix())
                 for f in folder.glob("*/*/*") if f.suffix in (".dll", ".exe")]
        if args.kernel:
            files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
        disk = folder / "test.qcow2"
        overlay(base, disk, files)
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, args.kernel.resolve(strict=True))
        results = []
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup", expected_status=0)
            for bits in (32, 64):
                for case in ("direct", "chain"):
                    for variant in ("control", "missing"):
                        path = f"/check/{bits}/{variant}/{case}.exe"
                        log = guest.command("wxe run " + path)
                        (args.output / f"{bits}-{case}-{variant}.log").write_bytes(log)
                        results.append((log, path, bits, variant == "missing"))
        for result in results:
            verify(*result)


if __name__ == "__main__":
    main()
