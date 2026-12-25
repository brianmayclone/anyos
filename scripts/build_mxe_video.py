#!/usr/bin/env python3
"""Build the decoders for films of macOS programs from FFmpeg and system/mxe/video.

build_mxe_video.py OUTPUT
OUTPUT receives libvideo.a for mxe-host and the licence. Only code under the LGPL is configured.
"""
import argparse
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
SOURCE = ROOT / "system/mxe/video"
DECODERS = "h264,hevc,prores,mjpeg,mpeg2video,mpeg4"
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with tempfile.TemporaryDirectory() as folder:
        c, _, _ = musl_flags(cache, Path(folder))

        def build(work, out):
            run("tar", "xf", ARCHIVE, "-C", work)
            source, made = work / ARCHIVE.name.removesuffix(".tar.xz"), work / "made"
            in_order_of_packets(source)
            made.mkdir()
            run(source / "configure", "--arch=x86_64", "--target-os=linux", "--enable-cross-compile", f"--cc={CLANG} {shlex.join(map(str, c))}",
                "--ld=true", f"--host-cc={CLANG}", "--enable-pic", "--disable-everything", "--disable-programs", "--disable-doc",
                "--disable-autodetect", "--disable-network", "--enable-pthreads", "--disable-debug", "--disable-avdevice", "--disable-avfilter",
                "--disable-avformat", "--disable-swresample", "--disable-iconv", "--disable-symver", f"--enable-decoder={DECODERS}",
                "--extra-cflags=-O2 -Wno-everything", cwd=made)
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

        key = hashlib.sha256(ARCHIVE.read_bytes() + Path(__file__).read_bytes()).hexdigest()[:24]
        ffmpeg = keep(cache, f"ffmpeg-musl-{key}", build)
        objects = []
        for source in sorted(SOURCE.glob("*.c")):
            objects.append(Path(folder) / f"{source.stem}.o")
            run(CLANG, *c, "-std=c11", "-O2", "-fPIC", "-Wall", "-isystem", ffmpeg / "include", "-c", source, "-o", objects[-1])
        library = Path(folder) / "libvideo.a"
        script = [f"CREATE {library}", *(f"ADDMOD {o}" for o in objects), *(f"ADDLIB {ffmpeg / f'lib{n}.a'}" for n in ("avcodec", "swscale", "avutil")), "SAVE", "END"]
        run("ar", "-M", input="\n".join(script) + "\n", text=True)
        (args.output / "libvideo.a").write_bytes(library.read_bytes())
    licenses = args.output / "licenses/ffmpeg"
    licenses.mkdir(parents=True, exist_ok=True)
    (licenses / "COPYING.LGPLv2.1").write_bytes((ARCHIVE.parent / "COPYING.LGPLv2.1").read_bytes())


if __name__ == "__main__":
    main()
