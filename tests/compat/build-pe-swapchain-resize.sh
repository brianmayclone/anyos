#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-swapchain-resize.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_swapchain_resize.c
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$1" -ld3d11 -ldxgi -ldxguid -luser32 -lgdi32
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$2" -ld3d11 -ldxgi -ldxguid -luser32 -lgdi32
