#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-venus-wakeup.sh OUT32 OUT64
set -euo pipefail
source="$(dirname "$0")/windows_venus_wakeup.c"
headers=${VULKAN_INCLUDE:-/usr/include}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Only these headers, not the ones of the host's C library.
ln -s "$(realpath "$headers/vulkan")" "$work/vulkan"
ln -s "$(realpath "$headers/vk_video")" "$work/vk_video"
flags=(-Os -s -static -Wall -Wextra -Werror -Wno-cast-function-type -I"$work")
i686-w64-mingw32-gcc-posix "${flags[@]}" "$source" -o "$1"
x86_64-w64-mingw32-gcc-posix "${flags[@]}" "$source" -o "$2"
