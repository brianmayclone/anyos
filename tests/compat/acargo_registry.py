"""Check acargo registry resolution on a fresh online guest with crates.io access."""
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

    # Libraries exercise fetching and compiling independently of executable linking.
    for name, dependency in [
        ("cold", '"=1.0.19"'),
        ("warm", '"=1.0.19"'),
        ("badpath", '{ path = "../absent" }'),
        ("missing", '"=9999.1.1"'),
        ("optional", '{ version = "=9999.1.1", optional = true }'),
    ]:
        manifest = (f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
                    f'[dependencies]\nitoa = {dependency}\n')
        source = ("src/lib.rs", "pub fn value() -> u8 { 1 }\n") if name in ("cold", "warm") else (
            "src/main.rs", "fn main() {}\n")
        for path, contents in [("Cargo.toml", manifest), source]:
            fixture = args.output / name / path
            fixture.parent.mkdir(exist_ok=True, parents=True)
            fixture.write_text(contents)
            files.append((fixture, f"/{name}/{path}"))

    overlay(args.base.resolve(strict=True), disk, files)
    with boot(args, disk, fresh=True, online=True, cpus=2) as guest:
        for name in ("cold", "warm"):
            out = guest.command(f"cd /{name} && acargo build")
            for action in (b"Downloading itoa", b"Extracting itoa"):
                assert (action in out) == (name == "cold"), out[-1500:]
            assert b"Compiling itoa v1.0.19" in out and b"Finished" in out, out[-1500:]
            print("PASS", name)

        out = guest.command("cd /optional && acargo build")
        assert b"itoa" not in out and b"Finished" in out, out[-1500:]
        print("PASS inactive optional dependency")
        for command in ("build", "tree", "fetch", "update"):
            out = guest.command(f"cd /missing && acargo {command}", expected_status=1)
            assert b"failed to resolve `itoa`" in out, out[-1500:]
            assert b"Compiling" not in out and b"Finished" not in out, out[-1500:]
            print("PASS unresolved required dependency", command)

        out = guest.command("cd /optional && acargo build --features itoa", expected_status=1)
        assert b"failed to resolve `itoa`" in out and b"Finished" not in out, out[-1500:]
        print("PASS enabled optional dependency")

        out = guest.command("cd /badpath && acargo build", expected_status=1)
        assert b"absent/Cargo.toml" in out and b"Compiling" not in out, out[-1500:]
        print("PASS missing path dependency")


if __name__ == "__main__":
    main()
