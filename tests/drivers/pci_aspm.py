"""Read both ends of a Q35 link without enabling ASPM."""
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import DISK, overlay
import linux_gui
from linux_gui import boot, parser
from unittest.mock import patch
from overlay_files import inject_esp_kernel
from run import check, guest_diagnostics


def verify(log, switch=False, legacy=False):
    pairs = re.findall(rb"PCIe ASPM pair (\S+) -> (\S+)", log)
    links = re.findall(rb"PCIe ASPM (\S+) type=(\d+) support=([0-3]) control=([0-3])\r?$", log, re.M)
    print("Link ends", links, "pairs", pairs)
    root = b"00:07.0"
    check(b"PCI " + root + b" 1b36:000c class=06:04" in log, "wrong Q35 root port")

    def unique(slot, identity):
        pattern = rb"PCI ([0-9a-f]{2}:" + re.escape(slot) + rb") " + re.escape(identity)
        found = re.findall(pattern, log)
        check(len(found) == 1, f"expected unique PCI function for {identity!r}")
        check(not found[0].startswith(b"00:"), "unexpected root bus")
        return found[0]

    nic = unique(b"00.0", b"8086:10d3 class=02:00")
    expected = {root: b"4", nic: b"0"}
    topology = [(root, nic)]
    if switch:
        up = unique(b"00.0", b"104c:8232 class=06:04")
        down = unique(b"01.0", b"104c:8233 class=06:04")
        check(up[:2] < down[:2] < nic[:2], "invalid switch bus order")
        expected.update({up: b"5", down: b"6"})
        topology = [(root, up), (down, nic)]
    for addr, kind in expected.items():
        check([t for a, t, _, _ in links if a == addr] == [kind], f"wrong link end {addr!r}")
    related = [(a, b) for a, b in pairs if a in expected or b in expected]
    check(sorted(related) == sorted(topology), "wrong or ambiguous physical links")
    missing = re.findall(rb"PCIe ASPM (\S+) unavailable\r?$", log, re.M)
    check(not any(addr in expected for addr in missing), "contradictory link state")
    if legacy:
        port = b"00:08.0"
        device = unique(b"00.0", b"8086:100e class=02:00")
        check(b"PCI " + port + b" 1b36:000c class=06:04" in log, "missing second root port")
        check([t for a, t, _, _ in links if a == port] == [b"4"], "missing second port sample")
        check(missing.count(device) == 1 and port not in missing, "wrong unavailable marker")
        check(not any(a == device for a, _, _, _ in links), "invented legacy link values")
        check(not any(port in pair or device in pair for pair in pairs), "invented legacy pair")
        print("PASS unavailable", device)
    check(not guest_diagnostics(log), "guest diagnostics")


def main():
    cli = parser()
    cli.add_argument("--flat", required=True, type=Path)
    cli.add_argument("--switch", action="store_true", help="place a PCIe switch before the NIC")
    cli.add_argument("--legacy", action="store_true", help="add a conventional PCI NIC on a second root port")
    args = cli.parse_args()
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    disk = args.output / "vm.qcow2"
    overlay(base, disk, [(args.flat.resolve(), "/System/kernel.bin")])
    inject_esp_kernel(base / DISK, disk, args.flat)
    devices = ["-machine", "q35", "-device", "pcie-root-port,id=port7,addr=7.0,chassis=1"]
    bus = "port7"
    if args.switch:
        devices += [
            "-device", "x3130-upstream,id=up,bus=port7,addr=0.0",
            "-device", "xio3130-downstream,id=down,bus=up,addr=1.0,chassis=2,slot=1",
        ]
        bus = "down"
    if args.legacy:
        devices += [
            "-device", "pcie-root-port,id=port8,addr=8.0,chassis=3",
            "-device", "e1000,bus=port8,addr=0.0",
        ]
    args.adjust_qemu = lambda cmd: cmd + devices + ["-device", f"e1000e,bus={bus},addr=0.0"]
    # Enumeration precedes login. Keep normal authentication and preview,
    # leaving any first-login device dialog untouched.
    with patch.object(linux_gui.Guest, "open_terminal", lambda self: None):
        with boot(args, disk, fresh=True, cpus=2) as guest:
            log = guest.log
    verify(log.read_bytes(), args.switch, args.legacy)
    print("PASS root port and endpoint snapshots")


if __name__ == "__main__":
    main()
