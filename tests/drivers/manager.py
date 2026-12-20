"""Install a reviewed sample on a private overlay, check binding, remove and reboot."""
import hashlib
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from guest_probe import build_probe
from linux_gui import boot, parser


def main():
    args = parser().parse_args()
    base = (ROOT / "build/common-base/current").resolve(strict=True)
    print("Baseline", base.name)
    out = args.output = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    disk = out / "driver.qcow2"
    tool = build_probe(out, base / "buildsystem/anyelf", Path(__file__).with_suffix(".rs"), "drivercheck")
    subprocess.run(["bash", ROOT / "examples/drivers/pci_identity/build.sh", out / "sample"], check=True)
    sample = out / "sample/Identity.ddv"
    files = [(tool, "/System/bin/drivercheck")]
    changed = out / "unapproved.conf"
    changed.write_bytes((sample / "Info.conf").read_bytes() + b"\n")
    files.append((changed, "/Unapproved.ddv/Info.conf"))
    files.append((sample / "driver.kdrv", "/Unapproved.ddv/driver.kdrv"))
    approved = out / "approved.sha256"
    hashes = []
    for name in ("Info.conf", "driver.kdrv"):
        files.append((sample / name, "/Identity.ddv/" + name))
        hashes.append(hashlib.sha256((sample / name).read_bytes()).hexdigest())
    approved.write_text("".join(hashes) + "\n")
    files.append((approved, "/System/Drivers/approved.sha256"))
    overlay(base, disk, files)
    args.persistent_overlay = True
    args.qemu = out / "qemu"
    args.qemu.write_text('#!/bin/sh\nexec qemu-system-x86_64 "$@" -device pci-testdev,addr=10 -device pci-testdev,addr=11\n')
    args.qemu.chmod(0o700)
    for phase in ("install", "remove", "verify"):
        with boot(args, disk, fresh=True, online=False) as guest:
            result = guest.command("drivercheck " + phase, timeout=60)
            if b"MANAGED_DRIVER_OK" not in result:
                raise RuntimeError(phase)
        (out / "verify.log").rename(out / (phase + "-boot.log"))
        print("PASS", phase)


if __name__ == "__main__":
    main()
