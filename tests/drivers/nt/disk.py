#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Write and read a volume through an unmodified Windows disk driver in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/disk.py --driver viostor.sys --kernel KERNEL.elf --output DIR

viostor.sys of virtio-win serves a second disk. The first start copies random
data to its exFAT volume, the second one reads it from there. The data must be
the same, and fsck.exfat must find no fault on the volume.
"""
import argparse
from http.server import ThreadingHTTPServer
import os
from pathlib import Path
import re
import subprocess
import sys
import threading

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "tests/compat"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import linux_gui
import network
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

CONF = "service=viostor\nimage=viostor.sys\nclass=storport\nmatch=1AF4:1001\nmatch=1AF4:1042\n"
START, SIZE = 1 << 20, 512 << 20


def volume(path, part):
    with part.open("wb") as out:
        out.truncate(SIZE)
    subprocess.run(["mkfs.exfat", "-L", "DATA", part], check=True, stdout=subprocess.DEVNULL)
    with path.open("wb") as out:
        out.truncate(START + SIZE + (1 << 20))
    subprocess.run(["sfdisk", "-q", path], input=f"label: dos\nstart={START // 512}, size={SIZE // 512}, type=7\n",
                   text=True, check=True)
    subprocess.run(["dd", f"if={part}", f"of={path}", "bs=1M", "seek=1", "conv=notrunc,sparse", "status=none"], check=True)


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--driver", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/clean")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--programs", type=int, default=0, help="so many compute meanwhile, without a pause")
    cli.add_argument("--limit", type=int, default=120, metavar="SECONDS", help="for each transfer")
    args = cli.parse_args()
    work = args.output.resolve()
    work.mkdir(parents=True, exist_ok=True)
    disk, second, part, flat = (work / n for n in ("vm.qcow2", "second.img", "part.img", "kernel.bin"))
    disk.unlink(missing_ok=True)
    volume(second, part)
    (work / "driver.conf").write_text(CONF)
    folder = "/System/Drivers/nt/viostor/"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    base = args.base.resolve(strict=True)
    overlay(base, disk, [(work / "driver.conf", folder + "driver.conf"), (args.driver, folder + "viostor.sys"),
                         (flat, "/System/kernel.bin")])
    inject_esp_kernel(base / DISK, disk, flat)
    server = ThreadingHTTPServer(("127.0.0.1", 0), network.Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://10.0.2.2:{server.server_port}/data"
    boot = argparse.Namespace(output=work, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              netdev="user,id=n0", adjust_qemu=lambda c: c + [
                                  # The start keeps changes of other disks only until its end.
                                  "-drive", f"if=none,id=second,format=raw,snapshot=off,file={second}",
                                  "-device", "virtio-blk-pci,drive=second,addr=9"])
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "Windows disk driver"
    try:
        for step in ("write", "read"):
            try:
                with linux_gui.boot(boot, disk) as guest:
                    log = (work / "verify.log").read_bytes()
                    linux_gui.check(b"NT driver viostor: loaded" in log, "the Windows driver did not start")
                    # The driver makes its disk known after those of the system.
                    places = re.findall(rb"\[auto-mount\] \S+ -> (/Volumes/\S+)", log)
                    linux_gui.check(len(places) == 1, f"expected one volume, found {places}")
                    place = places[0].decode()
                    network.compute(guest, args.programs)
                    if step == "write":
                        for i in range(4):
                            guest.command(f"curl -s -o {place}/data{i} {url}", args.limit)
                        guest.command("sync", 60)
                    else:
                        for i in range(4):
                            guest.command(f"curl -s -T {place}/data{i} {url}", args.limit)
            finally:
                log = (work / "verify.log").read_bytes()
                (work / f"{step}.log").write_bytes(log)
                for line in log.splitlines():
                    if b"NT driver" in line or b"auto-mount" in line:
                        print("  ", line.decode(errors="replace"))
            linux_gui.check(b"NT driver: exception" not in log, "the Windows driver failed")
        same = len(network.returned) == 4 and all(r == network.DATA for r in network.returned)
        linux_gui.check(same, "data changed on the disk")
        subprocess.run(["dd", f"if={second}", f"of={part}", "bs=1M", "skip=1", f"count={SIZE >> 20}", "status=none"], check=True)
        subprocess.run(["fsck.exfat", "-n", part], check=True)
    finally:
        for file in (disk, second, part):
            file.unlink(missing_ok=True)
    print(f"PASS 4 times {len(network.DATA) >> 20} MiB written, read after a restart", flush=True)


if __name__ == "__main__":
    main()
