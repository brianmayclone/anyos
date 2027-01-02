#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Static import failure and paired controls for #3002 in a disposable WXE guest."""
from contextlib import ExitStack
from pathlib import Path
import re
import subprocess
import tempfile

from common_base import DISK, ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

NOT_FOUND = 0xC0000135
DIAGNOSTIC = b'wxe run: missing required DLL "probe3002.dll" (0xc0000135)\n'


def verify(log, path, bits, missing, end):
    abi = {32: b"pe32", 64: b"pe32+"}[bits]
    launches = re.findall(rb"wxe spawn: '" + re.escape(path.encode()) +
                          rb"' -> T(\d+) \(" + re.escape(abi) + rb",", log)
    check(len(launches) == 1, f"missing or ambiguous launch of {path}")
    tid = launches[0]
    exits = re.findall(rb"wxe run: process (\d+) exited with (\d+)\b", log)
    expected = NOT_FOUND if missing else end
    check(exits == [(tid, str(expected).encode())], f"{path} expected {expected:#x}, got {exits}")
    errors = re.findall(rb'wxe loader: T(\d+) missing required DLL "([^"]+)" \(0xc0000135\)', log)
    check(errors == ([(tid, b"probe3002.dll")] if missing else []), f"{path}: {errors}")
    print("PASS", path, int(tid), hex(expected))


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    args = cli.parse_args()
    args.persistent_overlay = True
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp, ExitStack() as cleanup:
        folder = Path(tmp)
        subprocess.run(["bash", Path(__file__).with_suffix(".sh"), folder], check=True)
        files = [(f, "/check/" + f.relative_to(folder).as_posix())
                 for f in folder.glob("*/*/*") if f.suffix in (".dll", ".exe")]
        if args.kernel:
            files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
        disk = args.output / "test.qcow2"
        cleanup.callback(disk.unlink, missing_ok=True)
        overlay(base, disk, files)
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, args.kernel.resolve(strict=True))
        results = []
        expected = {}
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup", expected_status=0)
            for bits in (32, 64):
                for case in ("direct", "chain", "system", "call"):
                    for variant in ("control", "missing"):
                        path = f"/check/{bits}/{variant}/{case}.exe"
                        error = f"/err{bits}{variant}"
                        redirect = case == "chain"
                        fails = variant == "missing" and case in ("direct", "chain")
                        end = {32: 127, 64: 55}[bits] if case == "call" else 0  # only when it is called
                        log = guest.command("wxe run " + path + (" 2> " + error if redirect else ""))
                        if redirect:
                            expected[error] = DIAGNOSTIC if variant == "missing" else b""
                        (args.output / f"{bits}-{case}-{variant}.log").write_bytes(log)
                        # write_fd_kernel also echoes PTY writes to the verbose serial log.
                        # For 2> the shell drains that stream to a file. Check its bytes below.
                        echoes = log.replace(b"\r\n", b"\n").count(DIAGNOSTIC)
                        if redirect and variant == "missing":
                            check(echoes <= 1, f"{path}: duplicate diagnostic")
                        else:
                            check(echoes == int(fails), f"{path}: stderr diagnostic")
                        results.append((log, path, bits, fails, end))
            guest.command("sync", expected_status=0)
        actual = read(disk, list(expected))
        check(actual == expected, f"wrong or missing redirected diagnostics: {actual!r}")
        print("PASS redirected stderr", actual)
        for result in results:
            verify(*result)


if __name__ == "__main__":
    main()
