#!/usr/bin/env python3
"""The tests of a graphics module for the Hardware Lab, see docs/hardware-lab.md.

    python3 tests/lab/graphics.py --driver i915 --root ROOT --device 0000:00:02.0 --output DIR
    python3 scripts/lab/lab.py run DIR/start/job.json --on NAME --output build/lab

ROOT comes from linux_root.py. Each test gets a folder in DIR with its image, manifest and
job. With --model the job uses tests/drivers/intel_gpu.py instead of a card,
to rehearse it here. The image has no desktop, so nothing covers the serial log:

    start     the driver starts, the copy engine moves 4 MiB, the card is given back
    buffers   a program without libraries maps memory, copies it and waits for the card
    desktop   the way from the desktop to the screen, without a monitor: more than 300
              areas of all sizes, and every pixel of the picture is compared
    programs  Mesa names the card and compares 4032 pixels off the triangle edge

A test has passed only when the card was given back, and it has failed only
after that too. This way no guest is ended while its card works. Each test is a
start of its own, so one that hangs does not hold up the others. A program is
ended after 90 seconds, a guest after seven minutes.
"""
import argparse
import json
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
from module_boot import build_image

RELEASED = "linuxkpi: devices released"
# Nothing works any more after these, so nobody has to wait for the card.
STOPPED = r"KERNEL PANIC|driver stopped|Module: [^\n]*failed"
COPIED = {"i915": r"copy engine: result 0, 0 of \d+ words wrong", "amdgpu": "linuxkpi: started"}
COPIED["nouveau"] = COPIED["i915"]
NAMED = {"i915": r"Mesa Intel\(R\)", "amdgpu": "AMD", "nouveau": "NV(K|[0-9A-F]+)"}
BUFFERS = {"i915": "gpu_client.c", "amdgpu": "amd_client.c", "nouveau": "nouveau_client.c"}
LIMIT = "limit 90"


def i915_chip(value):
    if not re.fullmatch("[0-9a-fA-F]{4}", value) or value == "0000":
        raise argparse.ArgumentTypeError("expected four hexadecimal digits, e.g. 9B41")
    return value.upper()


def programs(chip=None):
    gles = "EGL_PLATFORM=surfaceless /usr/bin/gles"
    if chip:
        gles += " --i915-chip " + chip
    return ["/usr/bin/vulkaninfo --summary", gles]


def program_result(driver, custom=False, chip=None):
    pattern = COPIED[driver]
    if chip:
        pattern += rf"[\s\S]*GLES device: /dev/dri/renderD128 i915 8086:{chip}\b"
    pattern += r"[\s\S]*GLES renderer: [^\n]*" + NAMED[driver]
    if not custom:
        pattern += (r"[\s\S]*GLES submitted, error 0\b"
                    r"[\s\S]*GLES picture: 0 of 4032 pixels wrong, error 0\b")
    return pattern + r"[\s\S]*CLIENT PASS"


def commit():
    say = lambda *words: subprocess.run(["git", "-C", ROOT, *words], check=True, capture_output=True, text=True).stdout.strip()
    if say("status", "--porcelain", "--untracked-files=no"):
        print("Warning: there are changes that are in no commit", file=sys.stderr)
    return say("rev-parse", "HEAD")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--driver", choices=COPIED, default="i915")
    parser.add_argument("--i915-chip", type=i915_chip, help="require this Intel chip on the EGL render node")
    parser.add_argument("--module", type=Path, help="build/amdgpu/DRIVER.mod")
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--device", action="append", default=[], help="PCI address on the rented computer")
    parser.add_argument("--model", type=Path, metavar="SOCKET")
    parser.add_argument("--without", action="store_true", help="rehearse a computer without the card")
    parser.add_argument("--run", action="append", help="other programs for the last test")
    parser.add_argument("--file", action="append", default=[], metavar="SOURCE=TARGET", help="such as firmware")
    parser.add_argument("--acpi", type=Path, help="table with the video BIOS")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.i915_chip and (args.driver != "i915" or args.run or args.without):
        parser.error("--i915-chip requires the default i915 programs and a device or model")
    if bool(args.device) + bool(args.model) + args.without != 1:
        parser.error("name a device or a model, or --without")
    module = args.module or ROOT / f"build/amdgpu/{args.driver}.mod"
    args.output.mkdir(parents=True, exist_ok=True)
    more = ["-acpitable", f"file=@files/{args.acpi.name}"] if args.acpi else []
    if args.model:
        more += ["-object", "memory-backend-memfd,id=ram,size=4096M,share=on", "-machine", "memory-backend=ram", "-device",
                 json.dumps({"driver": "vfio-user-pci", "addr": "2.0", "socket": {"type": "unix", "path": str(args.model.resolve())}})]
    tests = []
    copied, passed = COPIED[args.driver], r"[\s\S]*CLIENT PASS"
    pictures = r"[\s\S]*desktop copies: result 0, \d+ areas, 0 pixels wrong"
    for name, wait, client, commands, good in (
            ("start", "3", None, [], copied),
            ("desktop", "3", None, [], copied + pictures),
            ("buffers", "p", BUFFERS[args.driver], [], copied + passed),
            ("programs", "p", "run_client.c", [LIMIT, *(args.run or programs(args.i915_chip))],
             program_result(args.driver, bool(args.run), args.i915_chip))):
        with tempfile.TemporaryDirectory(prefix="anyos-lab-", dir=args.output) as work:
            work = Path(work)
            (work / "unload").write_text(wait)
            files = [f"{work / 'unload'}=System/etc/linuxkpi-unload", *args.file]
            if name == "desktop":
                files.append(f"{work / 'unload'}=System/etc/linuxkpi-desktop")
            image = build_image(work, args.build, [module], files, client=client and ROOT / "tests/drivers" / client, root=args.root if commands else None, commands=commands)
            folder = args.output / name
            folder.mkdir(exist_ok=True)
            image.replace(folder / "anyos.img")
        test = {"name": name, "expect": rf"{good}[\s\S]*{RELEASED}", "fail": rf"{STOPPED}|\A(?![\s\S]*{good})[\s\S]*{RELEASED}", "timeout": 420, "qemu": more}
        job = {"title": f"{args.driver}: {name}", "image": "anyos.img", "devices": args.device, "memory": 4096, "tests": [test]}
        if args.acpi:
            shutil.copy(args.acpi, folder)
            job["files"] = [args.acpi.name]
        (folder / "job.json").write_text(json.dumps(job, indent=1) + "\n")
        (folder / "manifest.json").write_text(json.dumps({"commit": commit()}) + "\n")
        tests.append(folder / "job.json")
    print("\n".join(map(str, tests)))


if __name__ == "__main__":
    main()
