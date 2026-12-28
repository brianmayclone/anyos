"""Runs ARM64 Linux programs in anyOS, one after the other."""
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE.parent / "wxe-arm64"))


def add_options(parser):
    parser.add_argument("--image", type=Path, help="run in anyOS with this image")
    parser.add_argument("--kernel", type=Path, default=ROOT / "build/arm64/kernel.elf")
    parser.add_argument("--cpu", default="max", help="processor to emulate, for example cortex-a72")
    parser.add_argument("--log", type=Path, help="keeps the serial log here")


def run(work, options, folder, build, commands):
    """`build` fills /opt/`folder`, where each command starts. Returns whether one failed."""
    import image
    files = work / "add/System/var/lxe/rootfs/opt" / folder
    files.mkdir(parents=True)
    build(files)
    disk = work / "test.img"
    subprocess.run(["cp", "--sparse=always", options.image, disk], check=True)
    subprocess.run([(ROOT / "build/arm64/tools/mkimage").resolve(), "--arm64", "--image-size", str(disk.stat().st_size >> 20),
                    "--sysroot", "add", "--output", disk.name], cwd=work, check=True, stdout=subprocess.DEVNULL)
    failed = []

    def programs(guest):
        image.sign_in(guest)
        for program, *arguments in commands:
            guest.enter(" ".join((f"lxe run /opt/{folder}/{program}", *arguments)))
            start = rf"{folder}/{program}' -> T(\d+) ".encode()
            thread = re.search(start, guest.wait(start, 30))[1]
            end = rb"lxe exit: tid=" + thread + rb" parent=\d+ code=(\d+)"
            code = int(re.search(end, guest.wait(end, 180))[1])
            print("FAIL" if code else "PASS", f"{program} {' '.join(arguments)} in anyOS, exit {code}", flush=True)
            failed.append(code != 0)
            time.sleep(1)

    try:
        image.check(work, options.kernel, programs, cpu=options.cpu, memory="2G")
    finally:
        if options.log and (work / "serial").exists():
            shutil.copyfile(work / "serial", options.log)
    return any(failed)
