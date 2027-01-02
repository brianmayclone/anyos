#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check offline System Update eligibility for two synthetic Intel PCI functions.

Use --sysupdate for the filtered updater. Add --driverctl with one or more
extracted --gmm, --nhi and --old directories to record how the release tool
handles their INF files. The legacy package check expects the 0.7.12302 kernel. Omit --sysupdate for a package-only run. The PCI
model supplies identity and register storage, not working hardware.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

REPO = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(REPO / "tests/compat"), str(REPO / "tests")]
import linux_gui
from common_base import DISK, overlay
from drivers.pci_card import Card, Server, config_space
from overlay_files import inject_esp_kernel
from package import Second
from run import check, guest_diagnostics

DEVICES = {"gmm": (0x0e, 0x1911), "nhi": (0x0f, 0x15bf)}
# Check the metadata-only INF before installing the older package on the same slot.
PACKAGES = {"gmm": ("gmm", "skylakesystemgmm.inf"), "nhi": ("nhi", "tbthostcontroller.inf"),
            "old": ("gmm", "gmm.inf")}


class SystemGuest(Second):
    # The unmodified baseline Settings dialog lists both synthetic functions.
    dialog_height = 516


def prepare(args, work):
    base = args.base.resolve(strict=True)
    metadata = json.loads((base / "manifest.json").read_text())
    check(metadata["flavor"] == "clean", "use a clean common base")
    print("Baseline", metadata["commit"], flush=True)
    files = [(path.resolve(strict=True), f"/System/bin/{name}")
             for name in ("sysupdate", "driverctl") if (path := getattr(args, name))]
    if args.compositor:
        files.extend([(args.compositor.resolve(strict=True), "/System/compositor/compositor"),
                      (args.settings.resolve(strict=True), "/Applications/Settings.app/Settings")])
    commands = []
    for name, (device, inf) in PACKAGES.items():
        folder = getattr(args, name)
        if not folder:
            continue
        folder = folder.resolve(strict=True)
        check((folder / inf).is_file(), f"missing {folder / inf}")
        for path in sorted(folder.rglob("*")):
            check(not path.is_symlink(), f"unexpected link {path}")
            if path.is_file():
                files.append((path, f"/System/{name}/{path.relative_to(folder)}"))
        slot, _ = DEVICES[device]
        commands.append((name, f"driverctl package-install 00:{slot:02x}.0 /System/{name}/{inf}"))
    disk = work / "vm.qcow2"
    if args.kernel:
        flat = work / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        files.append((flat, "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, flat)
    return disk, commands


def models(sockets):
    servers = []
    extra = []
    for name, (slot, device) in DEVICES.items():
        bars = {0: (4096, 4)}
        config = config_space(0x8086, device, (0x17aa, 0x22b5), 1, bars, kind=0x088000)
        server = Server(Card(config, bars), sockets / name)
        # Both endpoints share the same memory backend.
        *memory, flag, spec = server.arguments(linux_gui.MEMORY)
        if not servers:
            extra.extend([*memory[:-1], "q35," + memory[-1]])
        extra.extend([flag, json.dumps(dict(json.loads(spec), id=name, addr=f"{slot:x}.0"))])
        servers.append(server)
    return servers, extra


def probe(guest, name, command):
    print(command, flush=True)
    finished = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
    out, status, _, start = guest._command_exit(command, finished, 120)
    results = [line for line in out[start:].splitlines() if line.startswith((b"error: ", b"DRIVER "))]
    check(len(results) == 1, f"missing or ambiguous package result in {guest.log}")
    result = results[0]
    print(f"exit {status}", result.decode(errors="replace"), flush=True)
    if name == "old":
        check(status == 0 and result == b"DRIVER STARTED", "legacy package did not reach activation")
        # DRIVER STARTED only means that the worker was scheduled.
        stopped = b"NT driver: driver needs a missing framework function, device stopped"
        if stopped not in out[start:]:
            guest.wait(stopped, 45)
        trace = guest.log.read_bytes().split(b"NT driver IntelGMM: loaded at ", 1)
        check(len(trace) == 2 and b"NT driver: KMDF function 71 is missing" in trace[1].split(stopped)[0],
              "expected the 0.7.12302 IntelGMM framework failure")
        print("PASS reproduced IntelGMM stop at KMDF function 71")
    else:
        check(status == 1 and result == b"error: This package has no driver for this device that anyOS can use.",
              f"unexpected package result {result!r}")


def run(args, work, sockets):
    disk, commands = prepare(args, work)
    servers, extra = models(sockets)
    args.adjust_qemu = lambda cmd: cmd + extra
    if not args.compositor:
        linux_gui.Guest = SystemGuest
    with linux_gui.boot(args, disk, fresh=True, online=False, cpus=2) as guest:
        log = guest.log.read_bytes().lower()
        if args.compositor:
            check(b"spawn: '/applications/settings.app'" not in log, "unexpected device setup at login")
            print("PASS desktop opened without automatic device setup")
        for slot, device in DEVICES.values():
            address = f"00:{slot:02x}.0"
            entry = f"PCI {address} 8086:{device:04x} class=08:80"
            check(entry.lower().encode() in log, f"missing {entry} in {guest.log}")
            print("PASS guest inventory", entry, flush=True)
            if args.sysupdate:
                for action in ("windows-driver", "windows-install"):
                    out = guest.command(f"sysupdate {action} {address}", 90)
                    check(b"DRIVER NONE" in out.splitlines(), f"not filtered, see {guest.log}")
                print("PASS excluded before catalog lookup", address, flush=True)
        for name, command in commands:
            probe(guest, name, command)
        if args.old and args.sysupdate:
            result = guest.command("sysupdate driver-remove 00:0e.0 8086:1911", 90)
            check(any(line in (b"DRIVER REMOVED", b"DRIVER GONE", b"DRIVER RETURNED")
                      for line in result.splitlines()), "manual GMM removal failed")
            print("PASS manual removal of legacy GMM package")
    for server in servers:
        check(not server.failure, str(server.failure))
    errors = guest_diagnostics((args.output / "verify.log").read_bytes())
    check(not errors, f"guest diagnostics {errors}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/clean")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, help="kernel ELF")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--sysupdate", type=Path)
    cli.add_argument("--compositor", type=Path)
    cli.add_argument("--settings", type=Path)
    cli.add_argument("--driverctl", type=Path)
    for name, (_, inf) in PACKAGES.items():
        cli.add_argument(f"--{name}", type=Path, help=f"extracted folder with {inf}")
    args = cli.parse_args()
    if bool(args.compositor) != bool(args.settings):
        cli.error("provide both --compositor and --settings to check first login")
    packages = any(getattr(args, name) for name in PACKAGES)
    if packages != bool(args.driverctl) or not (args.sysupdate or packages):
        cli.error("provide --sysupdate and/or --driverctl with extracted packages")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Drivers/Intel GMM and Thunderbolt offers")
    with tempfile.TemporaryDirectory(dir=args.output) as tmp, tempfile.TemporaryDirectory() as short:
        run(args, Path(tmp), Path(short))
