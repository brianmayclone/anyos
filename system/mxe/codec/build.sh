#!/bin/sh
# build.sh FFMPEG-SOURCE FOLDER x86_64|arm64: the parts of FFmpeg that macOS
# programs use through AudioToolbox, as archives for libmxe_codec.dylib. Only
# code under the LGPL is configured.
set -eu
src=$(cd "$1" && pwd) out=$2 arch=$3 here=$(cd "$(dirname "$0")" && pwd)
clang=${MXE_CLANG:-clang}
mkdir -p "$out"
cd "$out"
case $arch in
arm64) target=arm64-apple-macos11 family=aarch64 ;;
*) target=x86_64-apple-macos11 family=x86_64 ;;
esac
"$src/configure" --arch=$family --target-os=darwin --enable-cross-compile \
 --cc="$clang -target $target -nostdlibinc -isystem $here/../include" --ld=true --ar=llvm-ar --nm=llvm-nm --ranlib=llvm-ranlib --strip=true --host-cc="$clang" \
 --enable-pic --disable-everything --disable-programs --disable-doc --disable-autodetect --disable-network \
 --enable-pthreads --disable-debug --disable-avdevice --disable-avfilter --disable-avformat --disable-swscale --disable-swresample \
 --disable-asm --disable-iconv --disable-symver \
 --enable-encoder=aac --enable-decoder=aac \
 --extra-cflags='-O2 -fno-stack-check -Wno-everything' > configure.log
# Nothing is linked while it looks around, so it finds functions that are not
# there. Those of other systems are taken out again.
for name in GETHRTIME SECITEMIMPORT CLOCK_GETTIME SCHED_GETAFFINITY ARC4RANDOM_BUF GETENV_S; do
    sed -i "s/^#define HAVE_$name 1\$/#define HAVE_$name 0/" config.h
done
make -j "${JOBS:-8}" libavcodec/libavcodec.a libavutil/libavutil.a > make.log 2>&1 || { tail -30 make.log >&2; exit 1; }
