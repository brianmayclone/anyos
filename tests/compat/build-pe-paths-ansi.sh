#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the probe for ANSI path functions: build-pe-paths-ansi.sh PE32+.exe PE32.exe
# Needs MinGW-w64 for both widths.
set -euo pipefail
source=$(dirname "$0")/windows_paths_ansi.c
x86_64-w64-mingw32-gcc-posix -O2 -Wall -Wextra -Werror -static "$source" -o "$1" -lshlwapi
i686-w64-mingw32-gcc-posix -O2 -Wall -Wextra -Werror -static "$source" -o "$2" -lshlwapi
