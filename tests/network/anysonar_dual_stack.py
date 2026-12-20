"""Run anySonar health and radar workers in private, restricted IPv6 VM networks."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
import time
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot
from qmp_mouse import pointer


def capture_ui(guest, output):
    guest.enter("/Applications/anysonar.app/anysonar --page 6")
    spawn = rb"spawn: '/Applications/anysonar.app(?:/anysonar)?' -> T(\d+) "
    result = guest.wait(rb"PERM_NEEDED for |" + spawn)
    if b"PERM_NEEDED" in result:
        guest.wait(rb"\[permdialog\] entering event loop", 12)
        time.sleep(.7)
        guest.key("ret")
        result = guest.wait(spawn)
    tid = re.findall(spawn, result)[-1]
    guest.wait(rb"first_present tid=" + tid + rb"\b", 25)
    time.sleep(2)
    guest.send(f'screendump "{output / "health-ready.ppm"}"')
    with pointer(guest, str(output / "qmp.sock")) as mouse:
        mouse((900, 100), "left-down", "left-up")
    # Local gateway and configured-DNS probes have bounded timeouts.
    time.sleep(20)
    guest.send(f'screendump "{output / "health-completed.ppm"}"')
    with pointer(guest, str(output / "qmp.sock")) as mouse:
        mouse((850, 500), *["wheel-down"] * 6)
    time.sleep(.6)
    guest.send(f'screendump "{output / "health-history.ppm"}"')
    with pointer(guest, str(output / "qmp.sock")) as mouse:
        mouse((120, 190), "left-down", "left-up")
    time.sleep(3)
    guest.send(f'screendump "{output / "radar.ppm"}"')
    guest.key("alt-f4")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base", "kernel", "app", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--ipv6-only", action="store_true")
    parser.add_argument("--ui", action="store_true", help="capture the completed health and radar pages")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    base = args.base.resolve(strict=True)
    kernel = args.kernel.resolve(strict=True)
    files = [(kernel, "/System/kernel.bin"), (args.app.resolve(strict=True), "/System/bin/anysonartest")]
    if args.ui:
        files.append((args.app.resolve(strict=True), "/Applications/anysonar.app/anysonar"))
    disk = output / "vm.qcow2"
    overlay(base, disk, files)
    inject_esp_kernel(base / "anyos-uefi.img", disk, kernel)
    manifest = json.loads((base / "manifest.json").read_text())
    (output / "baseline.json").write_text(json.dumps({
        "baseline": manifest,
        "injected": {guest: hashlib.sha256(local.read_bytes()).hexdigest() for local, guest in files},
        "esp_kernel": hashlib.sha256(kernel.read_bytes()).hexdigest(),
        "ipv6_only": args.ipv6_only,
        "network": {"restrict": True, "ipv4_gateway_override": None if args.ipv6_only else "10.0.2.2"},
    }, indent=2) + "\n")
    opts = SimpleNamespace(output=output, qemu="qemu-system-x86_64",
                           ovmf="/usr/share/qemu/OVMF.fd", host_gpu=None,
                           ipv6_only=args.ipv6_only)
    # Restrict QEMU slirp: the app exercises only the virtual local network.
    with boot(opts, disk, fresh=True, online=False, qmp=output / "qmp.sock" if args.ui else None) as guest:
        loaded = re.search(rb"Found kernel:.*?\(0x([0-9A-Fa-f]+) bytes\)", (output / "verify.log").read_bytes())
        if loaded is None or int(loaded[1], 16) != kernel.stat().st_size:
            raise RuntimeError("UEFI loaded an unexpected kernel copy")
        # Restricted slirp DHCP deliberately omits the default gateway. Supply
        # the virtual router explicitly to exercise valid dual-stack health
        # while the hypervisor still blocks access outside this isolated VM.
        if not args.ipv6_only:
            guest.command("route default via 10.0.2.2")
        command = "anysonartest --dual-selftest"
        if args.ipv6_only:
            command += " --ipv6-only"
        result = guest.command(command, timeout=180)
        (output / "result.log").write_bytes(result)
        required = (b"SONAR_DUAL_ACCEPTANCE_OK", b"SONAR_DUAL_CANCELLATION_OK")
        if any(marker not in result for marker in required) or b"SONAR_DUAL_ACCEPTANCE_FAIL" in result:
            raise RuntimeError("native health/radar acceptance failed")
        if args.ui:
            capture_ui(guest, output)
    print("PASS native IPv6 health and radar (" + ("IPv6-only" if args.ipv6_only else "dual stack") + ")")


if __name__ == "__main__":
    main()
