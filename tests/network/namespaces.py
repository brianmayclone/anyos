"""Build and run the native anyOS network namespace probe in a private VM."""
from pathlib import Path
import shutil
import subprocess
import tempfile

from download import REPO, guest_parser, measure, pack_disk


def build_probe(build, work, dest):
    # Keep Cargo state and the lockfile outside the project workspace.
    (work / "Cargo.toml").write_text(f"""
[workspace]
[package]
name = "netnstest"
version = "0.1.0"
edition = "2021"
[dependencies]
anyos_std = {{ path = "{REPO / 'libs/stdlib'}" }}
[[bin]]
name = "netnstest"
path = "namespaces.rs"
""")
    shutil.copyfile(Path(__file__).with_suffix(".rs"), work / "namespaces.rs")
    subprocess.run([
        "cargo", "rustc", "--release", "--offline", "--quiet",
        "--manifest-path", work / "Cargo.toml", "--target-dir", work / "target",
        "--target", REPO / "x86_64-anyos-user.json", "-Zbuild-std=core,alloc",
        "-Zbuild-std-features=compiler-builtins-mem",
        "--", f"-Clink-arg=-T{REPO / 'libs/stdlib/link.ld'}",
    ], cwd=REPO, check=True)
    subprocess.run([build / "buildsystem/anyelf", "bin",
                    work / "target/x86_64-anyos-user/release/netnstest.elf", dest], check=True)


def main():
    args = guest_parser(__doc__).parse_args()
    args.build = args.build.resolve()
    logs = Path(tempfile.mkdtemp(prefix="netns-", dir=args.build))
    print("Logs in", logs, flush=True)
    with tempfile.TemporaryDirectory(dir=logs) as tmp:
        work = Path(tmp)
        root = work / "root"
        shutil.copytree(args.build / "sysroot", root, symlinks=True)
        build_probe(args.build, work, root / "System/bin/netnstest")
        disk = pack_disk(args, logs, root)
    try:
        output = measure(args, disk, "netnstest")
    finally:
        disk.unlink()
    if b"NETNS_NATIVE_OK" not in output:
        raise RuntimeError(f"Native network namespace probe did not finish, see {logs}")
    print("PASS native TCP and UDP network namespace isolation")


if __name__ == "__main__":
    main()
