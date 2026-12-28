"""The keyring tells a damaged record from a missing one and never makes a
second master key, and it writes safely: python3 tests/keyring/damaged.py --service keyringd --output DIR

The records come from the service of the base image, so old ones are tested too."""
import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from linux_gui import boot


def build(output, anyelf):
    with tempfile.TemporaryDirectory(dir=output) as temp:
        manifest = Path(temp) / "Cargo.toml"
        manifest.write_text(f'''[workspace]
[package]
name = "keyprobe"
edition = "2021"
version = "0.1.0"
[dependencies]
anyos_std = {{path = "{ROOT / 'libs/stdlib'}"}}
libkeyring = {{path = "{ROOT / 'libs/libkeyring'}"}}
[[bin]]
name = "keyprobe"
path = "{Path(__file__).resolve().with_suffix('.rs')}"
''')
        target = output / "target"
        subprocess.run([
            "cargo", "rustc", "--offline", "--release", "--manifest-path", manifest,
            "--target-dir", target, "--target", ROOT / "x86_64-anyos-user.json", "-Zjson-target-spec",
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
            "--", f"-Clink-arg=-T{ROOT / 'libs/stdlib/link.ld'}",
        ], check=True, cwd=ROOT)
        probe = output / "keyprobe"
        subprocess.run([anyelf, "bin", target / "x86_64-anyos-user/release/keyprobe.elf", probe], check=True)
        return probe


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--service", type=Path, required=True, help="keyringd to test")
    parser.add_argument("--menu", type=Path, help="netmon to test, which tells the user")
    parser.add_argument("--base", type=Path, default=ROOT / "build/common-base/current")
    parser.add_argument("--anyelf", type=Path, help="if the base has none")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    base = args.base.resolve(strict=True)
    probe = build(args.output, args.anyelf or base / "buildsystem/anyelf")
    disk = args.output / "vm.qcow2"
    files = [(probe, "/System/bin/keyprobe"), (args.service.resolve(), "/System/bin/keyringd-new")]
    if args.menu:
        files.append((args.menu.resolve(), "/System/netmon-new"))
    overlay(base, disk, files)
    with boot(args, disk, fresh=True, online=False) as guest:
        def root(command, marker=None):
            print("sudo", command, flush=True)
            guest.enter("sudo " + command)
            guest.key("ret")  # no password on this disk
            if marker:
                out = guest.wait(marker + rb" (OK|BAD)", 60)
                if not re.search(marker + rb" OK", out):
                    raise SystemExit(f"FAIL {command}: {out[-600:].decode(errors='replace')}")
            time.sleep(1.5)

        def probe(step):
            root("keyprobe " + step, b"KEYRING " + step.encode())
            print("PASS", step, flush=True)

        probe("prepare")
        root("svc stop keyringd")
        root("cp /System/bin/keyringd-new /System/bin/keyringd")
        root("svc start keyringd")
        time.sleep(2)
        for step in ("old", "damaged", "names", "readers", "servers"):
            probe(step)
        root("svc stop keyringd")
        probe("nokey")
        root("svc start keyringd")
        guest.wait(b"master key cannot be read", 60)
        print("PASS says that it cannot read its key", flush=True)
        probe("stillnokey")
        if args.menu:
            guest.enter("/System/netmon-new &")
            time.sleep(19)
            guest.screenshot("notice")
        for step in ("missing", "key"):
            probe(step)


if __name__ == "__main__":
    main()
