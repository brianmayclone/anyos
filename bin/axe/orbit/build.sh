#!/bin/sh
# build.sh FOLDER: makes Orbit.apk. Needs clang and lld, no Android SDK.
set -eu
cd "$(dirname "$0")"
out=${1:?pass an absolute folder}
mkdir -p "$out"
compile() {
    clang --target=x86_64-linux-android34 -O2 -ffreestanding -fno-stack-protector -nostdlib \
        -fuse-ld=lld -fPIC -shared "$@"
}
# The names of the libraries that Android provides. Only the names matter.
needed=
for name in android nativewindow c; do
    echo | compile -Wl,-soname,lib$name.so -x c - -o "$out/lib$name.so"
    needed="$needed $out/lib$name.so"
done
compile -Wall -Wl,-soname,liborbit.so,--hash-style=sysv,--no-as-needed,--build-id=none,-s orbit.c -x none $needed -o "$out/liborbit.so"
python3 package.py "$out"
