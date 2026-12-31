#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-folder-attributes.sh OUT64 OUT32
set -euo pipefail
source=$(dirname "$0")/windows_folder_attributes.c
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra "$source" -o "$1"
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra "$source" -o "$2"
