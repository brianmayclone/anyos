#!/usr/bin/env python3
"""Exercise x86 AP startup, IPI masks, scheduler stress and optional desktop load.

From the repository root run python3 tests/smp64.py after building the UEFI image.
Use --case large for an opt-in 1 TiB sparse guest on a host with enough
virtual address space. Guest RAM is committed only as touched. The test
boots the OS and runs CPU workloads, without filling all advertised RAM.
Requires Linux/KVM and OVMF. QEMU uses a disposable disk snapshot per boot.
"""
import argparse
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time

from compat.run import Guest, check


# Three sockets with seven cores have non-contiguous physical APIC IDs.
# Exercise the secondary TSC_AUX reader and the MMIO-only fallback as well.
CASES = {
    "single": ("1", "host"),
    "sparse": ("21,sockets=3,cores=7,threads=1", "host"),
    "lookup": ("35", "host,-rdpid"),
    "lapic": ("4", "host,-rdpid,-rdtscp"),
    "full": ("64", "host"),
    "numa": ("64", "host"),
    "limit": ("65", "host"),
}
FATAL = re.compile(rb"EXCEPTION|PANIC|SPIN TIMEOUT|SHOOTDOWN TIMEOUT|failed to start|SCHEDSTRESS: FAIL")


def stress(guest, count):
    guest.wait(rb"\[UEFI\] Framebuffer:")
    time.sleep(.35)
    for key in ["esc", "down", "down", "down", "down", "ret"]:
        guest.key(key)
    guest.wait(rb'Boot entry: .*schedstress', 15)
    out = guest.wait(rb"SCHEDSTRESS: (PASS|FAIL)[^\n]*\n", 120)
    check(b"PASS spawned=1920 completed=1920 worst_leftover=0" in out, "worker failure")
    if count > 1:
        check(b"SCHEDSTRESS: IRQ-off TLB acknowledged" in out, "missing IRQ-off TLB handshake")
    if count > 64:
        check(b"SMP: capped at 64 logical CPUs" in out, "missing CPU limit")
    online = min(64, count)
    match = re.search(rb"workers ran on (\d+) of (\d+) CPUs \(mask=(0x[0-9a-f]+)\)", out)
    check(match and int(match[2]) == online, "worker CPU count mismatch")
    mask = int(match[3], 16)
    check(mask and mask.bit_count() == int(match[1]) and mask >> online == 0, "bad CPU mask")
    return match[0].decode()


def desktop(guest, large=False):
    guest.login(False)
    uname = guest.command("/system/bin/uname -a")
    check(b"x86_64 64 CPU(s)" in uname, "uname CPU count mismatch")
    nodes = 4 if large else 2
    topology = guest.command("sysinfo --numa")
    check(f"NUMA nodes={nodes} cpus=64".encode() in topology, "missing user NUMA topology")
    rows = re.findall(rb"node (\d+) mask=(0x[0-9a-f]+) distances=\[([0-9, ]+)\]", topology)
    check(len(rows) == nodes, "missing NUMA mask")
    used = 0
    for raw_id, raw_mask, costs in rows:
        mask = int(raw_mask, 16)
        check(not used & mask and mask.bit_count() == 64 // nodes, "NUMA CPU assignment")
        used |= mask
        row = list(map(int, costs.split(b",")))
        expected = [10 + 10 * abs(int(raw_id) - dst) for dst in range(nodes)]
        if not large:
            expected[1 - int(raw_id)] = 25
        check(row == expected, "NUMA distance matrix mismatch")
    check(used == (1 << 64) - 1, "incomplete NUMA CPU coverage")
    if large:
        output = guest.command("/system/bin/free")
        total = re.search(rb"Mem:\s+(\d+) KiB", output)
        check(total and 1022 << 20 < int(total[1]) <= 1024 << 20, "unexpected physical memory")
        print(f"managed memory {int(total[1])} KiB", flush=True)
    output = guest.command("anybench --cli --cpu", timeout=240)
    check(b"cpu_cores: 64" in output and b"CPU Multi-Core:" in output, "anyBench failed")
    return "desktop and anyBench with 64 workers"


def run(args, work, case):
    large = case == "large"
    gui = case == "desktop" or large
    shape, model = CASES["numa" if gui else case]
    if large:
        shape = "64,sockets=4,cores=16,threads=1"
    cpus = int(shape.split(",")[0])
    log = work / (case + ".serial")
    monitor = work / (case + ".sock")
    command = [
        args.qemu, "-machine", "q35", "-enable-kvm", "-cpu", model,
        "-m", "1024G" if large else "2048M", "-smp", shape, "-display", "none", "-vga", "std",
        "-drive", f"if=pflash,format=raw,readonly=on,file={args.ovmf}",
        "-drive", f"id=disk0,if=none,format=raw,snapshot=on,file={args.image}",
        "-device", "ich9-ahci,id=ahci0", "-device", "ide-hd,drive=disk0,bus=ahci0.0",
        "-net", "none", "-no-reboot", "-serial", f"file:{log}",
        "-monitor", f"unix:{monitor},server=on,wait=off",
    ]
    if large:
        for i in range(4):
            command.extend([
                "-object", f"memory-backend-ram,id=ram{i},size=256G,merge=off,reserve=off",
                "-numa", f"node,nodeid={i},memdev=ram{i},cpus={16*i}-{16*i+15}",
            ])
        for i in range(4):
            for j in range(i, 4):
                command.extend(["-numa", f"dist,src={i},dst={j},val={10+10*(j-i)}"])
    elif case in ("numa", "desktop"):
        command.extend([
            "-object", "memory-backend-ram,id=ram0,size=1024M",
            "-object", "memory-backend-ram,id=ram1,size=1024M",
            "-numa", "node,nodeid=0,cpus=0-31,memdev=ram0",
            "-numa", "node,nodeid=1,cpus=32-63,memdev=ram1",
            "-numa", "dist,src=0,dst=1,val=25",
        ])
    print(f"{case} {log}", flush=True)
    with (work / (case + ".qemu")).open("wb") as stream:
        process = subprocess.Popen(command, stdout=stream, stderr=subprocess.STDOUT)
        try:
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(8)
                for _ in range(150):
                    if monitor.exists():
                        break
                    check(process.poll() is None, "QEMU failed during startup")
                    time.sleep(.1)
                sock.connect(str(monitor))
                guest = Guest(process, sock, log, tcg=False)
                guest.delay = .2
                result = desktop(guest, large) if gui else stress(guest, cpus)
                data = log.read_bytes()
                check(not FATAL.search(data), "guest diagnostic failure")
                if cpus > 1:
                    expected = f"SMP: {min(64, cpus)} CPU(s) online".encode()
                    check(expected in data, "missing online CPUs")
                if gui or case == "numa":
                    expected = f"[numa] {4 if large else 2} nodes, SLIT=true".encode()
                    check(expected in data, "NUMA discovery failed")
                print(f"{case} PASS {result}", flush=True)
        finally:
            process.terminate()
            try:
                process.wait(timeout=8)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--image", type=Path, default=Path("build/anyos-uefi.img"))
    parser.add_argument("--case", action="append", choices=[*CASES, "desktop", "large"])
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="smp-", dir="build"))
    for name in args.case or CASES:
        run(args, work, name)
