#!/usr/bin/env python3
"""Find out which files of FFmpeg the codec for AAC needs, and write their build files.

ffmpeg.py KIT WORK    KIT is the finished part android-kit (see prebuilt.py), WORK an empty folder

The result is device/ffmpeg: files.txt, Android.bp and the headers that FFmpeg's `configure` makes,
without the thousands of lines about parts that are not there. The Android build itself runs neither
`configure` nor `make`. Run this again after a change of the version of FFmpeg.
"""
from pathlib import Path
import os
import re
import shutil
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(__file__).resolve().parent / "device/ffmpeg"
ARCHIVE = ROOT / "third_party/ffmpeg/ffmpeg-8.1.4.tar.xz"
OPTIONS = ["--target-os=android", "--arch=x86_64", "--enable-cross-compile", "--enable-pic", "--disable-everything",
           "--enable-decoder=aac", "--enable-encoder=aac",
           "--disable-autodetect", "--disable-programs", "--disable-doc", "--disable-network",
           "--disable-avformat", "--disable-avdevice", "--disable-avfilter", "--disable-swscale", "--disable-swresample",
           "--disable-asm", "--disable-debug", "--disable-iconv", "--disable-symver", "--disable-error-resilience"]
# What Decoder.cpp and Encoder.cpp call
CALLS = ["avcodec_find_decoder", "avcodec_alloc_context3", "avcodec_free_context", "avcodec_open2", "avcodec_flush_buffers",
         "avcodec_send_packet", "avcodec_receive_frame", "av_packet_alloc", "av_packet_free", "av_frame_alloc",
         "av_frame_free", "av_frame_unref", "av_mallocz", "av_channel_layout_channel_from_index",
         "avcodec_find_encoder", "avcodec_send_frame", "avcodec_receive_packet", "av_packet_unref"]
HEADERS = ["libavcodec/avcodec", "libavutil/channel_layout", "libavutil/mem"]


def run(*command, **more):
    return subprocess.run([str(part) for part in command], check=True, text=True, **more)


def main(kit, work):
    work.mkdir(parents=True)
    with tarfile.open(ARCHIVE) as archive:
        archive.extractall(work, filter="data")
    source, build = next(work.iterdir()), work / "build"
    build.mkdir()
    cc = f"{kit}/bin/clang --target=x86_64-linux-android34 --sysroot={kit}/sysroot"
    run(source / "configure", *OPTIONS, f"--cc={cc}", f"--ar={kit}/bin/llvm-ar", "--nm=nm",
        f"--ranlib={kit}/bin/llvm-ranlib", "--strip=true", cwd=build, stdout=subprocess.DEVNULL)
    run("make", f"-j{os.getenv('JOBS', '4')}", "libavcodec/libavcodec.a", "libavutil/libavutil.a", cwd=build,
        stdout=subprocess.DEVNULL)
    # The linker says which parts of the libraries it takes.
    said = run(*cc.split(), "-shared", "-o", work / "probe.so", *(f"-Wl,-u,{name}" for name in CALLS), "-Wl,--trace",
               "-Wl,--no-undefined", build / "libavcodec/libavcodec.a", build / "libavutil/libavutil.a", "-lm",
               capture_output=True).stdout
    objects = sorted(f"{library}/{found}" for library in ("libavcodec", "libavutil")
                     for found in re.findall(rf"{library}\.a\(([^)]+)\.o\)", said))
    sources, files, made = [], set(), set()

    def take(rule):
        """Sort the files that a rule of `make` names."""
        for file in rule.replace("\\\n", " ").split(":", 1)[1].split():
            path = (build / file).resolve()
            if path.is_relative_to(source.resolve()):
                files.add(str(path.relative_to(source.resolve())))
            elif path.is_relative_to(build.resolve()):
                made.add(str(path.relative_to(build.resolve())))

    # Programs outside of FFmpeg include some headers more
    take(run(*cc.split(), "-M", "-I.", f"-I{source}", "-xc", "-", cwd=build, capture_output=True,
             input="".join(f"#include <{name}.h>\n" for name in HEADERS)).stdout)
    for name in objects:
        # The library knows only the last part of the name
        library, short = name.split("/")
        found = [p for folder in (library, "compat") for p in (build / folder).rglob(f"{short}.d")
                 if (source / p.relative_to(build)).with_suffix(".c").exists()]
        if len(found) != 1:
            raise SystemExit(f"{name}: {len(found)} source files")
        found, = found
        sources.append(str(found.relative_to(build).with_suffix(".c")))
        take(found.read_text())
    flags = re.search(r"^CPPFLAGS=(.*)$", (build / "ffbuild/config.mak").read_text(), re.M)[1].split()
    flags = ["-DHAVE_AV_CONFIG_H", *(flag for flag in flags if flag.startswith("-D")), "-O3", "-fno-math-errno", "-fno-signed-zeros", "-Wno-everything"]
    text = "\n".join((source / file).read_text(errors="replace") for file in files)
    names = set(re.findall(r"\b[A-Z][A-Z0-9_]+\b", text))
    if TARGET.exists():
        shutil.rmtree(TARGET)
    for file in sorted(made):
        lines = (build / file).read_text().splitlines()
        if Path(file).name in ("config.h", "config_components.h"):
            lines = [line for line in lines if not (d := re.match(r"#define (\w+)", line)) or d[1] in names or "_H" in d[1]]
            lines = ['#define FFMPEG_CONFIGURATION "only AAC"' if "FFMPEG_CONFIGURATION" in line else line
                     for line in lines if "CC_IDENT" not in line]
        if Path(file).name == "codec_list.c":
            # Each library knows only its half, so that one of them can be left out.
            lines = [f"#ifdef AXE_{m[1].upper()}\n{line}\n#endif" if (m := re.search("&ff_aac_(decoder|encoder)", line))
                     else line for line in lines]
        place = TARGET / "made" / file
        place.parent.mkdir(parents=True, exist_ok=True)
        place.write_text("\n".join(lines) + "\n")
    files |= {"COPYING.LGPLv2.1", "LICENSE.md", "CREDITS"}
    (TARGET / "files.txt").write_text("\n".join(sorted(files)) + "\n")
    listed = "\n".join(f'        "{name}",' for name in sources)
    options = "\n".join(f'        "{flag}",' for flag in flags)
    (TARGET / "Android.bp").write_text(f'''// Written by scripts/android/ffmpeg.py. AAC by FFmpeg 8.1.4 (https://ffmpeg.org), LGPL 2.1 or later.
package {{
    default_applicable_licenses: ["axe-ffmpeg-license"],
}}

license {{
    name: "axe-ffmpeg-license",
    license_kinds: ["SPDX-license-identifier-LGPL-2.1"],
    license_text: ["COPYING.LGPLv2.1"],
}}

cc_defaults {{
    name: "axe-ffmpeg-aac",
    srcs: [
{listed}
    ],
    local_include_dirs: ["made"],
    export_include_dirs: [
        ".",
        "made",
    ],
    cflags: [
{options}
    ],
    c_std: "c17",
    min_sdk_version: "29",
    visibility: ["//device/anyos/axe:__subpackages__"],
    apex_available: [
        "//apex_available:platform",
        "com.android.media.swcodec",
    ],
}}

cc_library_static {{
    name: "libaxe_ffmpeg_aac_decoder",
    defaults: ["axe-ffmpeg-aac"],
    cflags: ["-DAXE_DECODER"],
}}

cc_library_static {{
    name: "libaxe_ffmpeg_aac_encoder",
    defaults: ["axe-ffmpeg-aac"],
    cflags: ["-DAXE_ENCODER"],
}}
''')
    print(len(sources), "sources,", len(files), "files")


if __name__ == "__main__":
    if len(sys.argv) != 3 or Path(sys.argv[2]).exists():
        sys.exit(__doc__)
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
