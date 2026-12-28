"""Run an acargo binary in both the default and explicit flat formats."""
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--ccargo", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    binary = args.ccargo or args.build / "sysroot/System/bin/ccargo"
    files = [(binary.resolve(strict=True), "/System/bin/ccargo")]
    source = """fn main() {
        let marker: [u8; 5] = [77, 65, 82, 75, 10];
        anyos_std::fs::write(1, &marker, 5);
    }
"""
    for name in ("plain", "flat", "elf", "custom"):
        manifest = f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
        prefix = "#![no_main]\nanyos_std::entry!(main);\n" if name == "custom" else ""
        for path, contents in [("Cargo.toml", manifest), ("src/main.rs", prefix + source)]:
            fixture = args.output / name / path
            fixture.parent.mkdir(exist_ok=True, parents=True)
            fixture.write_text(contents)
            files.append((fixture, f"/{name}/{path}"))

    overlay(args.base.resolve(strict=True), disk, files)
    with boot(args, disk, fresh=True, online=False, cpus=2) as guest:
        for name, flags in [("plain", ""), ("flat", " --format bin"),
                            ("elf", " --format elf"), ("custom", "")]:
            out = guest.command(f"cd /{name} && acargo run{flags}")
            assert b"MARK" in out.splitlines(), out[-1500:]
            print("PASS", name)


if __name__ == "__main__":
    main()
