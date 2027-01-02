#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""How far a maker's unmodified Wi-Fi driver gets with a modelled card in a VM.

    python3 tests/drivers/nt/wifi_card.py --card mt7921 --package DIR --image mtkwl6ex.sys \\
        --base DIR --kernel KERNEL.elf --output DIR [--seconds 60] [--trace 1]

The card has the numbers and registers of the real one as far as its model goes,
see tests/drivers/pci_card.py. It has no radio. This computer's own cards are
not used. The result is a list of steps and a log of the registers.
"""
import argparse
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parents[1] / "compat"), str(HERE.parent), str(HERE.parent / "mediatek")]
from run import Guest  # noqa: E402, of tests/compat, before others change the path
import air  # noqa: E402
from card import MediaTek  # noqa: E402
from common_base import DISK, overlay  # noqa: E402
from intel_card import Intel9260  # noqa: E402
from overlay_files import inject_esp_kernel  # noqa: E402
from pci_card import Server  # noqa: E402

MEMORY = 3072


CARDS = {"mt7921": (lambda t: MediaTek(0x7961, t), "14C3:7961"),
         "mt7922": (lambda t: MediaTek(0x7922, t), "14C3:7922"),
         "ac9260": (Intel9260, "8086:2526")}
NOTED = re.compile(rb"NT driver|NT |PANIC|panicked|EXCEPTION|FATAL|WLAN|mt79|wifi|networks|BSSID", re.I)


def settings(inf, config, work):
    """What an installation from the INF file sets for this card, read by the same library as in anyOS."""
    library, reader = work / "liblibinf.rlib", work / "inf_values"
    build = ["rustc", "--edition", "2021", "-O"]
    subprocess.run([*build, "--crate-type", "rlib", "--crate-name", "libinf", "-o", library,
                    HERE.parents[2] / "libs/libinf/src/lib.rs"], check=True)
    subprocess.run([*build, "--extern", f"libinf={library}", "-o", reader, HERE / "inf_values.rs"], check=True)
    numbers = struct.unpack_from("<HH", config) + struct.unpack_from("<HH", config, 0x2c) + (config[8],)
    text = subprocess.run([reader, inf, *(f"{n:x}" for n in numbers)], check=True, capture_output=True, text=True).stdout
    return "".join(line + "\n" for line in text.splitlines() if line.startswith("value="))


def search(guest, path, log, join):
    """Sign in, and let the system search for networks and join the one of `air.py`."""
    with socket.socket(socket.AF_UNIX) as monitor:
        monitor.settimeout(8)
        for _ in range(100):
            if path.exists() or guest.poll() is not None:
                break
            time.sleep(.1)
        try:
            monitor.connect(str(path))
            system = Guest(guest, monitor, log, False)
            system.login(False)
            steps = [f'wifi connect "{air.NAME.decode()}" "{air.PASSWORD.decode()}"'] if join else []
            for command in ["wifi scan", *steps, "wifi status"]:
                print(f"$ {command}", system.command(command, timeout=60).decode(errors="replace")[-1500:], sep="\n")
        except (OSError, RuntimeError, AssertionError) as error:
            print(f"the search did not finish: {type(error).__name__}: {error}")


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--card", choices=CARDS, required=True)
    cli.add_argument("--package", type=Path, required=True, help="folder with the driver and its firmware")
    cli.add_argument("--image", help="the driver; without it the one of anyOS gets the files")
    cli.add_argument("--files", default="*.bin", help="what the driver loads from its folder")
    cli.add_argument("--inf", type=Path, help="INF file whose settings the driver gets")
    cli.add_argument("--base", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--seconds", type=int, default=60)
    cli.add_argument("--trace", type=int, default=1)
    cli.add_argument("--search", action="store_true", help="sign in and search for networks")
    cli.add_argument("--join", action="store_true", help="the same, and join the modelled network")
    args = cli.parse_args()
    work = args.output.resolve()
    work.mkdir(parents=True, exist_ok=True)
    make, ids = CARDS[args.card]
    wanted = sorted(args.package.glob(args.files))
    folder = "/System/Drivers/wifi/"
    if args.image:
        (work / "driver.conf").write_text(
            f"service={args.card}\nimage={args.image}\nclass=ndis\nreplace=yes\ntrace={args.trace}\nmatch={ids}\n"
            + (settings(args.inf, make(None).config, work) if args.inf else ""))
        folder = f"/System/Drivers/nt/{args.card}/"
        wanted += [args.package / args.image, work / "driver.conf"]
    flat, disk, log = work / "kernel.bin", work / "vm.qcow2", work / "guest.log"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    disk.unlink(missing_ok=True)
    base = args.base.resolve(strict=True)
    overlay(base, disk, [(flat, "/System/kernel.bin"),
                         *((f, folder + f.name) for f in wanted)])
    inject_esp_kernel(base / DISK, disk, flat)
    short = Path(tempfile.mkdtemp())
    try:
        with (work / "registers.log").open("w", buffering=1) as trace:
            card = make(trace)
            server = Server(card, short / "card")
            guest = subprocess.Popen([
                "qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", str(MEMORY),
                *server.arguments(MEMORY), "-display", "none", "-vga", "std", "-no-reboot", "-nic", "none",
                "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                "-drive", f"if=none,id=os,format=qcow2,cache=unsafe,file={disk}",
                "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0", "-serial", f"file:{log}",
                "-monitor", f"unix:{short / 'monitor'},server=on,wait=off"],
                stdout=(work / "qemu.log").open("w"), stderr=subprocess.STDOUT)
            if args.search or args.join:
                search(guest, short / "monitor", log, args.join)
            end = time.monotonic() + (5 if args.search or args.join else args.seconds)
            while time.monotonic() < end and guest.poll() is None:
                time.sleep(1)
            ran = guest.poll() is None
            guest.terminate()
            guest.wait(20)
    finally:
        disk.unlink(missing_ok=True)
        flat.unlink(missing_ok=True)
        shutil.rmtree(short, ignore_errors=True)
    if not ran:
        print("QEMU ended early:", *(work / "qemu.log").read_text(errors="replace").splitlines()[:8], sep="\n  ")
    for line in log.read_bytes().splitlines():
        if NOTED.search(line):
            print("  ", line.decode(errors="replace")[:220])
    print(f"guest ran to the end: {ran}, interrupts of the card: {card.interrupts}, model error: {server.failure}")
    if hasattr(card, "commands"):
        print(f"firmware loaded: {card.loaded} bytes, started: {card.started}, commands: {len(card.commands)}")
    elif hasattr(card, "loaded"):
        print(f"firmware loaded: {card.loaded} bytes in {card.parts} parts")


if __name__ == "__main__":
    main()
