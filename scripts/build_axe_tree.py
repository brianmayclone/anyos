#!/usr/bin/env python3
"""Build the Android 14 tree of AXE from pinned open-source inputs.

Output: DEST/enter (launcher), DEST/tree (system files), DEST/licenses.
Android itself is built from its free sources, see build_android.py. The rest
comes from Mesa, from microG and from bin/axe/runtime.
"""
import argparse
import fcntl
import hashlib
import inspect
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time

from build_axe import D8, JDK, acquire
import prebuilt

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT / "bin/axe/runtime"
ORBIT = ROOT / "bin/axe/orbit"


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


def dump(image, target):
    target.mkdir(parents=True, exist_ok=True)
    run("debugfs", "-R", f"rdump / {target}", image, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if not any(target.iterdir()):
        raise RuntimeError(f"nothing extracted from {image.name}")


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


def toolkit(cache):
    """The compiler, headers and libraries for Android, see build_android_kit.py."""
    import build_android_kit as kit
    return keep(cache, kit.name(), kit.build, kit.name())


def cmake_toolchain(ndk, work):
    """The file that makes CMake build for Android."""
    file = work / "android.cmake"
    lines = ["set(CMAKE_SYSTEM_NAME Android)", "set(CMAKE_SYSTEM_VERSION 1)", "set(CMAKE_SYSTEM_PROCESSOR x86_64)",
             f'set(CMAKE_C_COMPILER "{ndk}/x86_64-linux-android34-clang")',
             f'set(CMAKE_CXX_COMPILER "{ndk}/x86_64-linux-android34-clang++")',
             "set(CMAKE_ASM_COMPILER ${CMAKE_C_COMPILER})", "set(CMAKE_POSITION_INDEPENDENT_CODE ON)"]
    lines += [f'set(CMAKE_{tool.upper()} "{ndk}/llvm-{tool}")' for tool in ("ar", "ranlib", "strip")]
    file.write_text("\n".join(lines) + "\n")
    return file


def host_library(ndk, root, out):
    run(ndk / "x86_64-linux-android34-clang++", "-std=c++20", "-O2", "-msse4.2", "-fPIC", "-shared",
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path,
                        default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)  # The same rights in every checkout.
    import build_a64  # These need this module.
    import build_android
    import build_android_kit
    import axe_start_image
    import build_axe_lavapipe as lavapipe
    import build_axe_services as services
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache, dest = args.cache.resolve(), args.destination.resolve()

    def toolchain():
        return toolkit(cache) / "bin"

    def graphics(work, out):
        print("AXE: building the graphics library", flush=True)
        ndk = toolchain()
        lavapipe.library(cache, ndk, cmake_toolchain(ndk, work), args.jobs, work, out)

    def host(work, out):
        print("AXE: building the host layer", flush=True)
        ndk, tree = toolchain(), base / "tree"
        (out / "tree/system/lib64").mkdir(parents=True)
        (out / "tree/system/bin").mkdir()
        (out / "tree/system/framework").mkdir()
        (out / "tree/linkerconfig").mkdir()
        host_library(ndk, tree, out / "tree/system/lib64/libaxe.so")
        a64 = build_a64.build_a64(cache, ndk, args.jobs)
        bridge_library(ndk, a64, out / "tree/system/lib64/libaxebridge.so")
        translator(ndk, out / "tree/system/bin/axe-arm64")
        (out / "licenses").mkdir()
        for origin, folder in (("liba64", a64), ("tools", toolkit(cache))):
            for text in (folder / "licenses").iterdir():
                shutil.copyfile(text, out / "licenses" / f"{origin}-{text.name}")
        host_classes(cache, tree, work, out / "tree/system/framework/axe.jar")
        (out / "tree/linkerconfig/apex.libraries.config.txt").touch()
        (out / "tree/vendor/etc").mkdir(parents=True)
        for name in ("audio_policy_configuration.xml", "media_profiles_V1_0.xml"):
            shutil.copyfile(RUNTIME / name, out / "tree/vendor/etc" / name)
        # A small game that comes with the system
        run("sh", ORBIT / "build.sh", work / "orbit")
        copy(work / "orbit/Orbit.apk", out / "tree/system/app/Orbit/Orbit.apk")
        for name in ("ld.config.txt", "environment"):
            shutil.copyfile(RUNTIME / name, out / "tree/linkerconfig" / name)
        run(os.getenv("CC", "cc"), "-static", "-O2", "-s", "-Wall", *sorted((RUNTIME / "launcher").glob("*.c")), "-o", out / "enter")

    # Several checkouts share this cache. Building twice at once would only
    # write gigabytes twice.
    with (cache / "tree.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        vulkan = keep(cache, lavapipe.name(), graphics, lavapipe.name())
        shared = keep(cache, services.name(), lambda work, out: services.build(cache, out))
        base = keep(cache, build_android.name(), lambda work, out: build_android.build(work, out, args.jobs), build_android.name())
        sources = sorted(p for folder in (RUNTIME, ORBIT) for p in folder.rglob("*") if p.is_file())
        layer = keep(cache, "host-" + key(inspect.getsource(host_library), inspect.getsource(host_classes), inspect.getsource(bridge_library), build_a64.name(), base.name, build_android_kit.name(), D8[2], JDK[2], *sources), host)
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
        listed.write_text("".join(f"{n}\t{h}\t{u}\n" for n, u, h in (D8, JDK, *lavapipe.SOURCES, *services.SOURCES))
                          + f"dynarmic\t{build_a64.DYNARMIC[1]}\t{build_a64.DYNARMIC[0]}\n"
                          + "\t".join((build_a64.BOOST[0], build_a64.BOOST[2], build_a64.BOOST[1])) + "\n" + mark)
    axe_start_image.check(dest / "tree/system/framework/x86_64")
    print(f"AXE: {sum(1 for p in dest.rglob('*') if p.is_file())} files ready", flush=True)


if __name__ == "__main__":
    main()
