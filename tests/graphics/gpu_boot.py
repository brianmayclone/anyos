#!/usr/bin/env python3
"""Boot a prepared anyOS UEFI test image on standard VGA, with no GPU passthrough."""
import argparse
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from linux_gui import boot, check

KEYS = {"normal": ("v",), "stage": ("7",), "amd": ("esc", "8"), "nvidia": ("esc", "9")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--fresh", action="store_true", help="Select the user on a new image")
    parser.add_argument("--mode", choices=KEYS, default="stage")
    parser.add_argument("--expect", choices=["complete", "missing", "damaged"], default="complete",
                        help="Expected firmware state in a RAM-only test")
    parser.add_argument("--pci-handoff", choices=["armed", "absent", "off"],
                        help="Check the optional GPU PCI inventory in a disposable Q35 guest")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, args.image, boot_keys=KEYS[args.mode], fresh=args.fresh) as guest:
        data = guest.log.read_bytes()
        result = guest.command("gpuinfo --video")
        for line in (data + result).splitlines():
            line = re.sub(rb"^\[\d+\]\s+", b"", line)
            if line.startswith((b"GOP owner", b"GPU-", b"AMD:", b"NVIDIA:", b"[UEFI] Boot entry", b"RAM test", b"Video ")):
                print(line.decode(errors="replace"))
        owner = re.search(rb"GOP owner PCI ([0-9a-f]{2}:[0-9a-f]{2}\.[0-7])", data)
        check(owner and b"PCI " + owner[1] + b" 1234:1111 class=03" in data,
              "GOP device path disagrees with the PCI scan")
        check(b"hardware-avc420=false" in result and b"hardware-avc420=true" not in result,
              "standard VGA must have no encoder")
        if args.pci_handoff == "armed":
            capture = re.search(rb"UEFI inventory Ok\(Status \{ functions: (\d+), flush_failed: 0, "
                                rb"armed_before: (\d+), armed_after: (\d+)", data)
            check(capture and all(int(n) > 0 for n in capture.groups()),
                  "expected active firmware DMA and a complete PCI inventory")
            check(b"[gpu-pci] firmware DMA handoff withheld" in data,
                  "active DMA passed the handoff gate")
            check(b"[gpu-pci] AMD-Vi read-only address bits Ok(" in data,
                  "AMD-Vi controller was not validated")
        elif args.pci_handoff == "absent":
            check(b'UEFI inventory Err("no PCI handoff record")' in data
                  and b"[gpu-pci] firmware DMA handoff withheld" in data
                  and b"[gpu-pci] AMD-Vi read-only" not in data,
                  "legacy boot must leave the controller untouched")
        elif args.pci_handoff == "off":
            check(b"[gpu-pci]" not in data, "unexpected PCI handoff request")
        if args.mode == "stage":
            expected = {"complete": b"00000006", "missing": b"00000400", "damaged": b"00000100"}[args.expect]
            for vendor in (b"amd", b"nvidia"):
                check(re.search(rb"GPU-STAGE " + vendor + rb" checks=" + expected + rb" .* released=true", data),
                      f"unexpected staging result for {vendor!r}")
                check(re.search(rb"RAM test " + vendor.upper() + rb" .* checks=" + expected, result),
                      "user report differs from kernel")
            check(b"GPU-INIT " not in data, "RAM check entered device initialization")
        else:
            check(b"GPU-STAGE " not in data and b"RAM test " not in result, "unexpected staging")
            if args.mode != "normal":
                check(b"GPU-INIT " + args.mode.capitalize().encode() + b" matches=0 active=false" in data,
                      "missing adapter was not rejected")
            else:
                check(b"GPU-INIT " not in data and b'params="verbose"' in data,
                      "normal boot entered GPU initialization")
        print(f"PASS {args.mode} with standard VGA and a working desktop")


if __name__ == "__main__":
    main()
