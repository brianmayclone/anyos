"""Measure foreground read latency during a verified 64 MiB exFAT extraction on a disposable anyOS overlay."""
import argparse
import json
import re
from pathlib import Path
import sys
import subprocess
import tempfile
import tarfile
import shutil
import io

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from linux_gui import boot
from overlay_files import inject_esp_kernel


def build_probe(output, anyelf):
    source = Path(__file__).with_suffix('.rs')
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        (work / "Cargo.toml").write_text(f'''[workspace]
[package]
name="unpacklatency"
version="0.1.0"
edition="2021"
[dependencies]
anyos_std={{path="{ROOT/'libs/stdlib'}"}}
[[bin]]
name="unpacklatency"
path="probe.rs"
''')
        shutil.copyfile(source, work / "probe.rs")
        target = output / "target"
        subprocess.run([
            "cargo", "rustc", "--offline", "--release", "--manifest-path", work / "Cargo.toml",
            "--target-dir", target, "--target", ROOT / "x86_64-anyos-user.json",
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
            "--", f"-Clink-arg=-T{ROOT / 'libs/stdlib/link.ld'}",
        ], check=True, cwd=ROOT)
        binary = output / "unpacklatency"
        elf = target / "x86_64-anyos-user/release/unpacklatency.elf"
        subprocess.run([anyelf, "bin", elf, binary], check=True)
        return binary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--base", type=Path, default=ROOT / "build/common-base/current")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--kernel", type=Path, help="override the guest kernel with a flat binary")
    parser.add_argument("--slow-read", action="store_true", help="limit guest disk reads to 1 MiB/s")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    base = args.base.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    disk = args.output / "vm.qcow2"
    tool = build_probe(args.output, base / "buildsystem/anyelf")
    archive = args.output / "load.tar"
    with tarfile.open(archive, "w", format=tarfile.USTAR_FORMAT) as tar:
        for i in range(256):
            info = tarfile.TarInfo(f"unpack521/f{i}")
            info.size = 262144
            tar.addfile(info, io.BytesIO(bytes([i]) * info.size))
    files = [(tool, "/System/bin/unpacklatency"), (archive, "/load.tar")]
    if args.kernel:
        files.append((args.kernel.resolve(), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve())
    args.persistent_overlay = True
    with boot(args, disk, fresh=True, online=False) as guest:
        log = args.output / "verify.log"
        if args.kernel:
            loaded = re.search(rb"Found kernel:.*?\(0x([0-9A-Fa-f]+) bytes\)", log.read_bytes())
            if not loaded or int(loaded[1], 16) != args.kernel.stat().st_size:
                raise RuntimeError("Unexpected kernel size")
        if args.slow_read:
            reply = guest.send("block_set_io_throttle os 0 1048576 0 0 0 0")
            if b"error" in reply.lower() or b"not found" in reply.lower() or b"unknown" in reply.lower():
                raise RuntimeError(reply)
        out = guest.command("unpacklatency", timeout=300)
        for line in out.splitlines():
            if b"UNPACK" in line:
                print(line)
        if b"UNPACK_OK" not in out:
            raise RuntimeError("extraction or readback failed")
        elapsed = re.search(rb"UNPACK extract ms=(\d+)", out)
        if not elapsed or (args.slow_read and int(elapsed[1]) < 60000):
            raise RuntimeError("missing timing or ineffective disk throttle")
        if re.search(rb"IO_LOCK held .*? disk=0 ", out):
            raise RuntimeError("primary AHCI request blocked the global storage lock")
        waits = [int(n) for n in re.findall(rb"slow primary .*?wait_ms=(\d+)", out)]
        if waits and max(waits) >= 1000:
            raise RuntimeError(f"AHCI port admission took {max(waits)} ms")
    log.rename(args.output / "extract.log")
    with boot(args, disk, fresh=True, online=False) as guest:
        if b"COLD_VERIFY_OK" not in guest.command("unpacklatency verify", timeout=90):
            raise RuntimeError("cold verification failed")
    print("PASS 256 extracted and 256 copied files after cold boot")


if __name__ == "__main__":
    main()
