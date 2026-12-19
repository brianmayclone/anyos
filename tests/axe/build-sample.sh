#!/bin/sh
# Optional independent example. Sources and binaries stay in scratch.
set -eu
cd "$(dirname "$0")"
out=${1:?pass an absolute scratch directory}
./build.sh "$out" --aosp
fetch() {
    dest="$out/include/$2"
    curl -fsSL "https://android.googlesource.com/platform/$1/+/android-14.0.0_r1/$3?format=TEXT" -o "$dest.enc"
    base64 -d "$dest.enc" >"$dest"
}
fetch frameworks/native android/choreographer.h include/android/choreographer.h
fetch frameworks/native android/configuration.h include/android/configuration.h
fetch system/logging android/log.h liblog/include/android/log.h
fetch bionic android/set_abort_message.h libc/include/android/set_abort_message.h
fetch prebuilts/ndk android_native_app_glue.h current/sources/android/native_app_glue/android_native_app_glue.h
commit=abb0d8ef36a5ee1be5cebc67025678f42970c393
curl -fsSL "https://raw.githubusercontent.com/android/ndk-samples/$commit/native-activity/app/src/main/cpp/main.cpp" -o "$out/main.cpp"
echo "3dd6c4877b0922d4f3175a0569267efc564a1e8a98e8074cfc0cff1641d2f56b  $out/main.cpp" | sha256sum -c -
version=$(g++ -dumpversion)
set -- --target=x86_64-linux-android34 -include stddef.h -D_GNU_SOURCE \
    '-D__DEPRECATED_IN(x)=' '-D__REMOVED_IN(x)=' '-D__RENAME_IF_FILE_OFFSET64(x)=' \
    '-D__INTRODUCED_IN(x)=' -I"$out/include" -isystem /usr/include/x86_64-linux-gnu \
    -O2 -fno-stack-protector -fPIC
clang "$@" -c glue.c -o "$out/glue.o"
clang++ "$@" -isystem "/usr/include/c++/$version" -isystem "/usr/include/x86_64-linux-gnu/c++/$version" \
    -std=c++20 -include stdio.h -fno-exceptions -fno-rtti -nostdlib -fvisibility-inlines-hidden \
    -shared -fuse-ld=lld -Wl,-soname,libcolors.so,--hash-style=sysv,-Bsymbolic \
    -o "$out/libcolors.so" "$out/main.cpp" "$out/glue.o"
python3 package.py "$out" --colors
