#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-android.sh VULKAN_PROBE_DIR NDK FOLDER: makes FOLDER/Orbit.apk from android.c, for
# tests/compat/windows_graphics_service.py --android. The first directory is that of
# build.sh, for its shaders.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
shaders=${1:?folder of build.sh}/shaders
ndk=${2:?folder of the Android NDK}
out=$(realpath -m "${3:?folder for the result}")
mkdir -p "$out"
"$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/clang" --target=x86_64-linux-android34 -O2 -fPIC -shared -Wall \
    -I "$shaders" -Wl,-soname,liborbit.so -s "$here/android.c" "$here/android_gles.c" -o "$out/liborbit.so" -landroid -llog -lvulkan -lEGL -lGLESv2
python3 "$here/../../../bin/axe/orbit/package.py" "$out"
