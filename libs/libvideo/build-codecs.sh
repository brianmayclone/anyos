#!/bin/sh
set -eu
for tool in awk make clang nasm; do
    command -v "$tool" >/dev/null || { echo "Missing FFmpeg build tool: $tool" >&2; exit 1; }
done
src=$1
cd "$2"
"$src/configure" --arch=x86_64 --target-os=none --enable-cross-compile \
 --cc=clang --enable-pic --disable-everything --disable-programs --disable-doc \
 --disable-autodetect --disable-network --disable-pthreads --disable-w32threads \
 --disable-os2threads --disable-debug --disable-avdevice --disable-avfilter \
 --enable-swresample --disable-iconv --disable-symver \
 --enable-decoder=mpeg1video,mpeg2video,h264,hevc,vp8,vp9,opus,aac \
 --enable-parser=mpegvideo,h264,hevc,vp8,vp9,opus,aac \
 --enable-demuxer=mpegps,mpegvideo,mov,h264,hevc,matroska \
 --extra-cflags='-DMALLOC_PREFIX=video_ -O3 -ffreestanding -fno-stack-protector -ffunction-sections -fdata-sections -mno-red-zone -fno-asynchronous-unwind-tables'
make -j "${JOBS:-8}" libavcodec/libavcodec.a libavformat/libavformat.a libavutil/libavutil.a libswscale/libswscale.a libswresample/libswresample.a
