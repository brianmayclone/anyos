#!/usr/bin/env python3
"""Build the Android 14 tree of AXE for ARM64, see docs/axe/README.md.

Output: DEST/enter (launcher), DEST/tree (system files), DEST/licenses.
The compiler of this computer builds the host layer with the headers and
libraries of the NDK, because Google has no NDK for ARM64 computers.
"""
import argparse
import inspect
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import build_axe_lavapipe as lavapipe
import build_axe_tree as shared
from build_axe import D8, acquire

SDK = ("arm64-v8a-34_r04.zip", "https://dl.google.com/android/repository/sys-img/android/arm64-v8a-34_r04.zip",
       "1447958a4c6747c44390ac5f5f4c894be6d1dfce93868a0385a95c5f0ae4c339")
JDK = ("openjdk-21.0.2-aarch64.tar.gz", "https://download.java.net/java/GA/jdk21.0.2/"
       "f2283984656d49d69e91c558476027ac/13/GPL/openjdk-21.0.2_linux-aarch64_bin.tar.gz",
       "08db1392a48d4eb5ea5315cf8f18b89dbaf36cda663ba882cf03c704c9257ec2")
NDK_ROOT = "android-ndk-r27c/toolchains/llvm/prebuilt/linux-x86_64/"
IMAGE = "arm64-v8a/system.img"
# An app of the system image, for tests.
SAMPLE = "product/app/DeskClock/DeskClock.apk"


def android(cache, work, out):
    print("AXE: unpacking Android for ARM64", flush=True)
    sdk = acquire(cache, SDK)
    root = shared.extract(sdk, work, IMAGE)
    tree = out / "tree"
    shared.assemble(root, tree)
    for folder in ("framework/arm", "framework/oat/arm"):  # 32-bit
        shutil.rmtree(tree / "system" / folder, ignore_errors=True)
    shared.tidy(tree)
    for part in ("system", "product", "vendor"):
        shared.copy(root / part / "etc/NOTICE.xml.gz", out / f"licenses/android-{part}.xml.gz")
    with ZipFile(sdk) as archive:
        (out / "licenses/android.txt").write_bytes(archive.read("arm64-v8a/NOTICE.txt"))
    shared.copy(root / SAMPLE, out / "sample.apk")


def tools(cache, work, out):
    """bin/aarch64-linux-android34-clang++ and the Java compiler."""
    print("AXE: preparing the compilers", flush=True)
    ndk = acquire(cache, shared.NDK)
    for part in ("sysroot/usr/include/", "sysroot/usr/lib/aarch64-linux-android/", "lib/clang/18/lib/linux/aarch64/",
                 "lib/clang/18/lib/linux/libclang_rt.builtins-aarch64"):
        shared.unzip(ndk, out, NDK_ROOT + part)
    with tarfile.open(acquire(cache, JDK)) as archive:
        archive.extractall(out, filter="data")
    (out / "resources/lib").mkdir(parents=True)
    (out / "resources/lib/linux").symlink_to(Path("../..") / NDK_ROOT / "lib/clang/18/lib/linux")


def compiler(kept, work):
    """The compiler of this computer, set up for Android."""
    found = subprocess.run(["clang", "-print-resource-dir"], check=True, capture_output=True, text=True).stdout.strip()
    resources = work / "resources"
    (resources / "lib").mkdir(parents=True)
    (resources / "include").symlink_to(Path(found) / "include")
    (resources / "lib/linux").symlink_to(kept / NDK_ROOT / "lib/clang/18/lib/linux")
    folder = work / "bin"
    folder.mkdir()
    for name, library in (("clang", ""), ("clang++", "-stdlib=libc++")):
        file = folder / f"aarch64-linux-android34-{name}"
        file.write_text(f'''#!/bin/sh
exec {name} --target=aarch64-linux-android34 --sysroot="{kept / NDK_ROOT}/sysroot" -resource-dir "{resources}" \\
  --start-no-unused-arguments -D__builtin_ia32_pause=__builtin_arm_yield {library} -fuse-ld=lld -rtlib=compiler-rt -unwindlib=libunwind \\
  -L"{resources}/lib/linux/aarch64" --end-no-unused-arguments "$@"
''')
        file.chmod(0o755)
    for name in ("llvm-ar", "llvm-ranlib", "llvm-strip"):
        found = shutil.which(name)
        if not found:
            raise SystemExit(f"AXE: {name} is missing, it comes with the package llvm")
        (folder / name).symlink_to(found)
    return folder


def graphics(cache, kept, jobs, work, out):
    print("AXE: building the graphics library", flush=True)
    tools = compiler(kept, work)
    lavapipe.library(cache, tools, shared.cmake_toolchain(tools, work, lavapipe.ARM64.name), jobs, work, out, lavapipe.ARM64)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"),
                        help="holds the verified downloads. ANYOS_AXE_OFFLINE=1 forbids further ones")
    parser.add_argument("--sample", action="store_true", help="add the clock of the system image as apps/clock.apk")
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    if os.uname().machine != "aarch64":
        raise SystemExit("AXE: this builds on an ARM64 computer only")
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache, dest = args.cache.resolve(), args.destination.resolve()
    base = shared.keep(cache, "arm64-android-" + shared.key(SDK[2], IMAGE, SAMPLE, *map(inspect.getsource, (
        shared.partitions, shared.extract, shared.copy, shared.assemble, shared.tidy, android))),
        lambda work, out: android(cache, work, out))
    kept = shared.keep(cache, "arm64-tools-" + shared.key(shared.NDK[2], JDK[2], inspect.getsource(tools)),
                       lambda work, out: tools(cache, work, out))
    vulkan = shared.keep(cache, lavapipe.name(lavapipe.ARM64), lambda work, out: graphics(cache, kept, args.jobs, work, out))
    with tempfile.TemporaryDirectory(prefix="work-", dir=cache) as tmp:
        work = Path(tmp)
        print("AXE: building the host layer", flush=True)
        shared.arm64_host(work / "layer", base / "tree", compiler(kept, work), kept / "jdk-21.0.2/bin", acquire(cache, D8))
        shutil.rmtree(dest, ignore_errors=True)
        dest.mkdir(parents=True)
        for part in ("tree", "licenses"):
            shared.link(base / part, dest / part)
        for driver in vulkan.glob("vulkan.*.so"):
            shared.copy(driver, dest / "tree/vendor/lib64/hw" / driver.name)
        for text in (vulkan / "licenses").iterdir():
            shared.copy(text, dest / "licenses" / f"lavapipe-{text.name}")
        shared.link(work / "layer", dest)
    if args.sample:
        shared.copy(base / "sample.apk", dest / "apps/clock.apk")
    (dest / "licenses/sources.tsv").write_text("".join(f"{n}\t{h}\t{u}\n" for n, u, h in (SDK, shared.NDK, D8, JDK, *lavapipe.SOURCES)))
    print(f"AXE: {sum(1 for p in dest.rglob('*') if p.is_file())} files ready", flush=True)


if __name__ == "__main__":
    main()
