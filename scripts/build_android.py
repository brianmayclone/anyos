#!/usr/bin/env python3
"""The Android system files of AXE, built from the free sources of Android.

build_android.py DEST    put the part into DEST, from the build output

Compiling Android takes many hours and 150 GB, so nobody does it on the way to
an image: scripts/build_axe_tree.py takes the finished part, see prebuilt.py.
scripts/android/README.md says how to make a new one. Then these name its place:
  ANYOS_ANDROID_SOURCE    sources with the changes of scripts/android
  ANYOS_ANDROID_OUTPUT    target/product/axe of the build output
  ANYOS_ANDROID_WITHOUT   codecs to leave out of aac,aacenc,avc,hevc,amr.
                          The default avc,hevc,amr is what anyOS offers.
"""
import inspect
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from zipfile import ZipFile

import android_licenses
import android_private
import axe_start_image
import build_axe_tree as axe
import prebuilt

RECIPE = axe.ROOT / "scripts/android"
RELEASE = "android-14.0.0_r75"
# File names and the entries in the list that apps read
CODECS = {"aac": ("libcodec2_soft_axe_aac", r"c2\.android\.aac\.decoder"),
          "aacenc": ("libcodec2_soft_axe_encaac", r"c2\.android\.aac\.encoder"),
          "avc": ("libcodec2_soft_avc", r"c2\.android\.avc\."), "hevc": ("libcodec2_soft_hevc", r"c2\.android\.hevc\."),
          "amr": ("libcodec2_soft_amr", r"c2\.android\.amr(?:nb|wb)\.")}
PROFILES = ("art/build/boot/boot-image-profile.txt", "frameworks/base/boot/boot-image-profile.txt")


def without():
    chosen = sorted(filter(None, os.getenv("ANYOS_ANDROID_WITHOUT", "avc,hevc,amr").split(",")))
    if unknown := set(chosen) - set(CODECS):
        raise SystemExit(f"Unknown codecs: {', '.join(sorted(unknown))}")
    return chosen


def boot_jars():
    """What the start image contains: everything up to framework-adservices. The rest changes with AXE."""
    line = next(l for l in (axe.RUNTIME / "environment").read_text().splitlines() if l.startswith("BOOTCLASSPATH="))
    jars = line.split("=", 1)[1].split(":")
    return jars[:next(i for i, jar in enumerate(jars) if jar.endswith("/framework-adservices.jar")) + 1]


def name():
    recipe = sorted(p for p in RECIPE.rglob("*") if p.is_file() and p.suffix != ".md")
    return "android-" + axe.key(RELEASE, *map(inspect.getsource, (modules, collect, complete, leave_out, start_image, licenses)),
                                *map(inspect.getsource, (axe.assemble, axe.tidy, android_licenses, android_private)), *without(), *boot_jars(),
                                axe.RUNTIME / "ld.config.txt", *recipe)


def modules(root):
    """Unpack the modules (APEX) of the system."""
    names = []
    for apex in sorted((root / "system/apex").glob("*apex")):
        names.append(apex.stem)
        module = root.parent / "module"
        with ZipFile(apex) as archive:
            if "original_apex" in archive.namelist():
                archive.extract("original_apex", module)
                with ZipFile(module / "original_apex") as inner:
                    inner.extract("apex_payload.img", module)
            else:
                archive.extract("apex_payload.img", module)
        axe.dump(module / "apex_payload.img", root / "apex" / apex.stem)
        shutil.rmtree(module)
    lines = "".join(
        f'<apex-info moduleName="{n}" modulePath="/system/apex/{n}.apex" preinstalledModulePath="/system/apex/{n}.apex" '
        'versionCode="340000000" versionName="" isFactory="true" isActive="true" lastUpdateMillis="0" '
        'provideSharedApexLibs="false"/>\n' for n in names)
    (root / "apex/apex-info-list.xml").write_text(
        f'<?xml version="1.0" encoding="utf-8"?>\n<apex-info-list>\n{lines}</apex-info-list>\n')


def collect(source, output, root):
    """The files that AXE needs, in the places that they have on a device."""
    for file in (RECIPE / "files.txt").read_text().split():
        axe.copy(output / file, root / file)
        if not os.path.lexists(root / file):
            raise RuntimeError(f"Android was built without {file}")
    for line in (RECIPE / "commands.txt").read_text().splitlines():
        command, program = line.split()
        if not os.path.lexists(root / "system/bin" / command):
            (root / "system/bin" / command).symlink_to(program)
    (root / "vendor/lib64/egl").mkdir(parents=True, exist_ok=True)
    for library in (root / "system/lib64").glob("*_angle.so"):
        shutil.move(library, root / "vendor/lib64/egl" / library.name)
    for table in ("audio_policy_volumes.xml", "default_volume_tables.xml"):
        axe.copy(source / "frameworks/av/services/audiopolicy/config" / table, root / "vendor/etc" / table)
    modules(root)


def wanted(tree):
    """Libraries that files of the tree ask for and that are not in it, with the partitions that ask."""
    files = [p for p in tree.rglob("*") if p.is_file() and not p.is_symlink() and p.open("rb").read(4) == b"\x7fELF"]
    have = {p.name for p in tree.rglob("*.so")}
    text = subprocess.run(["readelf", "-dW", *files], check=True, capture_output=True, text=True, env={**os.environ, "LC_ALL": "C"}).stdout
    found, part = {}, ""
    for line in text.splitlines():
        if line.startswith("File: "):
            part = Path(line[6:]).relative_to(tree).parts[0]
        elif "(NEEDED)" in line and (library := line.split("[")[1].rstrip("]")) not in have:
            found.setdefault(library, set()).add(part)
    return found


def complete(output, tree):
    """Add what the libraries need from the same build."""
    while missing := wanted(tree):
        added = 0
        for library, parts in missing.items():
            for part in {"vendor" if "vendor" in parts else "system", "system"}:
                file = Path(part) / "lib64" / library
                if (output / file).is_file() and not (tree / file).exists():
                    axe.copy(output / file, tree / file)
                    added += 1
        if not added:
            print("Android: nobody provides", *sorted(missing), flush=True)
            return


def leave_out(tree, codec):
    """A codec with its library and its entries in the list for apps."""
    prefix, entry = CODECS[codec]
    folder = tree / "apex/com.android.media.swcodec/lib64"
    libraries = list(folder.glob(f"{prefix}*.so"))
    entries = 0
    for path in tree.rglob("media_codecs*.xml"):
        text, count = re.subn(rf'[ \t]*<MediaCodec name="{entry}[^"]*"(?:(?!</MediaCodec>)[\s\S])*</MediaCodec>\n', "",
                              path.read_text())
        path.write_text(text)
        entries += count
    if not libraries or not entries:
        raise RuntimeError(f"The codec {codec} was not found")
    for library in libraries:
        # C2Store enumerates its own list before apps can choose a codec.
        library.with_suffix(".so.disabled").write_text(codec + "\n")
        library.unlink()


def start_image(source, root, tree, work, jobs):
    """Translate the classes that every app uses in advance, with the runtime that was just built."""
    config, out = work / "linkerconfig", work / "start"
    config.mkdir()
    out.mkdir()
    shutil.copyfile(axe.RUNTIME / "ld.config.txt", config / "ld.config.txt")
    (config / "apex.libraries.config.txt").touch()
    lines = set().union(*((source / file).read_text().splitlines() for file in PROFILES))
    (out / "profile.txt").write_text("".join(line + "\n" for line in sorted(lines)))
    (out / "boot.prof").touch()
    jars = boot_jars()

    def inside(program, *options):
        axe.run("bwrap", "--unshare-all", "--die-with-parent", "--ro-bind", tree / "system", "/system", "--ro-bind", tree / "apex", "/apex",
                "--ro-bind", root / "apex/com.android.art/bin", "/apex/com.android.art/bin", "--ro-bind", config, "/linkerconfig", "--bind", out, "/out",
                "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--dir", "/data", "--clearenv",
                "--setenv", "ANDROID_ROOT", "/system", "--setenv", "ANDROID_DATA", "/data", "--setenv", "ANDROID_ART_ROOT", "/apex/com.android.art",
                "--setenv", "ANDROID_I18N_ROOT", "/apex/com.android.i18n", "--setenv", "ANDROID_TZDATA_ROOT", "/apex/com.android.tzdata",
                "/apex/com.android.runtime/bin/linker64", program, *options, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)

    inside("/apex/com.android.art/bin/profman", "--create-profile-from=/out/profile.txt", *(f"--{key}={jar}" for jar in jars for key in ("apk", "dex-location")),
           "--reference-profile-file=/out/boot.prof", "--output-profile-type=boot")
    shutil.copyfile(out / "boot.prof", tree / "system/etc/boot-image.prof")
    (out / "image").mkdir()
    path = ":".join(jars)
    # anyOS has no userfaultfd, so the code has to fit the other memory management.
    inside("/apex/com.android.art/bin/dex2oat64", "--runtime-arg", "-Xgc:CC", "--runtime-arg", "-Xms64m", "--runtime-arg", "-Xmx64m",
           "--runtime-arg", f"-Xbootclasspath:{path}", "--runtime-arg", f"-Xbootclasspath-locations:{path}",
           *(f"--{key}={jar}" for jar in jars for key in ("dex-file", "dex-location")),
           "--oat-file=/out/image/boot.oat", "--oat-location=/system/framework/boot.oat", "--image=/out/image/boot.art",
           "--base=0x70000000", "--instruction-set=x86_64", "--instruction-set-features=default", "--instruction-set-variant=x86_64",
           "--android-root=/system", "--compiler-filter=speed-profile", "--profile-file=/system/etc/boot-image.prof", "--image-format=lz4",
           "--strip", "--abort-on-hard-verifier-error", "--generate-mini-debug-info", "--force-determinism",
           "--no-inline-from=core-oj.jar", f"-j{jobs}")
    framework = tree / "system/framework"
    for old in (framework / "x86_64", framework / "oat"):
        shutil.rmtree(old, ignore_errors=True)
    for old in framework.glob("boot*.vdex"):
        old.unlink()
    axe.copy(out / "image", framework / "x86_64")
    axe_start_image.check(framework / "x86_64")


def projects():
    """path -> (project, commit) of all sources."""
    def rows(name):
        return (line.split("\t") for line in (RECIPE / name).read_text().splitlines()[1:])

    known = {path: (project, commit) for path, project, commit, *_ in rows("projects.tsv")}
    for path, place, _, version, _ in rows("extras.tsv"):
        known[f"device/anyos/axe/{path}"] = (place, version)
    return known


def licenses(source, output, out):
    """The license texts of everything inside the files, and where the sources are."""
    found = android_licenses.parts(output)
    with (out / "android.txt").open("wb") as file:
        for names, data in android_licenses.texts(source, found):
            file.write(f"{'=' * 78}\n{chr(10).join(names)}\n{'-' * 78}\n".encode() + data + b"\n\n")
    known = projects()
    offer = android_licenses.to_offer(found, known)
    lines = [f"Android on anyOS is made from the free sources of Android, {RELEASE}. This list names every",
             "project and its commit at https://android.googlesource.com, or the address of the few parts from",
             "other places. How it is compiled and what is changed is in scripts/android of",
             "https://github.com/brianmayclone/anyos.", "",
             "These projects have parts under the GNU GPL or LGPL. Their complete sources, as they were",
             f"compiled, are offered at {prebuilt.ADDRESS}", f"in {sources_name()}.tar.xz:", ""]
    lines += [f"  {path}  ({', '.join(sorted(kinds))})" for path, kinds in offer.items()]
    lines += ["", "All projects:", ""] + [f"  {path}  {project}  {commit}" for path, (project, commit) in sorted(known.items())]
    (out / "android-sources.txt").write_text("\n".join(lines) + "\n")


def sources_name():
    return name().replace("android-", "android-sources-", 1)


def build(work, out, jobs=6):
    try:
        source, output = (Path(os.environ[f"ANYOS_ANDROID_{part}"]).resolve() for part in ("SOURCE", "OUTPUT"))
    except KeyError:
        raise SystemExit(f"The finished part {name()} is not offered yet. scripts/android/README.md says how to build Android.")
    print("AXE: collecting Android from its build", flush=True)
    root, tree = work / "root", out / "tree"
    collect(source, output, root)
    axe.assemble(root, tree)
    complete(output, tree)
    for codec in without():
        leave_out(tree, codec)
    identifiers = android_private.clean(tree, source, output)
    start_image(source, root, tree, work, jobs)
    axe.tidy(tree)
    (out / "licenses").mkdir()
    licenses(source, output, out / "licenses")
    android_private.check(out, identifiers)


def main():
    if len(sys.argv) != 2 or Path(sys.argv[1]).exists():
        sys.exit(__doc__)
    import tempfile
    os.umask(0o022)
    target = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="android-", dir=target.parent) as work:
        out = Path(work) / "out"
        out.mkdir()
        build(Path(work), out)
        out.rename(target)
    print(name())


if __name__ == "__main__":
    main()
