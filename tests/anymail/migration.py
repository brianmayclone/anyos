"""Check anyMail registry and keyring migration on a disposable guest disk."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from linux_gui import boot


def build(output, anyelf):
    with tempfile.TemporaryDirectory(dir=output) as temp:
        manifest = Path(temp) / "Cargo.toml"
        manifest.write_text(f'''[workspace]
[package]
name = "mailprobe"
edition = "2021"
version = "0.1.0"
[dependencies]
anyos_std = {{path = "{ROOT / 'libs/stdlib'}"}}
libconf_schema = {{path = "{ROOT / 'libs/libconf_schema'}"}}
real_keyring = {{package = "libkeyring", path = "{ROOT / 'libs/libkeyring'}"}}
[[bin]]
name = "mailprobe"
path = "{Path(__file__).resolve().with_suffix('.rs')}"
''')
        target = output / "target"
        subprocess.run([
            "cargo", "rustc", "--offline", "--release", "--manifest-path", manifest,
            "--target-dir", target, "--target", ROOT / "x86_64-anyos-user.json",
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
            "--", f"-Clink-arg=-T{ROOT / 'libs/stdlib/link.ld'}",
        ], check=True, cwd=ROOT)
        probe = output / "mailprobe"
        elf = target / "x86_64-anyos-user/release/mailprobe.elf"
        subprocess.run([anyelf, "bin", elf, probe], check=True)
        return probe


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--base", type=Path, default=ROOT / "build/common-base/current")
    parser.add_argument("--anyelf", type=Path, help="if the base has none")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    base = args.base.resolve(strict=True)
    probe = build(args.output, args.anyelf or base / "buildsystem/anyelf")
    disk = args.output / "vm.qcow2"
    overlay(base, disk, [(probe, "/System/bin/mailprobe")])
    with boot(args, disk, fresh=True, online=False) as guest:
        out = guest.command("mailprobe", timeout=90)
        for marker in (b"MAIL_OFFLINE_OK", b"MAIL_MIGRATION_OK", b"MAIL_RELOAD_EXPORT_OK"):
            if marker not in out:
                raise RuntimeError(f"Missing test result {marker!r}")
            print(marker.decode())


if __name__ == "__main__":
    main()
