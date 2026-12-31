# SPDX-License-Identifier: MIT
"""One offline 7-Zip startup trial, twice in the same freshly installed guest.

TMPDIR=/dev/shm python3 tests/compat/windows_7zip_measure.py INSTALLER --base CLEAN --output NEW_DIR
The first and reopened measurements include launcher and UI startup. Input,
screenshots and process exits only validate each sample after first_present.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

from PIL import Image

from common_base import overlay
from linux_gui import MEMORY, boot
from run import check
from windows_7zip_close import DRIVE, SHA256, close_manager
from windows_7zip_start import launch_markers, launch_ns
from windows_apps import FAULT


ROWS = ("Computer", "Documents")


def selected(screen):
    """The names of the first two rows that have the blue selection."""
    names = []
    for i, name in enumerate(ROWS):
        # Between the icon and the end of the shorter name
        row = screen.crop((218, 325 + 23 * i, 290, 348 + 23 * i)).convert("RGB")
        pixels = row.tobytes()
        blue = sum(b > 128 and b > r + 64 and b > g + 64
                   for r, g, b in zip(pixels[::3], pixels[1::3], pixels[2::3]))
        if 2 * blue > row.width * row.height:
            names.append(name)
    return names


def selection(guest, name):
    """Check that the arrows move the selection between Computer and Documents."""
    for i, (key, row) in enumerate((("down", "Documents"), ("up", "Computer"), ("down", "Documents"))):
        guest.key(key)
        tag = f"{name}-{i}-{key}"
        guest.screenshot(tag)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{tag}.png")) as screen:
            check(screen.size == (1024, 768), "expected 1024x768")
            names = selected(screen)
        check(names == [row], f"{row} should be selected after {key}, not {names}")


def trial(guest):
    guest.command("wxe setup")
    block = guest.command(f"wxe run {DRIVE}/setup.exe /S", expected_status=0)
    check(re.findall(rb"wxe run: process \d+ exited with (\d+)\b", block) == [b"0"],
          "installer failed")
    # command and finish_windows stop partway through the shell child's
    # exit record. Wait for its newline even when the pipe read was split.
    guest.wait(rb"\n", 5)
    offsets = [guest.offset]
    for name in ("first", "reopen"):
        close_manager(guest, name, exercise=selection)
        guest.wait(rb"\n", 5)
        offsets.append(guest.offset)
    return offsets


def results(log, timings, offsets):
    check(not re.search(FAULT + rb"|\[FATAL\]", log), "guest diagnostic")
    a, b, end = offsets
    check(0 < a < b < end <= len(log), "invalid command positions")
    if timings is None:
        launch_markers(log, a, b)
        launch_markers(log, b, end)
        return dict(functional_only=True)
    return dict(first_ns=launch_ns(log, timings, a, b),
                reopen_ns=launch_ns(log, timings, b, end))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installer", type=Path)
    parser.add_argument("--base", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--functional-only", action="store_true",
                        help="validate both starts without recording serial receipt times")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "expected clean baseline")
    check(MEMORY == 6144 and not os.getenv("GUEST_SCREEN"), "expected 6144 MiB and standard VGA")
    check(Path(tempfile.gettempdir()).resolve() == Path("/dev/shm"), "use TMPDIR=/dev/shm")
    check(shutil.disk_usage("/dev/shm").free >= 2 * 2**30, "insufficient shared memory")
    available = int(re.search(r"^MemAvailable:\s+(\d+)", Path("/proc/meminfo").read_text(), re.M)[1])
    check(available >= (MEMORY + 2048) * 1024, "insufficient host memory")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Windows/7-Zip start")
    out = args.output.resolve()
    out.mkdir(mode=0o700, parents=True)
    timings = None if args.functional_only else []
    with tempfile.TemporaryDirectory(dir="/dev/shm") as tmp:
        args.output = Path(tmp)
        args.persistent_overlay = args.nvme = True
        setup = args.output / "setup.exe"
        setup.write_bytes(args.installer.read_bytes())
        check(hashlib.sha256(setup.read_bytes()).hexdigest() == SHA256, "expected 7z2501-x64.exe")
        disk = args.output / "vm.qcow2"
        overlay(base, disk, [(setup, DRIVE + "/setup.exe")])
        try:
            with boot(args, disk, fresh=True, online=False, cpus=4, serial_timings=timings) as guest:
                offsets = trial(guest)
        finally:
            for path in args.output.glob("verify*"):
                if path.suffix in (".log", ".png"):
                    shutil.copyfile(path, out / path.name)
            if timings is not None:
                (out / "receipt.json").write_text(json.dumps(timings))
    info = dict(commit=meta["commit"], image=meta["sha256"], installer=SHA256, offsets=offsets)
    (out / "inputs.json").write_text(json.dumps(info))
    print(json.dumps({**info, **results((out / "verify.log").read_bytes(), timings, offsets)}))


if __name__ == "__main__":
    main()
