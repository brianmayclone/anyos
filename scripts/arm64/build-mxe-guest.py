#!/usr/bin/env python3
"""Stage a native ARM64 MXE smoke test. Run on aarch64 Linux, offline.

Copy the contents of .work/mxe-guest into the image and run /System/bin/mxe-check.
Use --runtime-ref fc90b9a38 on branches predating the MXTP host support.
The static host needs no guest glibc tree. This small root is for console
fixtures, not the separate desktop framework build.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

repo = Path(__file__).resolve().parents[2]
os.chdir(repo)
sys.dont_write_bytecode = True
os.environ.update(MXE_ARCH="arm64", CARGO_NET_OFFLINE="true")
sys.path.insert(0, str(repo / "system/mxe"))
import libraries


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def build_host(stage, work, dest, ref, jobs):
    runtime = repo / "system/mxe/runtime"
    if ref:
        # Keep the working tree unchanged when pairing with a newer kernel.
        archive = subprocess.check_output(["git", "archive", ref, "system/mxe/runtime"])
        run("tar", "-x", "-C", stage, input=archive)
        for name in ("third_party", "libs"):
            (stage / name).symlink_to(repo / name)
        runtime = stage / "system/mxe/runtime"
    if "0x4d58_5450" not in (runtime / "src/sys/pthread.rs").read_text():
        raise SystemExit("MXTP missing from host, select a runtime revision with --runtime-ref")
    target = "aarch64-unknown-linux-gnu"
    env = dict(os.environ, RUSTFLAGS="-C target-feature=+crt-static -C strip=debuginfo")
    run("cargo", "+stable", "build", "--release", "--locked", "--offline",
        "--target", target, "--manifest-path", runtime / "Cargo.toml",
        "-j", jobs, "--target-dir", work / "host", env=env)
    host = dest / "bin/mxe-host"
    host.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(work / "host" / target / "release/mxe-host", host)
    headers = subprocess.check_output(["readelf", "-lW", host])
    dynamic = subprocess.check_output(["readelf", "-dW", host])
    if b"INTERP" in headers or b"(NEEDED)" in dynamic:
        raise SystemExit("mxe-host requires external Linux libraries")
    return host


def build_runner(stage, work, system, jobs):
    runner = stage / "runner"
    runner.mkdir()
    (runner / "Cargo.toml").write_text(f'''[package]
name = "mxe-check"
version = "0.1.0"
edition = "2021"
[workspace]
[[bin]]
name = "mxe-check"
path = "runner.rs"
[dependencies]
anyos_std = {{ path = "{repo}/libs/stdlib" }}
[profile.release]
panic = "abort"
''')
    shutil.copyfile(repo / "scripts/arm64/mxe-check.rs", runner / "runner.rs")
    target = "aarch64-anyos-user"
    env = dict(os.environ, ANYOS_VERSION=Path("VERSION").read_text().strip(), RUSTFLAGS=f"-Awarnings -Clink-arg=-T{repo}/libs/stdlib/link.ld")
    run("cargo", "build", "--release", "--offline", "--target", target + ".json",
        "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
        "--manifest-path", runner / "Cargo.toml", "-j", jobs, "--target-dir", work / "user", env=env)
    run("cc", "-std=c99", "-O2", "-D_POSIX_C_SOURCE=200809L",
        *sorted(Path("buildsystem/anyelf/src").glob("*.c")), "-o", work / "anyelf")
    (system / "bin").mkdir(parents=True, exist_ok=True)
    run(work / "anyelf", "bin", work / "user" / target / "release/mxe-check.elf", system / "bin/mxe-check")


def build_root(work, root, jobs):
    b = libraries.Builder(repo / "third_party/llvm-runtimes", work / "objects", root, jobs=jobs)
    # This build only needs the native helpers for libSystem.
    src = repo / "system/mxe"
    def library(name, paths, flags):
        objects = b.objects(name, [src / p for p in paths], flags)
        b.link("/usr/lib/" + name + ".dylib", objects, b.libsystem(objects))

    library("system/libmxe_jump", ["system/jump-arm64.S"], [])
    library("system/libmxe_quick", ["system/sort.c", "system/quick-arm64.c"],
            [*b.system, "-fno-builtin", "-Wno-incompatible-library-redeclaration"])
    b.system_more()
    library("system/libsystem_blocks", ["objc/blocks.c"], b.system)
    library("libbsm.0", ["lib/bsm.c"], b.system)
    library("libcups.2", ["lib/cups.c"], b.system)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-ref")
    parser.add_argument("--output", type=Path, default=repo / ".work/mxe-guest")
    parser.add_argument("--jobs", type=int, choices=range(1, 9), default=4)
    args = parser.parse_args()
    output = args.output.resolve()
    work = repo / "build/arm64/mxe-guest"
    work.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        stage = Path(tmp)
        system = stage / "image/System"
        dest = system / "mxe"
        host = build_host(stage, work, dest, args.runtime_ref, str(args.jobs))
        build_runner(stage, work, system, str(args.jobs))
        root = dest / "root-arm64"
        build_root(work, root, args.jobs)
        run(sys.executable, "-B", "system/mxe/runtime/tests/arm64.py", "--emit", dest / "tests", "--root", root)
        for index, expected in enumerate([42, 126, 42, 42, 126, 42]):
            result = subprocess.run([host, dest / f"tests/case{index}.macho"], timeout=10,
                                    capture_output=True, env=dict(os.environ, MXE_ROOT=str(root)))
            if result.returncode != expected:
                raise SystemExit(f"case{index}: exit {result.returncode}, expected {expected}, {result.stderr!r}")
            print(f"PASS MXE case{index} exit={expected}")
        shutil.copytree(system, output / "System", dirs_exist_ok=True)
    print(f"Copy {output}/ into the guest root. Run /System/bin/mxe-check (success 42).")


if __name__ == "__main__":
    main()
