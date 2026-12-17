#!/usr/bin/env python3
"""Boot the stock UEFI image under QEMU's VT-d remapper with one E1000."""
import argparse
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time

from compat.desktop import options
from compat.run import Guest, check


def mastering(trace, enabled):
    commands = list(re.finditer(r"pci_cfg_write e1000 00:03\.0 @0x4 <- (0x[0-9a-f]+)", trace))
    check(commands and bool(int(commands[-1][1], 16) & 4) == enabled,
          "unexpected E1000 bus-master state")
    if enabled:
        check(len(commands) >= 2 and int(commands[-2][1], 16) & 4 == 0,
              "DMA not quiesced")
        check(commands[-2].end() < trace.index("vtd_reg_write addr 0x20")
              < trace.index("vtd_dmar_enable enable 1") < commands[-1].start(),
              "bus mastering not held off across VT-d setup")


def translated(trace, levels, high):
    """Verify what QEMU translated independently of the guest's serial log."""
    check("vtd_dmar_enable enable 1" in trace, "TE not observed")
    check("vtd_dmar_fault" not in trace, "unexpected DMA fault")
    # Ring descriptors are device-readable/writable. Packet pages are
    # write-only for RX and read-only for TX.
    seen = set()
    above_4g = False
    pattern = (r"vtd_iotlb_page_update .*sid 0x18 iova (0x[0-9a-f]+) "
               r"slpte (0x[0-9a-f]+) domain 0x2\b")
    for entry in re.finditer(pattern, trace):
        iova, leaf = (int(field, 16) for field in entry.groups())
        index = (iova - 0x10000000) // 4096
        check(0 <= index < 514, "unexpected translation outside NIC window")
        flags = 3 if index in (0, 257) else (2 if index < 257 else 1)
        physical = leaf & ~4095
        if physical >= 1 << 32:
            above_4g = True
        valid = 0 < physical < 1536 << 20
        if high:
            valid = 0 < physical < 1 << 30 or 4 << 30 <= physical < 4608 << 20
        check(leaf & 4095 == flags and valid and physical != iova,
              "bad DMA leaf")
        seen.add(index)
    check({0, 1, 257, 258} <= seen, "missing RX or TX remapping")
    if high:
        check(above_4g, "no high-memory DMA observed")
    print(f"PASS {levels}-level VT-d with {len(seen)} observed E1000 translations")


def verify(args):
    directory = args.output.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    log = directory / "guest.log"
    trace = directory / "translations.log"
    config = directory / "events"
    config.write_text("pci_cfg_write\nvtd_reg_write\nvtd_dmar_enable\n"
                      "vtd_dmar_fault\nvtd_iotlb_page_update\n")
    with tempfile.TemporaryDirectory() as work, socket.socket(socket.AF_UNIX) as sock:
        monitor = str(Path(work) / "monitor")
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "1536",
               "-machine", "q35,max-ram-below-4g=1G" if args.high else "q35",
               "-display", "none", "-vga", "std", "-no-reboot",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=os,format=raw,snapshot=on,file={args.image}",
               "-device", "ide-hd,drive=os,bus=ide.0",
               "-netdev", "user,id=lan,restrict=on", "-device", "e1000,netdev=lan,addr=03.0",
               "-trace", f"events={config},file={trace}",
               "-serial", f"file:{log}", "-monitor", f"unix:{monitor},server=on,wait=off"]
        if not args.absent:
            opts = f"intel-iommu,intremap=off,aw-bits={args.width}"
            if args.unsupported:
                opts += ",dma-translation=off"
            cmd.extend(["-device", opts])
        if args.bridge:
            cmd.extend(["-device", "pcie-root-port,id=rp1,chassis=1,slot=1,addr=05.0"])
        with subprocess.Popen(cmd) as proc:
            try:
                for _ in range(100):
                    if Path(monitor).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.settimeout(8)
                sock.connect(monitor)
                guest = Guest(proc, sock, log, False)
                guest.wait(rb"\[UEFI\] Framebuffer:", 20)
                time.sleep(1)
                guest.key("v" if args.ordinary else "6")
                guest.wait_login_ready(45)
                time.sleep(2)
                guest.screenshot("ready")
            finally:
                proc.terminate()
                proc.wait(timeout=10)
    data = log.read_bytes()
    events = trace.read_text()
    check(b"KERNEL PANIC" not in data, "kernel panic")
    check(b"AHCI initialized" in data, "AHCI not ready")
    if args.ordinary:
        check(b"[vt-d] active" not in data and "vtd_dmar_enable" not in events, "opt-in ignored")
    elif args.absent or args.unsupported or args.bridge:
        mastering(events, False)
        check(b"[vt-d] E1000 refused:" in data and b"E1000 NIC initialized" not in data
              and b"Intel E1000 Ethernet" not in data and "vtd_dmar_enable" not in events,
              "requested protected DMA fell back to unrestricted DMA")
    else:
        mastering(events, True)
        levels = 3 if args.width == 39 else 4
        expected = f"[vt-d] active 00:03.0 domain=2 levels={levels} pages=514"
        check(expected.encode() in data, "translation inactive")
        translated(events, levels, args.high)
    if not (args.absent or args.unsupported or args.bridge):
        check(b"DHCP: ACK received" in data, "no DHCP reply")
    print("PASS VT-d test")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    options(p, "build/diagnose/intel-vtd")
    p.add_argument("--width", type=int, choices=[39, 48], default=48)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--high", action="store_true", help="place 512 MiB above 4 GiB")
    mode.add_argument("--ordinary", action="store_true", help="boot without opting in")
    mode.add_argument("--absent", action="store_true", help="no DMAR table")
    mode.add_argument("--bridge", action="store_true", help="unsupported PCI topology")
    mode.add_argument("--unsupported", action="store_true", help="no translation support")
    verify(p.parse_args())
