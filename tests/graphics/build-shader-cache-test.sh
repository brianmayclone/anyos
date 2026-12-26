#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-shader-cache-test.sh WORK OUT : WORK is the finished folder of
# scripts/wxe-mesa/build-d3d11.sh, which has the sources and helpers of Mesa.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mesa=${MESA:-$1/mesa}
x86_64-w64-mingw32-gcc-posix -O2 -std=c11 -Wall -Wextra -Wno-unused-parameter -DENABLE_SHADER_CACHE -DUSE_GCC_ATOMIC_BUILTINS \
    -DHAVE_STRUCT_TIMESPEC -DHAVE___BUILTIN_CLZ -I"$mesa/include" -I"$mesa/src" -I"$mesa/src/util" \
    "$here/windows_shader_cache.c" "$here/../../scripts/wxe-mesa/disk_cache_windows.c" \
    -Wl,--start-group $(find "$1/lavapipe/src/util" "$1/lavapipe/src/c11" -name '*.a') -Wl,--end-group \
    -static -lole32 -lversion -lsynchronization -lntdll -o "$2"
