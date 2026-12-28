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

    def put(name, path, contents):
        fixture = args.output / name / path
        fixture.parent.mkdir(exist_ok=True, parents=True)
        fixture.write_text(contents)
        files.append((fixture, f"/{name}/{path}"))

    def project(name, deps, *, library=False, pinned=None, source=None):
        put(name, "Cargo.toml",
            f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
            f'[dependencies]\n{deps}\n')
        if library:
            put(name, "src/lib.rs", source or "pub fn value() -> u8 { 1 }\n")
        else:
            put(name, "src/main.rs", "fn main() {}\n")
        if pinned:
            put(name, "Cargo.lock",
                f'version = 3\n[[package]]\nname = "itoa"\nversion = "{pinned}"\n'
                'source = "registry+https://github.com/rust-lang/crates.io-index"\n')

    # Libraries exercise fetching and compiling independently of executable linking.
    for name in ("cold", "warm"):
        project(name, 'itoa = "=1.0.19"', library=True)
    project("badpath", 'itoa = { path = "../absent" }')
    project("missing", 'itoa = "=9999.1.1"')
    project("optional", 'itoa = { version = "=9999.1.1", optional = true }')

    # A compatible pin must win even if a newer version is already cached.
    project("pinned", 'itoa = "1.0.14"', library=True, pinned="1.0.18")
    project("changed", 'itoa = "=1.0.19"', library=True, pinned="1.0.18")
    project("stale", 'itoa = "=9999.1.1"', pinned="1.0.19")

    project("local", "", library=True)
    project("direct", 'itoa = { path = "../local" }')
    project("transitive", 'itoa = { path = "../warm" }')
    project("matching", 'local = { path = "../local" }', library=True)
    project("renamed", 'itoa = { package = "warm", path = "../warm" }', library=True)

    project("app", 'helper = { path = "../helper" }')
    project("helper", 'leaf = { path = "../leaf" }', library=True)
    project("leaf", "", library=True)
    project("loopback", 'loopback = { path = "." }', library=True)

    for name, actual in [("inherited", "warm"), ("wrong", "alias")]:
        project(name, 'alias = { workspace = true }\n[workspace.dependencies]\n'
                'alias = { package = "warm", path = "local" }', library=True,
                source="pub fn value() -> u8 { alias::value() }\n")
        put(name, "local/Cargo.toml",
            f'[package]\nname = "{actual}"\nversion = "0.1.0"\nedition = "2021"\n')
        put(name, "local/src/lib.rs", "pub fn value() -> u8 { 2 }\n")

    overlay(args.base.resolve(strict=True), disk, files)
    with boot(args, disk, fresh=True, online=True, cpus=2) as guest:
        for name in ("cold", "warm"):
            out = guest.command(f"cd /{name} && acargo build")
            for action in (b"Downloading itoa", b"Extracting itoa"):
                assert (action in out) == (name == "cold"), out[-1500:]
            assert b"Compiling itoa v1.0.19" in out and b"Finished" in out, out[-1500:]
            print("PASS", name)

        for name, version in [("pinned", "1.0.18"), ("changed", "1.0.19")]:
            out = guest.command(f"cd /{name} && acargo build")
            assert f"Compiling itoa v{version}".encode() in out, out[-1500:]
            print("PASS", name, version)
        out = guest.command("cd /stale && acargo build", expected_status=1)
        assert b"failed to resolve `itoa`" in out and b"Compiling" not in out, out[-1500:]
        print("PASS incompatible lock with no available version")

        for name, actual in [("direct", "local"), ("transitive", "warm")]:
            out = guest.command(f"cd /{name} && acargo build", expected_status=1)
            assert b"expected package `itoa`" in out and b"Compiling" not in out, out[-1500:]
            assert f"found `{actual}`".encode() in out, out[-1500:]
            print("PASS wrong name", name)
        for name, actual in [("matching", "local"), ("renamed", "warm")]:
            out = guest.command(f"cd /{name} && acargo build")
            assert f"Compiling {actual} v0.1.0".encode() in out and b"Finished" in out, out[-1500:]
            print("PASS", name)

        out = guest.command("cd /inherited && acargo build")
        assert b"Compiling warm v0.1.0" in out and b"Finished" in out, out[-1500:]
        out = guest.command("cd /wrong && acargo build", expected_status=1)
        assert b"expected package `warm`" in out and b"found `alias`" in out, out[-1500:]
        assert b"Compiling" not in out, out[-1500:]
        print("PASS inherited package rename and wrong name")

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

        expected = ["app v0.1.0", "└── helper v0.1.0", "    └── leaf v0.1.0"]
        for command in ("cd /app && acargo tree", "acargo tree /app", "acargo tree /leaf"):
            out = guest.command(command)
            lines = [line.decode() for line in out.splitlines() if line.endswith(b" v0.1.0")]
            assert lines == (["leaf v0.1.0"] if command.endswith("/leaf") else expected), lines
            print("PASS", command)
        out = guest.command("acargo tree /loopback", expected_status=1)
        assert b"circular dependency" in out, out[-1500:]
        print("PASS cyclic tree rejected")


if __name__ == "__main__":
    main()
