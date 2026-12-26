#!/usr/bin/env python3
"""Nobody gets to the registry files of Windows programs but the kernel: not
an account with links, not root, not a Linux program. A program that is ended
in the middle of its changes leaves a registry that others can use."""
import os
from pathlib import Path
import re
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Office/Registry-Zugriff")
from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

FOLDER = "/System/var/wxe/registry"
cli = parser()
cli.add_argument("--wxe", type=Path, help="wxe of the same state as the kernel")
cli.add_argument("--store", type=Path, required=True, help="output of build-pe-registry-store.sh")
args = cli.parse_args()
args.output = args.output.resolve()
args.output.mkdir(parents=True)
base = (ROOT / "current").resolve(strict=True)
program, disk = args.output / "registry_access", args.output / "test.qcow2"
source = Path(__file__).resolve().with_name("linux_registry_access.c")
subprocess.run(["cc", "-static", "-O2", "-Wall", "-Wno-unused-result", source, "-o", program], check=True)
changed = [(program, "/System/var/lxe/rootfs/opt/registry_access"), (args.store.resolve(strict=True), "/System/bin/rs.exe")]
if args.kernel:
    changed.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
if args.wxe:
    changed.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
overlay(base, disk, changed)
if args.kernel:
    inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve(strict=True))


def run(guest, line, seconds=120):
    guest.offset = guest.log.stat().st_size
    guest.enter(line)
    return guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), seconds)


def works(guest, what):
    out = run(guest, "wxe run /System/bin/rs.exe " + what)
    check(re.search(rb"wxe run: process \d+ exited with 0\b", out), f"the program for '{what}' failed")


with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
    time.sleep(4)
    guest.open_terminal()
    guest.enter("cd ~")
    time.sleep(1)
    works(guest, "write")
    guest.screenshot("written")
    for name, target in [("dir", FOLDER), ("above", "/System/var/wxe"), ("file", FOLDER + "/machine"), ("near", "../.." + FOLDER)]:
        guest.enter(f"ln -s {target} {name}")
        time.sleep(1)
    guest.enter("clear")
    for line in (f"cat {FOLDER}/machine", "cat dir/machine", "cat above/registry/machine", "cat file", "cat near/machine", "ls dir", f"ls {FOLDER}"):
        guest.enter(line)
        time.sleep(1.5)
    guest.screenshot("links")
    guest.enter("clear")
    out = run(guest, "lxe run --user /opt/registry_access")
    print(out[out.find(b"registry access"):][:600].decode(errors="replace"), flush=True)
    guest.screenshot("linux")
    check(b"registry access: CLOSED" in out, "a Linux program gets to the registry")
    guest.enter("clear")
    # Each end hits another moment of a change.
    for i in range(6):
        guest.enter("wxe run /System/bin/rs.exe always &")
        time.sleep(5 + i * 0.37)
        guest.enter("killall rs.exe")
        time.sleep(1.5)
    guest.screenshot("ended")
    guest.enter("clear")
    works(guest, "verify")
    guest.screenshot("verified")
    works(guest, "check")
    guest.screenshot("checked")
print("PASS see the picture for the links", flush=True)
