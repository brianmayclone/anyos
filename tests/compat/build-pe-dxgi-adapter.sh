#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-dxgi-adapter.sh OUT64
set -euo pipefail
source=$(dirname "$0")/windows_dxgi_adapter.c
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra "$source" -o "$1" -ldxgi
