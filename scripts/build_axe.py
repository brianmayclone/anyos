#!/usr/bin/env python3
"""Stage the selected open-source Android 14 userspace for x86-64 anyOS."""
import argparse
import base64
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests/axe"))
import art

# Host tools and source archives never enter the system image.
SDK = ("x86_64-34_r04.zip",
       "https://dl.google.com/android/repository/sys-img/android/x86_64-34_r04.zip",
       "b57f6386af25b0fe5488e77196b43c03778c6760e6f4311611d090391b9cb2b3")
APEX = ("runtime.apex",
        "https://android.googlesource.com/platform/prebuilts/runtime/+/android-14.0.0_r1/"
        "mainline/runtime/apex/com.android.runtime-x86_64.apex?format=TEXT",
        "f5c29f27b3d0cd0fe297e6f46dcbfba89485549086599348d90ca075f2eab3fa")
JNI = ("jni.h", "https://android.googlesource.com/platform/libnativehelper/"
       "+/android-14.0.0_r1/include_jni/jni.h?format=TEXT",
       "c88ce2cb6ce10378cd4c706a3a2ad017794aedb9314ddcc341e39b470cdb601a")
D8 = ("r8-8.5.35.jar", "https://dl.google.com/dl/android/maven2/com/android/tools/r8/"
      "8.5.35/r8-8.5.35.jar",
      "4733945987ee0a840fafc34080b135259e01678412e07212b23f706334290294")
JDK = ("openjdk-21.0.2.tar.gz", "https://download.java.net/java/GA/jdk21.0.2/"
       "f2283984656d49d69e91c558476027ac/13/GPL/openjdk-21.0.2_linux-x64_bin.tar.gz",
       "a2def047a73941e01a73739f92755f86b895811afb1f91243db214cff5bdac3f")


# The same files in the source archive of Fedora, for when the first server
# cannot be reached. mesa.freedesktop.org only leads back to that one.
FEDORA = "https://src.fedoraproject.org/lookaside/pkgs/mesa"
MIRRORS = {
    "mesa-25.0.7.tar.xz": f"{FEDORA}/mesa-25.0.7.tar.xz/sha512/825bbd8bc5507de147488519786c0200afacf97dae621c80ead24b2c5dd55c5a"
                          "442757ac8452698ae611e9344025465080795cf8f2dc4eb7ce07b5cc521b2b5c/mesa-25.0.7.tar.xz",
    "mesa-25.1.9.tar.xz": f"{FEDORA}/mesa-25.1.9.tar.xz/sha512/27d7202968f5639dda590d3647d72c6857cac74031e273edd651fc8ed7f04bda"
                          "335bccd8a65a961cec368d45d6fe20d004b5375f095266459074f4bc74f5ed98/mesa-25.1.9.tar.xz",
}


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def acquire(cache, spec):
    name, url, expected = spec
    final = cache / name
    if final.is_file() and digest(final) == expected:
        return final
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError(f"offline AXE cache missing verified {name}")
    print(f"AXE: downloading {name}", flush=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        target = Path(tmp) / name
        for address in filter(None, (url, MIRRORS.get(name))):
            done = subprocess.run(["curl", "--proto", "=https", "--proto-redir", "=https",
                                   "-fsSL", "--retry", "3", "--connect-timeout", "30",
                                   "--max-time", "1800", "-o", target, address])
            if done.returncode == 0:
                break
        done.check_returncode()
        if url.endswith("?format=TEXT"):
            target.write_bytes(base64.b64decode(target.read_bytes(), validate=True))
        if digest(target) != expected:
            raise RuntimeError(f"unexpected SHA-256 for {name}")
        target.replace(final)
    return final


def host_tools(cache, work):
    d8 = acquire(cache, D8)
    if os.environ.get("JAVA_HOME"):
        java = Path(os.environ["JAVA_HOME"]).resolve() / "bin/java"
    else:
        with tarfile.open(acquire(cache, JDK)) as archive:
            archive.extractall(work, filter="data")
        java = work / "jdk-21.0.2/bin/java"
    os.environ.update(AXE_JAVA=str(java), AXE_D8=str(d8),
                      PATH=str(work) + os.pathsep + os.environ["PATH"])
    for tool, cmd in (("javac", "-m jdk.compiler/com.sun.tools.javac.Main"),
                      ("d8", '-cp "$AXE_D8" com.android.tools.r8.D8')):
        wrapper = work / tool
        wrapper.write_text(f'#!/bin/sh\nexec "$AXE_JAVA" {cmd} "$@"\n')
        wrapper.chmod(0o700)


def extract_image(sdk, work, licenses):
    target = work / "system.ext4"
    with ZipFile(sdk) as archive:
        (licenses / "NOTICE.txt").write_bytes(archive.read("x86_64/NOTICE.txt"))
        with archive.open("x86_64/system.img") as src, target.open("wb") as dst:
            src.seek(3 * 1024 * 1024)
            zero = bytes(65536)
            while chunk := src.read(len(zero)):
                if chunk == zero:
                    dst.seek(len(zero), 1)
                else:
                    dst.write(chunk)
            dst.truncate()
    art.dump(target, "/system/etc/NOTICE.xml.gz", licenses / "NOTICE.xml.gz")
    return target


def inventory(out):
    files = sorted(p for p in out.rglob("*") if p.is_file())
    for file in files:
        name = file.relative_to(out).as_posix()
        if name.endswith(".apk") and name != "system/framework/framework-res.apk":
            raise RuntimeError(f"unexpected app in release image: {name}")
        if file.is_symlink() or not file.stat().st_size:
            raise RuntimeError(f"invalid runtime file: {name}")
    allow = (ROOT / "tests/axe/runtime.files").read_text().splitlines()
    if [f.relative_to(out).as_posix() for f in files] != allow:
        raise RuntimeError("runtime does not match the reviewed file list")
    return files


def stage(cache, tmp, destination):
    work = tmp / "build"
    out = tmp / "output"
    licenses = out / "licenses"
    work.mkdir()
    licenses.mkdir(parents=True)
    sdk = acquire(cache, SDK)
    bionic = acquire(cache, APEX)
    jni = acquire(cache, JNI)
    host_tools(cache, work)
    image = extract_image(sdk, work, licenses)
    (out / "runtime.apex").symlink_to(bionic)
    art.stage(image, work, out, release=True, jni_header=jni.read_bytes())
    (out / "runtime.apex").unlink()
    image.unlink()
    shutil.copyfile(ROOT / "tests/axe/NOTICE.md", licenses / "README.md")
    (licenses / "sources.tsv").write_text("".join(
        f"{name}\t{sha}\t{url}\n" for name, url, sha in (SDK, APEX, JNI, D8, JDK)))
    files = inventory(out)
    manifest = out / "SHA256SUMS"
    manifest.write_text("".join(f"{digest(f)}  {f.relative_to(out)}\n" for f in files))
    # Do not replace the independently staged NativeActivity or Orbit files.
    for src in files + [manifest]:
        path = destination / src.relative_to(out)
        path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as fd:
            part = Path(fd.name)
        try:
            shutil.copyfile(src, part)
            part.chmod(0o755 if path.parent.name == "bin" and path.name != "axe-profiles" else 0o644)
            part.replace(path)
        finally:
            part.unlink(missing_ok=True)
    print(f"AXE: staged {len(files)} runtime and notice files", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE",
                        Path.home() / ".cache/anyos/axe"))
    args = parser.parse_args()
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="anyos-axe-") as tmp:
        stage(args.cache.resolve(), Path(tmp), args.destination.resolve())


if __name__ == "__main__":
    main()
