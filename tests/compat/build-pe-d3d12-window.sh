#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-d3d12-window.sh OUT64
set -euo pipefail
source=$(dirname "$0")/windows_d3d12_window.c
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra "$source" -o "$1" -luser32 -lgdi32
