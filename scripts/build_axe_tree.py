#!/usr/bin/env python3
"""Build the Android 14 tree of AXE from pinned open-source inputs.

Output: DEST/enter (launcher), DEST/tree (system files), DEST/licenses.
Everything comes from the AOSP system image without Google apps, from
SwiftShader and from bin/axe/runtime. Host tools never enter the output.
"""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import tarfile
import tempfile
from zipfile import ZipFile

from build_axe import D8, JDK, SDK, acquire

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT / "bin/axe/runtime"
NDK = ("android-ndk-r27c-linux.zip", "https://dl.google.com/android/repository/android-ndk-r27c-linux.zip",
       "59c2f6dc96743b5daf5d1626684640b20a6bd2b1d85b13156b90333741bad5cc")
SWIFTSHADER = ("https://swiftshader.googlesource.com/SwiftShader", "8c473a111d30c193683b93600b6f571940800d08")
SUPER = 2 << 20
PARTITIONS = ("system", "system_ext", "product", "vendor")


def run(*cmd, **kw):
    subprocess.run([str(c) for c in cmd], check=True, **kw)


def partitions(image):
    """Extents of the logical partitions, as (offset, size) in the image."""
    head = image.read(8 << 20)
    base = next(i for i in range(SUPER, len(head), 512) if head[i:i + 4] == b"0PLA")
    header = head[base:]
    size = struct.unpack_from("<I", header, 8)[0]
    (parts, count, step), (extents, _, width) = (struct.unpack_from("<III", header, 80 + 12 * i) for i in range(2))
    found = {}
    for i in range(count):
        entry = header[size + parts + i * step:]
        first, number = struct.unpack_from("<II", entry, 40)
        if number != 1:
            continue
        sectors, _, start = struct.unpack_from("<QIQ", header, size + extents + first * width)
        found[entry[:36].rstrip(b"\0").decode()] = (SUPER + start * 512, sectors * 512)
    return found


def dump(image, target):
    target.mkdir(parents=True, exist_ok=True)
    run("debugfs", "-R", f"rdump / {target}", image, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if not any(target.iterdir()):
        raise RuntimeError(f"nothing extracted from {image.name}")


def extract(sdk, work):
    """Unpack the system image and its modules."""
    root = work / "root"
    with ZipFile(sdk) as archive:
        with archive.open("x86_64/system.img") as src:
            found = partitions(src)
        for name in PARTITIONS:
            offset, left = found[name]
            image = work / f"{name}.ext4"
            with archive.open("x86_64/system.img") as src, image.open("wb") as dst:
                src.seek(offset)
                while left:
                    chunk = src.read(min(left, 1 << 20))
                    if not chunk:
                        raise RuntimeError("system image is truncated")
                    dst.write(chunk)
                    left -= len(chunk)
            # The system partition holds the root directory itself.
            dump(image, root if name == "system" else root / name)
            image.unlink()
    info = []
    for apex in sorted((root / "system/apex").glob("*apex")):
        name = "com.android.vndk.v34" if "vndk" in apex.name else apex.stem
        info.append(name)
        module = work / "module"
        with ZipFile(apex) as archive:
            if "original_apex" in archive.namelist():
                archive.extract("original_apex", module)
                with ZipFile(module / "original_apex") as inner:
                    inner.extract("apex_payload.img", module)
            else:
                archive.extract("apex_payload.img", module)
        dump(module / "apex_payload.img", root / "apex" / name)
        shutil.rmtree(module)
    lines = "".join(
        f'<apex-info moduleName="{n}" modulePath="/system/apex/{n}.apex" preinstalledModulePath="/system/apex/{n}.apex" '
        'versionCode="340000000" versionName="" isFactory="true" isActive="true" lastUpdateMillis="0" '
        'provideSharedApexLibs="false"/>\n' for n in info)
    (root / "apex/apex-info-list.xml").write_text(
        f'<?xml version="1.0" encoding="utf-8"?>\n<apex-info-list>\n{lines}</apex-info-list>\n')
    return root


def unzip(archive, target, prefix):
    """Extract a part of an archive with its links and execute bits."""
    with ZipFile(archive) as z:
        for item in z.infolist():
            if not item.filename.startswith(prefix):
                continue
            mode = item.external_attr >> 16
            if stat.S_ISLNK(mode):
                path = target / item.filename
                path.parent.mkdir(parents=True, exist_ok=True)
                path.symlink_to(z.read(item).decode())
            else:
                path = Path(z.extract(item, target))
                if mode and path.is_file():
                    path.chmod(mode & 0o777)


def swiftshader(cache, ndk, work, jobs):
    """Vulkan on the processor. The result is kept for the next build."""
    patch = RUNTIME / "swiftshader.patch"
    key = hashlib.sha256(patch.read_bytes() + SWIFTSHADER[1].encode() + NDK[2].encode()).hexdigest()[:24]
    kept = cache / f"swiftshader-{key}"
    if (kept / "LICENSE.txt").is_file():
        return kept
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline AXE cache has no SwiftShader build")
    source, build = work / "swiftshader", work / "swiftshader-build"
    run("git", "init", "-q", source)
    run("git", "-C", source, "fetch", "-q", "--depth=1", SWIFTSHADER[0], SWIFTSHADER[1])
    run("git", "-C", source, "checkout", "-q", "--detach", SWIFTSHADER[1])
    run("git", "-C", source, "apply", patch)
    # Its build files download a commit hook unless there is one.
    (source / ".git/hooks").mkdir(exist_ok=True)
    (source / ".git/hooks/commit-msg").touch()
    toolchain = work / "android.cmake"
    lines = ["set(CMAKE_SYSTEM_NAME Android)", "set(CMAKE_SYSTEM_VERSION 1)", "set(CMAKE_SYSTEM_PROCESSOR x86_64)",
             f'set(CMAKE_C_COMPILER "{ndk}/x86_64-linux-android34-clang")',
             f'set(CMAKE_CXX_COMPILER "{ndk}/x86_64-linux-android34-clang++")',
             "set(CMAKE_ASM_COMPILER ${CMAKE_C_COMPILER})", "set(CMAKE_POSITION_INDEPENDENT_CODE ON)",
             'set(CMAKE_SHARED_LINKER_FLAGS_INIT "-static-libstdc++ -Wl,-Bsymbolic")']
    lines += [f'set(CMAKE_{tool.upper()} "{ndk}/llvm-{tool}")' for tool in ("ar", "ranlib", "strip")]
    toolchain.write_text("\n".join(lines) + "\n")
    off = ("BUILD_TESTS", "BUILD_PVR", "WARNINGS_AS_ERRORS", "BUILD_WSI_XCB", "BUILD_WSI_WAYLAND", "BUILD_BENCHMARKS")
    run("cmake", "-S", source, "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
        f"-DCMAKE_TOOLCHAIN_FILE={toolchain}", "-DREACTOR_BACKEND=Subzero",
        *(f"-DSWIFTSHADER_{name}=0" for name in off), stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, f"-j{jobs}", "vk_swiftshader", stdout=subprocess.DEVNULL)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        part = Path(tmp) / "part"
        part.mkdir()
        run(ndk / "llvm-strip", "-o", part / "vulkan.pastel.so", build / "libvk_swiftshader.so")
        shutil.copyfile(source / "LICENSE.txt", part / "LICENSE.txt")
        shutil.rmtree(kept, ignore_errors=True)
        part.rename(kept)
    return kept


def host_library(ndk, root, out):
    run(ndk / "x86_64-linux-android34-clang++", "-std=c++20", "-O2", "-msse4.2", "-fPIC", "-shared",
        "-static-libstdc++", "-fvisibility=hidden", "-Wall", "-Wno-unused-function",
        "-Wno-reserved-user-defined-literal", "-Wl,--exclude-libs,ALL", "-Wl,-soname,libaxe.so", "-s", "-o", out,
        *sorted((RUNTIME / "native").glob("*.cpp")), "-Wl,--allow-shlib-undefined", root / "system/lib64/libgui.so",
        "-lmediandk", "-lnativewindow", "-landroid", "-llog", "-lm")


def host_classes(cache, root, work, out):
    with tarfile.open(acquire(cache, JDK)) as archive:
        archive.extractall(work, filter="data")
    java = work / "jdk-21.0.2/bin"
    path = next(line.split("=", 1)[1] for line in (RUNTIME / "environment").read_text().splitlines()
                if line.startswith("BOOTCLASSPATH="))
    stubs, classes = work / "stubs.jar", work / "classes"
    jars = [root / p.lstrip("/") for p in dict.fromkeys(path.split(":")) if not p.endswith("/axe.jar")]
    run("python3", RUNTIME / "stubs.py", stubs, *jars, stdout=subprocess.DEVNULL)
    classes.mkdir()
    run(java / "javac", "-nowarn", "-source", "8", "-target", "8", "-Xlint:none", "-bootclasspath", stubs, "-d",
        classes, *sorted((RUNTIME / "java").rglob("*.java")))
    run(java / "java", "-cp", acquire(cache, D8), "com.android.tools.r8.D8", "--release", "--min-api", "34", "--lib",
        stubs, "--output", out, *sorted(classes.rglob("*.class")))


def copy(src, dst, skip=()):
    if src.is_dir() and not src.is_symlink():
        shutil.copytree(src, dst, symlinks=True, dirs_exist_ok=True,
                        ignore=lambda at, names: [n for n in names if str((Path(at) / n).relative_to(src)) in skip])
    elif src.is_symlink() or src.exists():
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst, follow_symlinks=False)


def assemble(root, tree):
    """Only what the runtime opens: no phone apps, no 32-bit code, no services."""
    copy(root / "system", tree / "system", {"app", "priv-app", "apex", "framework/x86", "framework/oat/x86", "lib",
                                             "bin", "media", "xbin"})
    for name in ("linker64", "app_process64", "sh", "toybox"):
        copy(root / "system/bin" / name, tree / "system/bin" / name)
    for name in ("cat", "ls", "id", "getprop", "ps", "sleep"):
        (tree / "system/bin" / name).symlink_to("toybox")
    for lib in (root / "vendor/lib64/egl").glob("*_angle.so"):
        copy(lib, tree / "vendor/lib64/egl" / lib.name)
    copy(root / "product/app/webview", tree / "product/app/webview")
    for part in ("product", "system_ext"):
        (tree / part).mkdir(exist_ok=True)
        for name in ("lib64", "overlay", "framework"):
            copy(root / part / name, tree / part / name)
    copy(root / "apex/apex-info-list.xml", tree / "apex/apex-info-list.xml")
    for module in sorted((root / "apex").glob("com.android.*")):
        name, target = module.name, tree / "apex" / module.name
        target.mkdir(parents=True)
        copy(module / "apex_manifest.pb", target / "apex_manifest.pb")
        if "vndk" in name or "adbd" in name:
            continue
        parts = ["javalib", "etc"]
        if name not in ("com.android.virt", "com.android.btservices"):
            parts.append("lib64")
        if name == "com.android.runtime":
            parts.append("bin")
        for part in parts:
            copy(module / part, target / part)
    copy(root / "apex/com.android.art/bin/dex2oat64", tree / "apex/com.android.art/bin/dex2oat64")
    config = tree / "linkerconfig"
    config.mkdir()
    (config / "apex.libraries.config.txt").touch()
    for name in ("ld.config.txt", "environment"):
        shutil.copyfile(RUNTIME / name, config / name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path,
                        default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--work", type=Path, help="folder for temporary files, on the volume of the destination")
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache, dest = args.cache.resolve(), args.destination.resolve()
    dest.parent.mkdir(parents=True, exist_ok=True)
    # Not in /tmp: the unpacked image needs several gigabytes.
    with tempfile.TemporaryDirectory(prefix="axe-", dir=args.work or dest.parent) as tmp:
        work, out = Path(tmp), Path(tmp) / "out"
        tree, licenses = out / "tree", out / "licenses"
        licenses.mkdir(parents=True)
        print("AXE: unpacking Android", flush=True)
        sdk = acquire(cache, SDK)
        root = extract(sdk, work)
        prefix = "android-ndk-r27c/toolchains/llvm/prebuilt/linux-x86_64/"
        unzip(acquire(cache, NDK), work, prefix)
        ndk = work / prefix / "bin"
        print("AXE: building the graphics library", flush=True)
        graphics = swiftshader(cache, ndk, work, args.jobs)
        print("AXE: building the host layer", flush=True)
        assemble(root, tree)
        copy(graphics / "vulkan.pastel.so", tree / "vendor/lib64/hw/vulkan.pastel.so")
        host_library(ndk, root, tree / "system/lib64/libaxe.so")
        host_classes(cache, root, work, tree / "system/framework/axe.jar")
        run(os.getenv("CC", "cc"), "-static", "-O2", "-s", "-Wall", RUNTIME / "launcher/enter.c", "-o", out / "enter")
        shutil.copyfile(graphics / "LICENSE.txt", licenses / "SwiftShader.txt")
        for part in ("system", "product", "vendor"):
            copy(root / part / "etc/NOTICE.xml.gz", licenses / f"android-{part}.xml.gz")
        with ZipFile(sdk) as archive:
            (licenses / "android.txt").write_bytes(archive.read("x86_64/NOTICE.txt"))
        (licenses / "sources.tsv").write_text("".join(f"{n}\t{h}\t{u}\n" for n, u, h in (SDK, NDK, D8, JDK))
                                              + f"SwiftShader\t{SWIFTSHADER[1]}\t{SWIFTSHADER[0]}\n")
        shutil.rmtree(dest, ignore_errors=True)
        out.rename(dest)
    print(f"AXE: {sum(1 for p in dest.rglob('*') if p.is_file())} files ready", flush=True)


if __name__ == "__main__":
    main()
