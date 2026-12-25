#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-metafile.sh [OUT], CC selects a 64-bit MinGW compiler
set -euo pipefail
"${CC:-x86_64-w64-mingw32-gcc}" -O2 -Wall -Wextra -Werror "$(dirname "$0")/windows_metafile.c" -o "${1:-metafile64.exe}" -lgdi32
