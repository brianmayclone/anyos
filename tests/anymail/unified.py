"""Check unified inbox ownership and unchanged stored flags on a disposable offline guest."""
import argparse
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from guest_probe import build_probe
from linux_gui import boot


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--base", type=Path, default=ROOT / "build/common-base/current")
    parser.add_argument("--anyelf", type=Path)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    probe = build_probe(
        args.output, args.anyelf or base / "buildsystem/anyelf",
        Path(__file__).with_suffix(".rs"), "mailunified", ["libdb_client"],
    )
    disk = args.output / "vm.qcow2"
    overlay(base, disk, [(probe, "/System/bin/mailunified")])
    with boot(args, disk, fresh=True, online=False) as guest:
        if b"MAIL_UNIFIED_OK" not in guest.command("mailunified", timeout=90):
            raise RuntimeError("Unified inbox check did not finish")
        print("MAIL_UNIFIED_OK")


if __name__ == "__main__":
    main()
