#!/usr/bin/env python3
"""Stage optional vendor packages into a private anyOS sysroot before mkimage."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request


# Use the full Intel/AMD Windows package selected by the vendor's small
# bootstrap executable. The ARM build and the installer itself cannot run in WXE.
PACKAGES = {
    "geekbench-linux": (
        "https://geekbench-cdn.b-cdn.net/Geekbench-7.1.2-Linux.tar.gz",
        "95bf6b6daaa69114fec0f512220e2465600151bd75af799a6548dcf427247c5f",
        "lxe/rootfs/opt/geekbench",
    ),
    "geekbench-windows": (
        "https://cdn.geekbench.com//Geekbench-7.1.2-WindowsX86Setup.exe",
        "640cec9a1d6e6c0170067ec633ac954082abc6a4918dff9dcd2c200c2de20998",
        "wxe/drive_c/Geekbench",
    ),
    "gimp-windows": (
        "https://download.gimp.org/gimp/v2.10/windows/gimp-2.10.34-setup.exe",
        "1cf2f422e4ab887415222d736313a38372012c5f3f46a2d2cff18245b22d04cd",
        "wxe/drive_c/GIMP",
    ),
    "libreoffice-windows": (
        "https://download.documentfoundation.org/libreoffice/stable/26.8.3/win/x86_64/LibreOffice_26.8.3_Win_x86-64.msi",
        "0e6918c273eabbdbbd800ee0dacbbf130a14c13c2e4cec861b06dd59e015bf94",
        "wxe/drive_c/LibreOffice",
    ),
}


def check_hash(archive, digest):
    checksum = hashlib.sha256()
    with archive.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            checksum.update(chunk)
    if checksum.hexdigest() != digest:
        raise SystemExit(f"SHA-256 mismatch for {archive.name}")


def verified_package(url, digest, cache, work):
    name = url.rsplit("/", 1)[1]
    archive = (cache or work) / name
    if not archive.is_file():
        print(f"Downloading {name}", flush=True)
        archive = work / name
        with urllib.request.urlopen(url, timeout=120) as src, archive.open("wb") as out:
            shutil.copyfileobj(src, out)
    check_hash(archive, digest)
    return archive


def stage_vc_runtime(redist, target, work):
    # This package layout is specific to the pinned Microsoft x64 installer.
    # WXE supplies its own vcruntime140.dll.
    check_hash(redist, "7aca0477c32519e54d888102ecf02495c8c05f83d61858a73bf75958ddc29835")
    temp = work / "runtime"
    temp.mkdir()
    for cab in [redist.resolve(), "a4"]:
        subprocess.run(["cabextract", "-q", cab], cwd=temp, check=True)
    for name in ("concrt140", "msvcp140", "msvcp140_1", "msvcp140_2",
                 "msvcp140_atomic_wait", "msvcp140_codecvt_ids", "vcruntime140_1"):
        shutil.copyfile(temp / (name + ".dll_amd64"), target / (name + ".dll"))


def unpack(package, archive, work):
    app = work / "app"
    if package == "geekbench-linux":
        app.mkdir()
        with tarfile.open(archive, "r:gz") as tar:
            for entry in tar:
                if entry.isfile():
                    # Copy only regular files from this flat distribution.
                    with tar.extractfile(entry) as src, (app / Path(entry.name).name).open("xb") as out:
                        shutil.copyfileobj(src, out)
                    if entry.mode & 0o111:
                        (app / Path(entry.name).name).chmod(0o755)
        required = ["geekbench7", "geekbench_x86_64", "geekbench-workload.plxr"]
    elif package == "geekbench-windows":
        subprocess.run(["7z", "x", "-o" + str(app), str(archive), "*.exe", "*.dll", "*.plxr",
                        "-x!vc_redist.x64.exe", "-x!$PLUGINSDIR/*"], check=True)
        required = ["geekbench7.exe", "geekbench_x86_64.exe", "geekbench-workload.plxr"]
    elif package == "libreoffice-windows":
        extracted = work / "msi"
        extracted.mkdir()
        subprocess.run(["msiextract", "-C", extracted, archive], check=True,
                       stdout=subprocess.DEVNULL)
        # msitools versions differ in how they expand the MSI directory table.
        roots = [p.parent.parent for p in extracted.rglob("program/soffice.bin")]
        if len(roots) != 1:
            raise SystemExit("Expected one LibreOffice installation in the MSI")
        roots[0].rename(app)
        # A normal installation selects UI languages. Unpacking the MSI
        # installs every locale, which makes the UNO registry very large.
        registry = app / "share/registry"
        for path in registry.glob("Langpack-*.xcd"):
            if path.stem not in ("Langpack-en-US", "Langpack-de"):
                path.unlink()
        for pattern in ("registry_*.xcd", "fcfg_langpack_*.xcd"):
            for path in (registry / "res").glob(pattern):
                if path.stem.rsplit("_", 1)[-1] not in ("en-US", "de"):
                    path.unlink()
        required = ["program/soffice.bin", "program/bootstrap.ini", "program/mergedlo.dll",
                    "program/sal3.dll", "share/registry/main.xcd", "share/registry/writer.xcd"]
    else:
        subprocess.run(["innoextract", "--collisions", "rename", "-ms", "-d", work,
                        "-I", "app/bin", "-I", "app/lib", "-I", "app/share", "-I", "app/etc",
                        archive], check=True)
        # In this installer the unsuffixed collision is usually the 32-bit file.
        for file in app.rglob("*#*"):
            if file.is_file():
                name, component = file.name.rsplit("#", 1)
                if component in ("deps64", "gimp64"):
                    file.replace(file.with_name(name))
                elif component in ("deps32", "gimp32", "gimp32on64"):
                    file.unlink()
        required = ["bin/gimp-2.10.exe", "bin/gimp-console-2.10.exe", "bin/libglib-2.0-0.dll",
                    "etc/gimp/2.0/gimprc", "share/gimp/2.0", "lib/gimp/2.0"]
    for path in required:
        if not (app / path).exists():
            raise SystemExit(f"Incomplete {package} package, missing {path}")
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sysroot", type=Path, required=True, help="private image tree or overlay")
    parser.add_argument("--cache", type=Path, help="look for existing installers here before downloading")
    parser.add_argument("--vc-redist", type=Path, help="local x64 VC redistributable for LibreOffice")
    parser.add_argument("packages", choices=PACKAGES, nargs="+")
    args = parser.parse_args()
    if args.vc_redist and "libreoffice-windows" not in args.packages:
        parser.error("--vc-redist requires libreoffice-windows")
    for package in args.packages:
        url, digest, relative = PACKAGES[package]
        dest = args.sysroot / "System/var" / relative
        if dest.exists():
            raise SystemExit(f"Refusing to overwrite {dest}")
        dest.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
            work = Path(tmp)
            archive = verified_package(url, digest, args.cache, work)
            app = unpack(package, archive, work)
            if package == "libreoffice-windows" and args.vc_redist:
                stage_vc_runtime(args.vc_redist, app / "program", work)
            app.rename(dest)
        print(f"Staged {package} in {dest}")


if __name__ == "__main__":
    main()
