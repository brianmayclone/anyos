#!/bin/sh
set -eu
src=$1
bridge=$2
libc=$bridge/../libc64
cd "$3"
mkdir -p libc
set -- "${4:-}"
if [ "$1" = av1 ]; then
    clang --target=x86_64-unknown-none-elf -fPIC -c "$libc/src/setjmp.S" -o aom-setjmp.o
    set -- --defsym=_setjmp=setjmp aom-setjmp.o ../aom/lib/libaom.a
else
    set --
fi
for f in "$libc"/src/*.c "$libc"/src/syscall.S "$bridge"/runtime.c; do
    clang --target=x86_64-unknown-none-elf -fPIC -ffunction-sections -fdata-sections -O2 \
        -ffreestanding -fno-stack-protector -fno-builtin -mno-red-zone -nostdinc \
        -I "$libc/include" -c "$f" -o "libc/$(basename "$f").o"
done
clang -O3 -fPIC -mno-red-zone -fno-stack-protector -ffreestanding -I. -I"$src" \
    -c "$bridge/ffmpeg.c" -o decoder.o
ld.lld -shared -T "$bridge/provider.ld" -Bsymbolic --gc-sections --hash-style=sysv --no-undefined \
    -z max-page-size=4096 -z noseparate-code -z norelro --strip-all \
    --version-script="$bridge/provider.map" --defsym=__isoc99_sscanf=sscanf \
    decoder.o libc/*.o libavformat/libavformat.a libavcodec/libavcodec.a \
    libswscale/libswscale.a libswresample/libswresample.a libavutil/libavutil.a "$@" -o ffmpeg.so
