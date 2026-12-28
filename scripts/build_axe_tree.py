#!/usr/bin/env python3
"""Build the Android 14 tree of AXE from pinned open-source inputs.

Output: DEST/enter (launcher), DEST/tree (system files), DEST/licenses.
Everything comes from the AOSP system image without Google apps, from
Mesa, from microG and from bin/axe/runtime. Host tools never enter the output.
"""
import argparse
import fcntl
import hashlib
import inspect
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
from zipfile import ZipFile

from build_axe import D8, JDK, SDK, acquire
import prebuilt

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT / "bin/axe/runtime"
NDK = ("android-ndk-r27c-linux.zip", "https://dl.google.com/android/repository/android-ndk-r27c-linux.zip",
       "59c2f6dc96743b5daf5d1626684640b20a6bd2b1d85b13156b90333741bad5cc")
SUPER = 2 << 20
PARTITIONS = ("system", "system_ext", "product", "vendor")


def run(*cmd, **kw):
    """Output sent to DEVNULL still appears when the program fails."""
    cmd = [str(c) for c in cmd]
    if kw.get("stdout") is not subprocess.DEVNULL:
        subprocess.run(cmd, check=True, **kw)
        return
    with tempfile.TemporaryFile() as log:
        try:
            subprocess.run(cmd, check=True, **{**kw, "stdout": log})
        except subprocess.CalledProcessError:
            log.seek(0)
            lines = log.read().decode(errors="replace").splitlines()
            print("\n".join(lines[-80:]), file=sys.stderr, flush=True)
            raise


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


def extract(sdk, work, system="x86_64/system.img"):
    """Unpack the system image and its modules."""
    root = work / "root"
    with ZipFile(sdk) as archive:
        with archive.open(system) as src:
            found = partitions(src)
        for name in PARTITIONS:
            offset, left = found[name]
            image = work / f"{name}.ext4"
            with archive.open(system) as src, image.open("wb") as dst:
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


def key(*parts):
    """Name of a cache entry: everything that decides about its content."""
    found = hashlib.sha256()
    for part in parts:
        data = part.read_bytes() if isinstance(part, Path) else str(part).encode()
        found.update(len(data).to_bytes(8, "little") + data)
    return found.hexdigest()[:24]


def keep(cache, name, build, shared=None):
    """A finished folder of the cache. Only the first caller builds it, or downloads it under its shared name."""
    kept = cache / name
    if not kept.is_dir():
        with tempfile.TemporaryDirectory(prefix="work-", dir=cache) as tmp:
            out = Path(tmp) / "out"
            out.mkdir()
            if not (shared and prebuilt.fetch(shared, out)):
                build(Path(tmp), out)
                if shared:
                    prebuilt.offer(shared, out)
            out.rename(kept)
    os.utime(kept)
    return kept


def link(src, dst):
    """Repeat a folder without using its space again."""
    def one(a, b):
        # Never write into a file that the cache may share.
        Path(b).unlink(missing_ok=True)
        try:
            os.link(a, b, follow_symlinks=False)
        except OSError:
            shutil.copy2(a, b, follow_symlinks=False)
    shutil.copytree(src, dst, symlinks=True, dirs_exist_ok=True, copy_function=one)


def cmake_toolchain(ndk, work, cpu="x86_64"):
    """The file that makes CMake build for Android."""
    file = work / "android.cmake"
    lines = ["set(CMAKE_SYSTEM_NAME Android)", "set(CMAKE_SYSTEM_VERSION 1)", f"set(CMAKE_SYSTEM_PROCESSOR {cpu})",
             f'set(CMAKE_C_COMPILER "{ndk}/{cpu}-linux-android34-clang")',
             f'set(CMAKE_CXX_COMPILER "{ndk}/{cpu}-linux-android34-clang++")',
             "set(CMAKE_ASM_COMPILER ${CMAKE_C_COMPILER})", "set(CMAKE_POSITION_INDEPENDENT_CODE ON)"]
    lines += [f'set(CMAKE_{tool.upper()} "{ndk}/llvm-{tool}")' for tool in ("ar", "ranlib", "strip")]
    file.write_text("\n".join(lines) + "\n")
    return file


def host_library(ndk, root, out, *, arm64=False):
    arch = "aarch64" if arm64 else "x86_64"
    flags = [] if arm64 else ["-msse4.2"]
    run(ndk / f"{arch}-linux-android34-clang++", "-std=c++20", "-O2", *flags, "-fPIC", "-shared",
        "-static-libstdc++", "-fvisibility=hidden", "-Wall", "-Wno-unused-function",
        "-Wno-reserved-user-defined-literal", "-Wl,--exclude-libs,ALL", "-Wl,-soname,libaxe.so", "-s", "-o", out,
        *sorted((RUNTIME / "native").glob("*.cpp")), "-Wl,--allow-shlib-undefined", root / "system/lib64/libgui.so",
        "-lmediandk", "-lnativewindow", "-landroid", "-llog", "-lm")


def bridge_library(ndk, a64, out):
    """Runs ARM64 app code, see docs/axe/arm64.md."""
    run(ndk / "x86_64-linux-android34-clang++", "-std=c++20", "-O2", "-fPIC", "-shared", "-static-libstdc++",
        "-fvisibility=hidden", "-fno-c++-static-destructors", "-Wall", "-Wl,--exclude-libs,ALL", "-Wl,-soname,libaxebridge.so", "-Wl,--build-id=sha1", "-Wl,-z,defs", "-s",
        f"-I{a64}", "-o", out, *sorted((RUNTIME / "bridge").glob("*.cpp")), a64 / "liba64.a", "-llog", "-lm", "-ldl")


def translator(ndk, out):
    """Starts the ARM64 programs of apps."""
    run(ndk / "x86_64-linux-android34-clang++", "-std=c++20", "-O2", "-fPIE", "-pie", "-nostdlib++", "-Wall", "-s",
        "-o", out, RUNTIME / "launcher/arm64.cpp", "-ldl")


def host_classes(cache, root, work, out):
    with tarfile.open(acquire(cache, JDK)) as archive:
        archive.extractall(work, filter="data")
    compile_classes(work / "jdk-21.0.2/bin", acquire(cache, D8), root, work, out)


def compile_classes(java, d8, root, work, out):
    path = next(line.split("=", 1)[1] for line in (RUNTIME / "environment").read_text().splitlines()
                if line.startswith("BOOTCLASSPATH="))
    stubs, classes = work / "stubs.jar", work / "classes"
    jars = [root / p.lstrip("/") for p in dict.fromkeys(path.split(":")) if not p.endswith("/axe.jar")]
    run("python3", RUNTIME / "stubs.py", stubs, *jars, stdout=subprocess.DEVNULL)
    classes.mkdir()
    run(java / "javac", "-nowarn", "-source", "8", "-target", "8", "-Xlint:none", "-bootclasspath", stubs, "-d",
        classes, *sorted((RUNTIME / "java").rglob("*.java")))
    run(java / "java", "-cp", d8, "com.android.tools.r8.D8", "--release", "--min-api", "34", "--lib",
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
    for name in ("linker64", "app_process64", "sh", "toybox", "toolbox"):
        copy(root / "system/bin" / name, tree / "system/bin" / name)
    # The commands of the shell, for apps with a terminal. Two programs hold them all.
    for link in sorted((root / "system/bin").iterdir()):
        if link.is_symlink() and os.readlink(link) in ("toybox", "toolbox"):
            (tree / "system/bin" / link.name).symlink_to(os.readlink(link))
    for lib in (root / "vendor/lib64/egl").glob("*_angle.so"):
        copy(lib, tree / "vendor/lib64/egl" / lib.name)
    # The audio driver. Its sound card is the host layer.
    audio = [*(root / "vendor/lib64").glob("android.hardware.audio*@7.[01]*.so"),
             *(root / "vendor/lib64/hw").glob("android.hardware.audio*@7.1-impl.ranchu.so"),
             root / "vendor/lib64/libtinyalsav2.so", root / "vendor/lib64/libmediautils_vendor.so",
             # Equalizer, bass, reverb, loudness, compressor. /system/etc/audio_effects.xml names them.
             root / "vendor/lib64/hw/android.hardware.audio.effect@7.0-impl.so", root / "vendor/lib64/libeffects.so",
             *(root / "vendor/lib64/soundfx" / f"lib{name}.so"
               for name in ("bundlewrapper", "reverbwrapper", "visualizer", "downmix", "ldnhncr", "dynproc"))]
    for lib in audio:
        copy(lib, tree / lib.relative_to(root))
    for name in ("audio_policy_volumes.xml", "default_volume_tables.xml"):
        copy(root / "vendor/etc" / name, tree / "vendor/etc" / name)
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


def tidy(tree):
    """Links that also work outside the container, and the same rights everywhere."""
    for path in [tree, *tree.rglob("*")]:
        if path.is_symlink():
            target = os.readlink(path)
            if target.startswith("/"):
                path.unlink()
                path.symlink_to(os.path.relpath(tree / target[1:], path.parent))
        else:
            path.chmod(0o755 if path.is_dir() or path.stat().st_mode & 0o111 else 0o644)


def require_arm64(file):
    with file.open("rb") as stream:
        header = stream.read(64)
    if (len(header) != 64 or header[:7] != b"\x7fELF\x02\x01\x01"
            or struct.unpack_from("<HH", header, 16) not in ((2, 183), (3, 183))):
        raise SystemExit(f"AXE: expected an AArch64 ELF at {file}")


def arm64_host(dest, root, ndk, java, d8):
    """Build only the native host overlay against an existing local ARM64 tree."""
    for name in ("apex/com.android.runtime/bin/linker64", "apex/com.android.art/lib64/libart.so",
                 "system/bin/app_process64", "system/lib64/libgui.so"):
        require_arm64(root / name)
    if dest.exists():
        raise SystemExit(f"AXE: choose a new overlay directory, {dest} already exists")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        work = Path(tmp)
        stage = work / "overlay"
        tree = stage / "tree"
        for folder in ("system/lib64", "system/framework", "linkerconfig", "vendor/etc"):
            (tree / folder).mkdir(parents=True)
        run(os.getenv("CC", "cc"), "-static", "-O2", "-s", "-Wall",
            *sorted((RUNTIME / "launcher").glob("*.c")), "-o", stage / "enter")
        require_arm64(stage / "enter")
        host_library(ndk, root, tree / "system/lib64/libaxe.so", arm64=True)
        require_arm64(tree / "system/lib64/libaxe.so")
        compile_classes(java, d8, root, work, tree / "system/framework/axe.jar")
        (tree / "linkerconfig/apex.libraries.config.txt").touch()
        for name in ("audio_policy_configuration.xml", "media_profiles_V1_0.xml"):
            shutil.copyfile(RUNTIME / name, tree / "vendor/etc" / name)
        for name in ("ld.config.txt", "environment"):
            shutil.copyfile(RUNTIME / name, tree / "linkerconfig" / name)
        stage.rename(dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path,
                        default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    parser.add_argument("--arm64-host", type=Path, nargs=4, metavar=("TREE", "NDK_BIN", "JDK_BIN", "D8_JAR"),
                        help="build an ARM64 host overlay from local inputs only, without downloads")
    args = parser.parse_args()
    if args.arm64_host:
        return arm64_host(args.destination.resolve(), *args.arm64_host)
    os.umask(0o022)  # The same rights in every checkout.
    import build_a64  # which needs this module
    import axe_start_image
    import build_axe_lavapipe as lavapipe
    import build_axe_services as services
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache, dest = args.cache.resolve(), args.destination.resolve()
    prefix = "android-ndk-r27c/toolchains/llvm/prebuilt/linux-x86_64/"

    def toolchain(work):
        if not (work / prefix).is_dir():
            unzip(acquire(cache, NDK), work, prefix)
        return work / prefix / "bin"

    def graphics(work, out):
        print("AXE: building the graphics library", flush=True)
        ndk = toolchain(work)
        lavapipe.library(cache, ndk, cmake_toolchain(ndk, work), args.jobs, work, out)

    def android(work, out):
        print("AXE: unpacking Android", flush=True)
        sdk = acquire(cache, SDK)
        root = extract(sdk, work)
        assemble(root, out / "tree")
        tidy(out / "tree")
        licenses = out / "licenses"
        licenses.mkdir()
        for part in ("system", "product", "vendor"):
            copy(root / part / "etc/NOTICE.xml.gz", licenses / f"android-{part}.xml.gz")
        with ZipFile(sdk) as archive:
            (licenses / "android.txt").write_bytes(archive.read("x86_64/NOTICE.txt"))

    def host(work, out):
        print("AXE: building the host layer", flush=True)
        ndk, tree = toolchain(work), base / "tree"
        (out / "tree/system/lib64").mkdir(parents=True)
        (out / "tree/system/bin").mkdir()
        (out / "tree/system/framework").mkdir()
        (out / "tree/linkerconfig").mkdir()
        host_library(ndk, tree, out / "tree/system/lib64/libaxe.so")
        a64 = build_a64.build_a64(cache, ndk, args.jobs)
        bridge_library(ndk, a64, out / "tree/system/lib64/libaxebridge.so")
        translator(ndk, out / "tree/system/bin/axe-arm64")
        (out / "licenses").mkdir()
        for text in (a64 / "licenses").iterdir():
            shutil.copyfile(text, out / "licenses" / f"liba64-{text.name}")
        host_classes(cache, tree, work, out / "tree/system/framework/axe.jar")
        (out / "tree/linkerconfig/apex.libraries.config.txt").touch()
        (out / "tree/vendor/etc").mkdir(parents=True)
        for name in ("audio_policy_configuration.xml", "media_profiles_V1_0.xml"):
            shutil.copyfile(RUNTIME / name, out / "tree/vendor/etc" / name)
        for name in ("ld.config.txt", "environment"):
            shutil.copyfile(RUNTIME / name, out / "tree/linkerconfig" / name)
        run(os.getenv("CC", "cc"), "-static", "-O2", "-s", "-Wall", *sorted((RUNTIME / "launcher").glob("*.c")), "-o", out / "enter")

    # Several checkouts share this cache. Building twice at once would only
    # write gigabytes twice.
    with (cache / "tree.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        vulkan = keep(cache, lavapipe.name(), graphics, lavapipe.name())
        shared = keep(cache, services.name(), lambda work, out: services.build(cache, out))
        base = keep(cache, "android-" + key(SDK[2], PARTITIONS, *map(inspect.getsource, (partitions, extract, copy, assemble, tidy))), android)
        sources = sorted(p for p in RUNTIME.rglob("*") if p.is_file())
        layer = keep(cache, "host-" + key(inspect.getsource(host_library), inspect.getsource(host_classes), inspect.getsource(compile_classes), inspect.getsource(bridge_library), build_a64.name(), base.name, NDK[2], D8[2], JDK[2], *sources), host)
        for old in [*cache.glob("android-*"), *cache.glob("host-*")]:
            if old.is_dir() and time.time() - old.stat().st_mtime > 30 * 86400:
                shutil.rmtree(old, ignore_errors=True)
        # A checkout that has this base only gets the small parts again.
        listed = dest / "licenses/sources.tsv"
        mark = f"Android tree\t{base.name}\t{vulkan.name}\t{shared.name}\n"
        if not listed.is_file() or mark not in listed.read_text():
            shutil.rmtree(dest, ignore_errors=True)
            dest.mkdir(parents=True)
            link(base, dest)
            link(shared, dest)
            for driver in vulkan.glob("vulkan.*.so"):
                copy(driver, dest / "tree/vendor/lib64/hw" / driver.name)
            for text in (vulkan / "licenses").iterdir():
                copy(text, dest / "licenses" / f"lavapipe-{text.name}")
        listed.unlink(missing_ok=True)
        link(layer, dest)
        listed.write_text("".join(f"{n}\t{h}\t{u}\n" for n, u, h in (SDK, NDK, D8, JDK, *lavapipe.SOURCES, *services.SOURCES))
                          + f"dynarmic\t{build_a64.DYNARMIC[1]}\t{build_a64.DYNARMIC[0]}\n"
                          + "\t".join((build_a64.BOOST[0], build_a64.BOOST[2], build_a64.BOOST[1])) + "\n" + mark)
    axe_start_image.check(dest / "tree/system/framework/x86_64")
    print(f"AXE: {sum(1 for p in dest.rglob('*') if p.is_file())} files ready", flush=True)


if __name__ == "__main__":
    main()
