#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""The desktop and programs draw on two cards at once, each with its own service (#1959, #3105).

    python3 tests/graphics/two_services.py --disk IMAGE --service graphics-service.exe \\
        --driver vulkan.dll --as-card as_card.dll --native PROGRAM --output DIR [--kernel ELF]

Both cards are stand-ins: a Vulkan driver for the processor that --as-card calls a card, see
windows_graphics_service.py. One has the address of the card with the screen, the other one
says it is a separate card. PROGRAM is tests/graphics/vulkan_probe as a program of anyOS. It
compares all numbers and pixels. Takes the UEFI image of a build and leaves it unchanged.

  1. Programs take the card of their choice, also what they start, and the automatic one is the
     separate card. Each card has one service, and both run at the same time.
  2. The service of the separate card is killed. A program on the other card draws on, and the
     next one on the separate card gets a new service.

This says nothing about two real cards.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from linux_gui import boot
from overlay_files import inject, inject_esp_kernel
from run import check

FOLDER = "/System/var/wxe/drive_c/anyos-test/"
# The one of QEMU that shows the picture, and one that is not there.
SCREEN, SEPARATE = ("00:02.0", "1234:1111"), ("01:00.0", "10de:1436")
USES = re.compile(rb"Graphics service: T\d+ uses the card ([0-9a-f:.]+)")
STARTS = re.compile(rb"Graphics service: starts with the Windows driver [^\r\n]*?(screen|separate)\.json"
                    rb"[\s\S]*?wxe spawn: '/System/bin/graphics-service.exe' -> T(\d+)")


def files_of(args, work):
    files = [(args.service, "/System/bin/graphics-service.exe"), (args.native, "/System/bin/probe-native"),
             (args.as_card, FOLDER + "driver.dll"), (args.driver, FOLDER + "real.dll")]
    lines = []
    for name, (place, model) in (("screen", SCREEN), ("separate", SEPARATE)):
        about = work / f"{name}.json"
        about.write_text(json.dumps({"file_format_version": "1.0.0",
                                     "ICD": {"library_path": ".\\driver.dll", "api_version": "1.3.0"}}))
        files.append((about, FOLDER + about.name))
        lines += [f"card={place} {model}", f"name={name}", f"vulkan=C:\\anyos-test\\{about.name}"]
    running = work / "nt.running"
    running.write_text("\n".join(lines) + "\n")
    files.append((running, "/System/Drivers/nt.model"))
    if args.wxe:
        files.append((args.wxe, "/System/bin/wxe"))
    if args.kernel:
        flat = work / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel.resolve(strict=True), flat], check=True)
        files.append((flat, "/System/kernel.bin"))
    return files


def chosen(guest, line, card, what):
    """Run a program that draws. It has to be right, and on this card."""
    before = guest.log.stat().st_size
    guest.enter(line)
    result = guest.wait(rb"PROBE (PASS|FAIL)[^\r\n]*", 90)
    check(b"PROBE PASS" in result, f"{what}: no correct picture")
    used = USES.findall(guest.log.read_bytes()[before:])
    check(used == [card[0].encode()], f"{what}: on {used}, not on {card[0]}")
    print(f"PASS {what}: {card[0]}", flush=True)


def services(guest):
    """The services for a card that have started, as (name, first thread)"""
    return [(name.decode(), int(tid)) for name, tid in STARTS.findall(guest.log.read_bytes())]


def play(guest, rounds):
    guest.command("wxe setup", expected_status=0)
    # Boot writes nt.running anew from real cards.
    guest.command("cp /System/Drivers/nt.model /System/Drivers/nt.running", expected_status=0)
    guest.command("chmod 600 /System/Drivers/nt.running", expected_status=0)
    time.sleep(2)
    chosen(guest, "/System/bin/probe-native 20", SEPARATE, "automatic")
    guest.enter("export ANYOS_GRAPHICS=saving")
    chosen(guest, "/System/bin/probe-native 20", SCREEN, "save power")
    chosen(guest, "sh -c '/System/bin/probe-native 20'", SCREEN, "what a program starts")
    guest.enter("export ANYOS_GRAPHICS=performance")
    chosen(guest, "/System/bin/probe-native 20", SEPARATE, "best performance")
    first = services(guest)
    check(sorted(name for name, _ in first) == ["screen", "separate"], f"one service for each card, not {first}")
    check(b"Graphics service: ended" not in guest.log.read_bytes(), "a service made room for the other one")

    # A long one on the card with the screen, while the other service dies.
    guest.enter("export ANYOS_GRAPHICS=saving")
    before = guest.log.stat().st_size
    guest.enter(f"/System/bin/probe-native {rounds} &")
    guest.wait(rb"uses the card " + SCREEN[0].encode(), 30)
    guest.wait(rb"PROBE ready", 60)
    guest.enter(f"kill {dict(first)['separate']}")
    guest.wait(rb"Graphics service: ended", 30)
    check(not re.search(rb"PROBE (PASS|FAIL)", guest.log.read_bytes()[before:]), "the long program was too short, use --rounds")
    check(b"PROBE PASS" in guest.wait(rb"PROBE (PASS|FAIL)[^\r\n]*", 300), "the program on the other card lost it")
    check(b"PROBE device lost" not in guest.log.read_bytes()[before:], "the program on the other card had to start again")
    print("PASS one service dies, a program on the other card draws on", flush=True)
    guest.enter("export ANYOS_GRAPHICS=performance")
    chosen(guest, "/System/bin/probe-native 20", SEPARATE, "after that on the same card")
    names = [name for name, _ in services(guest)]
    check(names.count("screen") == 1 and names.count("separate") == 2, f"wrong services: {names}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("disk", "service", "driver", "as-card", "native", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--kernel", type=Path, help="instead of the one in the image")
    parser.add_argument("--wxe", type=Path, help="WXE with the calls of the graphics service, for an older image")
    parser.add_argument("--rounds", type=int, default=20000, help="of the program that draws while a service dies")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.disk, args.output = args.disk.resolve(strict=True), args.output.resolve()
    args.output.mkdir(parents=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Two graphics services, model")
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", args.disk, disk], check=True)
        inject(args.disk, disk, files_of(args, work))
        if args.kernel:
            inject_esp_kernel(args.disk, disk, work / "kernel.bin")
        with boot(args, disk, fresh=True, qmp=str(work / "q")) as guest:
            play(guest, args.rounds)
    print("PASS two services")


if __name__ == "__main__":
    main()
