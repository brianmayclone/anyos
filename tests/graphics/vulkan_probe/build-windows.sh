#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-windows.sh VULKAN_PROBE_DIR OUTPUT.exe: the Vulkan test for Windows, 64 bits.
# The directory is that of build.sh, for its shaders and headers. MINGW_CC: compiler
# with its options, by default x86_64-w64-mingw32-gcc-posix.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
read -ra cc <<<"${MINGW_CC:-x86_64-w64-mingw32-gcc-posix}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
flags=(-O2 -w -I "$1/mesa/include" -I "$1/shaders")
"${cc[@]}" "${flags[@]}" -Dmain=probe -c "$here/probe.c" -o "$work/probe.o"
"${cc[@]}" "${flags[@]}" "$here/windows.c" "$work/probe.o" -static -lwinpthread -o "$2"
