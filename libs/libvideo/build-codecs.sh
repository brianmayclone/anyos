#!/bin/sh
set -eu
for tool in awk make clang nasm; do
    command -v "$tool" >/dev/null || { echo "Missing FFmpeg build tool: $tool" >&2; exit 1; }
done
src=$1
cd "$2"
av1=
if [ "${3:-}" = av1 ]; then
    export PKG_CONFIG_LIBDIR="$PWD/../aom/lib/pkgconfig" PKG_CONFIG_PATH=
    av1="--enable-libaom --enable-decoder=libaom_av1 --enable-parser=av1"
fi
"$src/configure" --arch=x86_64 --target-os=none --enable-cross-compile \
 --cc=clang --enable-pic --disable-everything --disable-programs --disable-doc \
 --disable-autodetect --disable-network --disable-pthreads --disable-w32threads \
 --disable-os2threads --disable-debug --disable-avdevice --disable-avfilter \
 $av1 --enable-swresample --disable-iconv --disable-symver \
 --enable-decoder=mpeg1video,mpeg2video,h264,hevc,vp8,vp9,opus,aac,mp3float,flac,vorbis,pcm_u8,pcm_s16le,pcm_s24le,pcm_s32le,pcm_f32le \
 --enable-parser=mpegvideo,h264,hevc,vp8,vp9,opus,aac,mpegaudio,flac,vorbis \
 --enable-demuxer=mpegps,mpegvideo,mov,h264,hevc,matroska,mp3,wav,flac,ogg,aac \
 --extra-cflags='-DMALLOC_PREFIX=video_ -O3 -ffreestanding -fno-stack-protector -ffunction-sections -fdata-sections -mno-red-zone -fno-asynchronous-unwind-tables'
if [ "${3:-}" = av1 ]; then
    # configure probes the host libc. The guest has neither affinity nor
    # CPU count APIs. Let av_cpu_count use its portable single-core default.
    sed -i -e 's/^#define HAVE_SCHED_GETAFFINITY 1$/#define HAVE_SCHED_GETAFFINITY 0/' \
           -e 's/^#define HAVE_SYSCONF 1$/#define HAVE_SYSCONF 0/' config.h
fi
make -j "${JOBS:-8}" libavcodec/libavcodec.a libavformat/libavformat.a libavutil/libavutil.a libswscale/libswscale.a libswresample/libswresample.a
