#!/usr/bin/env python3
"""Offline KDRV build and two-device boot test. Never install on live hardware."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
from compat.desktop import desktop
from compat.run import check

SAMPLE = REPO / "examples/drivers/pci_identity"
DEVICES = ("pci-testdev,addr=10", "pci-testdev,addr=11")


def make_image(args, root, disk, label):
    size = 4096 if not disk.exists() else disk.stat().st_size // (1 << 20)
    with (args.work / (label + ".mk")).open("w") as stream:
        subprocess.run([args.build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        args.build / "bootx64.efi", "--kernel", args.kernel, "--output", disk,
                        "--image-size", str(size), "--sysroot", root], stdout=stream, check=True)
    args.output = args.work / label
    args.image = disk


def build_in_lxe(args, tmp):
    # The source image must be an offline LXE self-build disk, not a live system.
    disk = tmp / "lxe.img"
    subprocess.run(["cp", "--reflink=auto", "--sparse=always", args.lxe_image, disk], check=True)
    root = tmp / "update"
    opt = root / "System/var/lxe/rootfs/opt"
    for src in [REPO / "x86_64-anyos.json", REPO / "kernel/src/drivers/kdrv/abi.rs",
                *(REPO / "buildsystem/anyelf/src" / n for n in ("anyelf.h", "anyelf.c", "convert.c")),
                *(SAMPLE / n for n in ("Cargo.toml", "Cargo.lock", "Info.conf", "link.ld",
                                        "src/main.rs", "build.sh"))]:
        dst = opt / "kdrv" / src.relative_to(REPO)
        dst.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(src, dst)
    shutil.copyfile(HERE / "selfhost.sh", opt / "kdrv.sh")
    make_image(args, root, disk, "lxe")
    with desktop(args, reboot=True, memory_mib=4096) as (guest, _):
        out = guest.command("lxe run /bin/bash /opt/kdrv.sh", 600)
        check(b"KDRV_SELFHOST_BUILD_OK" in out, "LXE build failed")
        for file in ("Info.conf", "driver.kdrv"):
            digest = hashlib.sha256((args.work / "Identity.ddv" / file).read_bytes()).hexdigest()
            check((digest + "  " + file).encode() in out, f"LXE and host differ for {file}")
            print(f"PASS LXE and host match for {file} {digest}")


def test_driver(args, tmp):
    root = tmp / "sysroot"
    shutil.copytree(args.build / "sysroot", root, symlinks=True)
    obj = tmp / "read.o"
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", REPO / "include", "-c", HERE / "pci_read.c",
                    "-o", obj], check=True)
    subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", root / "System/bin/probe"], check=True)
    drivers = root / "System/Drivers"
    sample = args.work / "Identity.ddv"
    # Boot with an intentionally unmatched manifest. The same binary must
    # become eligible by changing the package metadata alone.
    bundle = drivers / "bus/Identity.ddv"
    shutil.copytree(sample, bundle)
    manifest = bundle / "Info.conf"
    manifest.write_text(manifest.read_text().replace("1b36:0005", "1b36:fffa"))
    make_image(args, root, tmp / "miss.img", "miss")
    with desktop(args, extra_devices=DEVICES) as (guest, _):
        out = guest.command("ai devices", 30)
        check(out.count(b"PCI 1b36:0005") == 1, "wrong missing-device report")
        check(b"Identity.ddv" not in guest.log.read_bytes(), "unmatched module loaded")
        print("PASS no match, one advisory for two identical devices")

    # Category order is deterministic even when readdir order is not.
    # The failing module maps the same number of pages as the valid one.
    shutil.copyfile(sample / "Info.conf", manifest)
    mismatch = drivers / "gpu/Mismatch.ddv"
    shutil.copytree(sample, mismatch)
    metadata = mismatch / "Info.conf"
    metadata.write_text(metadata.read_text().replace("abi=2.0", "abi=1.0"))
    bad = drivers / "storage/Invalid.ddv"
    shutil.copytree(sample, bad)
    with (bad / "driver.kdrv").open("r+b") as output:
        output.seek(8)
        output.write((65535).to_bytes(4, "little"))
    shutil.copytree(args.work / "Decline.ddv", drivers / "input/Decline.ddv")
    shutil.copytree(sample, drivers / "system/Duplicate.ddv")
    make_image(args, root, tmp / "matched.img", "matched")
    with desktop(args, extra_devices=DEVICES) as (guest, _):
        log = guest.log.read_bytes()
        check(log.count(b"Mismatch.ddv: manifest and image ABI differ") == 2,
              "manifest ABI mismatch not rejected")
        check(log.count(b"Invalid.ddv: unsupported KDRV") == 2, "wrong ABI not rejected")
        check(log.count(b"Decline.ddv init returned -2") == 2, "failed probe not retried")
        check(log.count(b"pci_identity: config ID verified") == 2, "missing PCI probes")
        check(b"Duplicate.ddv" not in log, "duplicate driver bound")
        addresses = re.findall(rb"KDRV: mapped .*?\.ddv/driver.kdrv at (0x[0-9a-f]+)", log)
        check(len(addresses) == 4 and addresses[0] == addresses[1] and addresses[2] == addresses[3]
              and addresses[0] != addresses[2], f"wrong reuse or instance layout {addresses!r}")
        devices = guest.command("ai devices", 30)
        check(b"PCI 1b36:0005" not in devices, "stale advisory")
        out = guest.command("probe", 30)
        check(b"KDRV PASS PCI 1b36:0005 slots 10 11 10" in out, "device read failed")
        check(not re.search(rb"PANIC|Thread Crash Report|EXCEPTION:", guest.log.read_bytes()),
              "guest fault")
        print("PASS ABI rejection, rollback, rebinding, isolated instances and DevFS reads")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--build", type=Path, default=REPO / "build")
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--lxe-image", type=Path,
                        help="also build on an offline Linux self-hosting disk copy")
    args = parser.parse_args()
    args.kernel = args.kernel or args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf"
    args.work = Path(tempfile.mkdtemp(prefix="kdrv-", dir=args.build))
    print(args.work, flush=True)
    with (args.work / "build.log").open("w") as stream:
        for flags in (["--decline"], []):
            subprocess.run(["bash", SAMPLE / "build.sh", args.work, *flags], check=True,
                           stdout=stream, stderr=subprocess.STDOUT)
    with tempfile.TemporaryDirectory(dir=args.work) as tmp:
        test_driver(args, Path(tmp))
        if args.lxe_image:
            build_in_lxe(args, Path(tmp))


if __name__ == "__main__":
    main()
