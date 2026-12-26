#!/usr/bin/env python3
"""A Linux program swaps a folder for a link while it opens files in it. That
must not lead to the files of the account outside of the Linux base."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE/Verknüpfungen")
from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

args = parser().parse_args()
args.output = args.output.resolve()
args.output.mkdir(parents=True)
base = (ROOT / "current").resolve(strict=True)
program, disk = args.output / "late_link", args.output / "test.qcow2"
source = Path(__file__).resolve().with_name("linux_late_link.c")
subprocess.run(["cc", "-static", "-O2", "-Wall", "-Werror", source, "-o", program], check=True)
changed = [(program, "/System/var/lxe/rootfs/opt/late_link")]
if args.kernel:
    changed.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
overlay(base, disk, changed)
if args.kernel:
    inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve(strict=True))

with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
    time.sleep(4)
    guest.open_terminal()
    for line in ("cd ~", "echo hidden > secret.txt"):
        guest.enter(line)
        time.sleep(1)
    home = "/Users/brian"
    guest.offset = guest.log.stat().st_size
    guest.enter(f"lxe run --user /opt/late_link {home}")
    out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 240)
    print(out[out.find(b"late link"):][:200].decode(errors="replace"), flush=True)
    guest.enter("ls")
    time.sleep(2)
    guest.screenshot("home")
    check(b"late link: PASS" in out, "a link that appears late leads out of the Linux base")
    guest.offset = guest.log.stat().st_size
    guest.enter("cat secret.txt planted")
    time.sleep(2)
print("PASS a link that appears late does not lead out of the Linux base", flush=True)
