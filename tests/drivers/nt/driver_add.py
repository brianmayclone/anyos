#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Add driver packages the way Device Manager does it, in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/driver_add.py --graphics viogpudo/w11/amd64 --network NetKVM/w11/amd64 \\
        --kernel KERNEL.elf --output DIR

Both folders come unchanged from virtio-win. A graphics package is stored and
does not start. The network driver takes its card at once and gives it back.
"""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "tests/compat"))
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from package import AT, STORE, Second
from setup_handover import programs

CARD = f"{AT} 1af4:1050"
# Behind a port of PCI Express, where a card can be reset. Without a reset the
# driver of anyOS only returns at the next start.
NIC = "01:00.0 1af4:1041"


# Answers one request on its standard input.
PAGE = """import sys
while sys.stdin.buffer.readline().strip():
    pass
sys.stdout.write("HTTP/1.0 200 OK\\r\\nContent-Length: 2\\r\\n\\r\\nok")
"""


def digest(folder, *parts):
    """As `Package::digest` in libdevices: name and content of every stored file."""
    files = [next(p for p in folder.iterdir() if p.suffix == part) for part in parts]
    each = b"".join(hashlib.sha256(data).digest() for p in files for data in (p.name.encode(), p.read_bytes()))
    return hashlib.sha256(each).hexdigest()


def run(args, work):
    base = args.base.resolve(strict=True)
    built = programs(work, base / "buildsystem/anyelf", ("sysupdate", "driverctl", "wxe"))
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    files = [(flat, "/System/kernel.bin"), *((path, f"/System/bin/{name}") for name, path in built.items())]
    keep = lambda folder: [p for p in folder.iterdir() if p.is_file() and p.suffix != ".pdb"]
    files += [(p, f"/System/gfx/net/{p.name}") for p in keep(args.network)]
    files += [(p, f"/System/gfx/good/{p.name}") for p in keep(args.graphics)]
    files += [(p, f"/System/gfx/unsigned/{p.name}") for p in keep(args.graphics) if p.suffix != ".cat"]
    files += [(p, f"/System/gfx/changed/{p.name}") for p in keep(args.graphics) if p.suffix != ".sys"]
    driver = next(p for p in args.graphics.iterdir() if p.suffix == ".sys")
    broken = bytearray(driver.read_bytes())
    broken[len(broken) // 2] ^= 1
    (work / "broken.sys").write_bytes(broken)
    files.append((work / "broken.sys", f"/System/gfx/changed/{driver.name}"))
    disk = work / "vm.qcow2"
    overlay(base, disk, files)
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Treiber hinzufügen"
    nic = "virtio-net-pci,netdev=n0"
    # Without the internet: System Update would fetch both drivers by itself.
    page = work / "page.py"
    page.write_text(PAGE)
    boot = argparse.Namespace(guestfwd=f"tcp:10.0.2.100:80-cmd:{sys.executable} {page}", output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: [*c[:c.index(nic) - 1], "-machine", "q35",
                                                     "-device", "pcie-root-port,id=nicport,addr=9",
                                                     "-device", nic + ",bus=nicport", *c[c.index(nic) + 1:],
                                                     "-device", "virtio-gpu-pci,id=second,addr=8"])
    linux_gui.Guest = Second
    whole = digest(args.graphics, ".inf", ".cat", ".sys")
    bare = digest(args.graphics, ".inf", ".sys")
    network = digest(args.network, ".inf", ".cat", ".sys")
    log = args.output / "verify.log"
    with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
        def ask(order, text, status):
            out = guest.command(f"sysupdate {order}", 120, expected_status=status)
            linux_gui.check(text in out, f"{order}: {out!r}")
            print("PASS", text.decode() + ":", order[:60], flush=True)

        def online():
            out = guest.command("curl -s http://10.0.2.100/", 60, expected_status=0)
            linux_gui.check(b"ok" in out, f"no network: {out!r}")

        other = "0" * 64
        ask(f"driver-add signed {CARD} {other} /System/gfx/good", b"UPDATE ERROR changed", 1)
        ask(f"driver-add signed {CARD} {whole} /System/gfx/changed", b"UPDATE ERROR changed", 1)
        ask(f"driver-add unsigned {CARD} {whole} /System/gfx/good", b"UPDATE ERROR signature", 1)
        ask(f"driver-add unsigned {CARD} {bare} /System/gfx/unsigned", b"UPDATE ERROR signature", 1)
        ask(f"driver-add signed {CARD} {bare} /System/gfx/unsigned", b"UPDATE ERROR signature", 1)
        guest.command(f"ls {STORE}", 20, expected_status=2)
        ask(f"driver-add signed {CARD} {whole} /System/gfx/good", b"GRAPHICS STORED", 0)
        guest.command(f"ls {STORE}/{driver.name}", 20, expected_status=0)
        guest.command("ls /System/Drivers/download", 20, expected_status=2)
        ask(f"driver-add signed {CARD} {whole} /System/gfx/good", b"UPDATE ERROR installed", 1)
        ask(f"driver-remove {CARD}", b"GRAPHICS REMOVED", 0)
        guest.command(f"ls {STORE}", 20, expected_status=2)
        linux_gui.check(b"VioGpuDod: loaded" not in log.read_bytes(), "the graphics driver started")
        print("PASS the graphics driver never started", flush=True)

        online()
        ask(f"driver-add signed {NIC} {other} /System/gfx/net", b"UPDATE ERROR changed", 1)
        ask(f"driver-add signed {NIC} {network} /System/gfx/net", b"DRIVER STARTED", 0)
        guest.wait(b"NT driver: network adapter ready", 30)
        online()
        print("PASS the network works with the Windows driver", flush=True)
        ask(f"driver-remove {NIC}", b"DRIVER RETURNED", 0)
        online()
        print("PASS the network works with the driver of anyOS again", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--graphics", type=Path, required=True)
    cli.add_argument("--network", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
