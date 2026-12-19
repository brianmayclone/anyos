#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:?pass an absolute scratch directory}
mkdir -p "$out/include/android"
fetch() {
    dest="$out/include/$2"
    [ -s "$dest" ] && return
    curl -fsSL "https://android.googlesource.com/platform/$1/+/android-14.0.0_r1/$3?format=TEXT" -o "$dest.enc"
    base64 -d "$dest.enc" >"$dest.tmp"
    mv "$dest.tmp" "$dest"
}
if [ "${2:-}" = "--aosp" ]; then
for h in native_activity input looper keycodes asset_manager; do
    fetch frameworks/native android/$h.h include/android/$h.h
done
for h in native_window hardware_buffer data_space; do
    fetch frameworks/native android/$h.h libs/nativewindow/include/android/$h.h
done
fetch frameworks/native android/rect.h libs/arect/include/android/rect.h
fetch libnativehelper jni.h include_jni/jni.h
headers="-I$out/include"
else
headers=-DAXE_OFFLINE
fi
# AOSP API or local ABI declarations, with host integer definitions only.
compile() {
    clang --target=x86_64-linux-android34 -D_GNU_SOURCE '-D__RENAME_IF_FILE_OFFSET64(x)=' \
        -isystem /usr/include/x86_64-linux-gnu "$headers" -O2 -ffreestanding \
        -fno-stack-protector -nostdlib -fuse-ld=lld "$@"
}
compile -fPIE -static-pie -Wl,-e,_start activity.c orbit.c -o "$out/orbit"
compile -fPIE -static-pie -Wl,-e,_start -DAXE_DYNAMIC activity.c -o "$out/activity"
compile -fPIC -shared -Wl,-soname,liborbit.so,--hash-style=sysv orbit.c -o "$out/liborbit.so"
python3 package.py "$out"
