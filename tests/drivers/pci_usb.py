#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Plug an xHCI controller into a running Q35 guest twice, using the same PCIe slot.

    python3 tests/drivers/pci_usb.py --build build/common-base/clean \
        --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf --output build/pci-usb

Use --inventory-only for a kernel that detects the PCI function without starting xHCI.
With --boot-controller, keep a second controller and keyboard attached throughout
the removal of the boot controller and both subsequent hot-plug cycles.
Add --reset-controller to reset the second insertion in QEMU before unplugging it.
"""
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
from common_base import DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check, guest_diagnostics

PLUG = rb"PCI: 1b36:000d plugged in at ([0-9a-f]{2}:00\.0)"
RUNNING = rb"xHCI: controller running"
KEYBOARD = rb"\[USB-HID\] registered Keyboard \(addr=(\d+), [^\n]*Xhci\)"
REMOVED = rb"PCI: 1b36:000d removed"


def machine(command):
    # Native PCIe hot-plug with an empty slot and a firmware-reserved BAR window.
    return command + [
        "-machine", "q35", "-global", "ICH9-LPC.acpi-pci-hotplug-with-bridge-support=off",
        "-device", "pcie-root-port,id=socket0,addr=7.0,chassis=1,slot=1,mem-reserve=8M",
        "-fw_cfg", "name=opt/org.anyos/verbose,string=1",
    ]


def change(guest, command, marker):
    guest.offset = guest.log.stat().st_size
    reply = guest.send(command)
    check(b"Error:" not in reply, f"{command} failed: {reply[-300:]!r}")
    return re.search(marker, guest.wait(marker, 15))


def attach_peer(guest):
    # Removing the first controller moves this one in the host registry.
    peer = change(guest, "device_add qemu-xhci,id=peer,bus=socket1,addr=0.0", PLUG)[1]
    guest.wait(RUNNING, 15)
    keyboard = change(guest, "device_add usb-kbd,id=kept,bus=peer.0,port=1", KEYBOARD)[1]
    return peer, keyboard, guest.log.stat().st_size


def check_peer(guest, peer, keyboard, offset):
    guest.offset = guest.log.stat().st_size
    guest.key("shift")
    guest.wait(rb"\[USB-HID\] dev " + keyboard + rb" \(Keyboard\) data: n=8\b", 6)
    events = guest.log.read_bytes()[offset:]
    check(keyboard not in re.findall(KEYBOARD, events), "peer keyboard registered twice")
    check(not re.search(rb"USB: removed device " + keyboard + rb" \(port ", events), "peer keyboard removed")
    check(b"HAL: unregistered PCI " + peer not in events, "peer controller removed")
    print(f"PASS keyboard {keyboard.decode()} at {peer.decode()} still receives input", flush=True)


def remove_boot_controller(guest):
    log = guest.log.read_bytes()
    check(RUNNING in log and b"xHCI USB Controller" in log, "no boot controller")
    change(guest, "device_del bootusb", REMOVED)
    guest.wait(rb"HAL: unregistered PCI [0-9a-f]{2}:00\.0 \(xHCI USB Controller\)", 15)
    time.sleep(2)
    check(b"bootusb" not in guest.send("info pci"), "boot controller still attached")
    print("PASS boot controller removed", flush=True)


def recover_keyboard(guest, debugger, base, old):
    from xhci_lost import RESET, USBCMD, write_physical

    guest.offset = guest.log.stat().st_size
    write_physical(debugger, base + USBCMD, RESET)
    guest.wait(rb"xHCI: stopped by itself, controller switched off", 15)
    guest.wait(rb"xHCI: controller runs again", 20)
    guest.wait(rb"USB: removed device " + old + rb" \(port ", 10)
    keyboard = re.search(KEYBOARD, guest.wait(KEYBOARD, 15))[1]
    guest.offset = guest.log.stat().st_size
    guest.key("shift")
    guest.wait(rb"\[USB-HID\] dev " + keyboard + rb" \(Keyboard\) data: n=8\b", 6)
    print(f"PASS keyboard {keyboard.decode()} after xHCI restart", flush=True)
    return keyboard


def exercise(guest, inventory_only, debugger):
    start = guest.log.stat().st_size
    addresses = []
    for cycle in range(2):
        controller, keyboard = f"hc{cycle}", f"kbd{cycle}"
        plugged = change(guest, f"device_add qemu-xhci,id={controller},bus=socket0,addr=0.0", PLUG)
        addresses.append(plugged[1])
        if not inventory_only:
            startup = guest.wait(RUNNING, 15)
            device = change(guest, f"device_add usb-kbd,id={keyboard},bus={controller}.0,port=1", KEYBOARD)
            address = device[1]
            if cycle and debugger:
                bars = re.findall(rb"xHCI: controller at phys 0x([0-9a-fA-F]+),", startup)
                check(len(bars) == 1, "ambiguous controller BAR")
                address = recover_keyboard(guest, debugger, int(bars[0], 16), address)
            gone = rb"USB: removed device " + address + rb" \(port "
            if cycle:
                change(guest, f"device_del {keyboard}", gone)
        change(guest, f"device_del {controller}", REMOVED)
        if not inventory_only:
            if not cycle:
                guest.wait(gone, 15)
            guest.wait(rb"HAL: unregistered PCI " + re.escape(plugged[1]) + rb" \(xHCI USB Controller\)", 15)
        # The guest prints removal before switching off the port. Allow the
        # one-second slot worker to sample its empty state before reinsertion.
        time.sleep(2)
        check(controller.encode() not in guest.send("info pci"), "PCI controller still attached")
        print(f"PASS cycle {cycle + 1} at {plugged[1].decode()}", flush=True)

    log = guest.log.read_bytes()
    events = log[start:]
    check(addresses[0] == addresses[1] and re.findall(PLUG, events) == addresses, "unexpected PCI arrivals")
    check(events.count(REMOVED) == 2, "unexpected PCI removals")
    expected = 0 if inventory_only else 2 + int(debugger is not None)
    check(events.count(RUNNING) == expected, "unexpected xHCI starts")
    check(len(re.findall(KEYBOARD, events)) == expected, "unexpected keyboard registrations")


def main():
    cli = parser()
    cli.description = __doc__
    cli.set_defaults(build=ROOT / "build/common-base/clean")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--boot-controller", action="store_true", help="remove a controller present at boot first")
    mode.add_argument("--inventory-only", action="store_true", help="expect PCI detection without a USB driver")
    cli.add_argument("--reset-controller", action="store_true", help="force recovery on second insertion")
    args = cli.parse_args()
    if args.reset_controller and not args.boot_controller:
        cli.error("--reset-controller requires --boot-controller")
    if not args.kernel or args.image or args.host_gpu:
        cli.error("provide --kernel with a clean base and standard graphics")
    base = args.build.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    check(manifest["flavor"] == "clean", "a clean baseline is required")
    print("Baseline", manifest["commit"], flush=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Drivers/PCIe USB hotplug")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    args.adjust_qemu = machine
    if args.boot_controller:
        args.adjust_qemu = lambda cmd: machine(cmd) + [
            "-device", "qemu-xhci,id=bootusb,bus=socket0,addr=0.0",
            "-device", "pcie-root-port,id=socket1,addr=8.0,chassis=2,slot=2,mem-reserve=8M"] + debug_args
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        debugger = Path(work) / "gdb" if args.reset_controller else None
        debug_args = ["-gdb", f"unix:{debugger},server=on,wait=off"] if debugger else []
        disk, flat = Path(work) / "vm.qcow2", Path(work) / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        overlay(base, disk, [(flat, "/System/kernel.bin")])
        inject_esp_kernel(base / DISK, disk, flat)
        with boot(args, disk, fresh=True, cpus=2) as guest:
            if args.boot_controller:
                peer = attach_peer(guest)
                remove_boot_controller(guest)
            exercise(guest, args.inventory_only, debugger)
            if args.boot_controller:
                check_peer(guest, *peer)
        log = guest.log.read_bytes()
        check(b"xHCI: PCI DMA stop unconfirmed" not in log, "unconfirmed PCI DMA stop")
        errors = guest_diagnostics(log)
        check(not errors, f"Guest diagnostics: {errors}")
    print("PASS PCI inventory only" if args.inventory_only else "PASS PCI xHCI and USB keyboard hotplug")


if __name__ == "__main__":
    main()
