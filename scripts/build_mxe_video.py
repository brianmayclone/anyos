#!/usr/bin/env python3
"""Build the decoders and encoders for films of macOS programs from FFmpeg, OpenH264 and system/mxe/video.

build_mxe_video.py OUTPUT
OUTPUT receives libvideo.a for mxe-host and the licences. Only code under the LGPL is configured.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import shlex
import tempfile

from build_a64 import musl_flags
from build_axe_tree import keep, run
from build_mxe_mesa import CLANG
import hashlib

ROOT = Path(__file__).resolve().parents[1]
ARCHIVE = ROOT / "third_party/ffmpeg/ffmpeg-8.1.4.tar.xz"
OPENH264 = ROOT / "third_party/openh264/openh264-2.6.0-encoder.tar.xz"
SOURCE = ROOT / "system/mxe/video"
DECODERS = "h264,hevc,prores,mjpeg,mpeg2video,mpeg4"
ENCODERS = "prores_ks,libopenh264"
# Nothing is linked while configure looks around, so it finds functions of other systems too.
ABSENT = ("GETHRTIME", "SECITEMIMPORT", "ARC4RANDOM_BUF", "GETENV_S", "SYSCTL", "SYSCTLBYNAME", "MACH_ABSOLUTE_TIME")


def replace(file, old, new):
    text = file.read_text()
    if text.count(old) != 1:
        raise RuntimeError(f"{file.name} is not the expected one")
    file.write_text(text.replace(old, new))


def in_order_of_packets(source):
    """With the flag for a low delay each picture comes out with its packet; macOS programs sort them by their times."""
    replace(source / "libavcodec/h264_slice.c", "    cur->mmco_reset = h->mmco_reset;\n    h->mmco_reset = 0;\n",
            "    cur->mmco_reset = h->mmco_reset;\n    h->mmco_reset = 0;\n"
            "    if (h->avctx->flags & AV_CODEC_FLAG_LOW_DELAY) {\n        h->next_output_pic = cur;\n        return 0;\n    }\n")
    replace(source / "libavcodec/hevc/refs.c", "                          unsigned max_output, unsigned max_dpb, int discard)\n{\n",
            "                          unsigned max_output, unsigned max_dpb, int discard)\n{\n"
            "    if (s->avctx->flags & AV_CODEC_FLAG_LOW_DELAY)\n        max_output = 0;\n")


def openh264(work, out, c, cxx, jobs):
    """The encoder for H.264 as libopenh264.a, and its headers."""
    run("tar", "xf", OPENH264, "-C", work)
    source = work / OPENH264.name.removesuffix("-encoder.tar.xz")
    codec = source / "codec"
    parts = [f for f in codec.rglob("*.cpp") if not {"arm", "arm64", "mips", "loongarch"} & set(f.parts) and f.name != "DllEntry.cpp"]
    asm = sorted((codec / "common/x86").glob("*.asm")) + sorted((codec / "encoder/core/x86").glob("*.asm")) + sorted((codec / "processing/src/x86").glob("*.asm"))
    folders = ["api/wels", "common/inc", "encoder/core/inc", "encoder/plus/inc", "processing/interface",
               *(f"processing/src/{n}" for n in ("common", "adaptivequantization", "downsample", "scrolldetection", "vaacalc"))]
    places = [x for f in folders for x in ("-I", codec / f)]

    def one(item):
        number, file = item
        target = work / f"openh264-{number}.o"
        if file.suffix == ".asm":
            run("nasm", "-f", "elf64", "-DUNIX64", "-DHAVE_AVX2", f"-I{codec / 'common/x86'}/", "-o", target, file)
        else:
            run(CLANG, *cxx, *c, "-std=c++17", "-O3", "-fPIC", "-w", "-fvisibility=hidden", "-DNDEBUG", "-DX86_ASM", "-DHAVE_AVX2", *places, "-c", file, "-o", target)
        return target

    with ThreadPoolExecutor(jobs) as pool:
        objects = list(pool.map(one, enumerate([*sorted(parts), *asm])))
    run("ar", "rcsD", out / "libopenh264.a", *objects)
    headers = out / "include/wels"
    headers.mkdir(parents=True)
    for header in (codec / "api/wels").glob("*.h"):
        (headers / header.name).write_bytes(header.read_bytes())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with tempfile.TemporaryDirectory() as folder:
        c, cxx, _ = musl_flags(cache, Path(folder))

        def build(work, out):
            run("tar", "xf", ARCHIVE, "-C", work)
            source, made = work / ARCHIVE.name.removesuffix(".tar.xz"), work / "made"
            in_order_of_packets(source)
            openh264(work, out, c, cxx, args.jobs)
            replace(source / "configure", 'require_pkg_config libopenh264 "openh264 >= 1.3.0" wels/codec_api.h WelsGetCodecVersion', "enable libopenh264")
            made.mkdir()
            run(source / "configure", "--arch=x86_64", "--target-os=linux", "--enable-cross-compile", f"--cc={CLANG} {shlex.join(map(str, c))}",
                "--ld=true", f"--host-cc={CLANG}", "--enable-pic", "--disable-everything", "--disable-programs", "--disable-doc",
                "--disable-autodetect", "--disable-network", "--enable-pthreads", "--disable-debug", "--disable-avdevice", "--disable-avfilter",
                "--disable-avformat", "--disable-swresample", "--disable-iconv", "--disable-symver", f"--enable-decoder={DECODERS}", f"--enable-encoder={ENCODERS}", "--enable-libopenh264",
                f"--extra-cflags=-O2 -Wno-everything -isystem {out / 'include'}", cwd=made)
            config = made / "config.h"
            text = config.read_text()
            for name in ABSENT:
                text = text.replace(f"#define HAVE_{name} 1\n", f"#define HAVE_{name} 0\n")
            config.write_text(text)
            parts = [f"lib{n}/lib{n}.a" for n in ("avcodec", "swscale", "avutil")]
            run("make", "-s", "-j", str(args.jobs), *parts, cwd=made)
            for name in parts:
                (made / name).rename(out / Path(name).name)
            for name in ("avcodec", "swscale", "avutil"):
                (out / f"include/lib{name}").mkdir(parents=True)
                for place in (source, made):
                    for header in (place / f"lib{name}").glob("*.h"):
                        (out / f"include/lib{name}" / header.name).write_bytes(header.read_bytes())

        key = hashlib.sha256(ARCHIVE.read_bytes() + OPENH264.read_bytes() + Path(__file__).read_bytes()).hexdigest()[:24]
        ffmpeg = keep(cache, f"ffmpeg-musl-{key}", build)
        objects = []
        for source in sorted(SOURCE.glob("*.c")):
            objects.append(Path(folder) / f"{source.stem}.o")
            run(CLANG, *c, "-std=c11", "-O2", "-fPIC", "-Wall", "-isystem", ffmpeg / "include", "-c", source, "-o", objects[-1])
        library = Path(folder) / "libvideo.a"
        script = [f"CREATE {library}", *(f"ADDMOD {o}" for o in objects), *(f"ADDLIB {ffmpeg / f'lib{n}.a'}" for n in ("avcodec", "swscale", "avutil", "openh264")), "SAVE", "END"]
        run("ar", "-M", input="\n".join(script) + "\n", text=True)
        (args.output / "libvideo.a").write_bytes(library.read_bytes())
    for name, file in (("ffmpeg", ARCHIVE.parent / "COPYING.LGPLv2.1"), ("openh264", OPENH264.parent / "LICENSE")):
        folder = args.output / "licenses" / name
        folder.mkdir(parents=True, exist_ok=True)
        (folder / file.name).write_bytes(file.read_bytes())


if __name__ == "__main__":
    main()
