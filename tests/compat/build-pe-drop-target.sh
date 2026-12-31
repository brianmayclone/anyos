#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-drop-target.sh WM_DROPFILES.exe OLE.exe
set -euo pipefail
cc=${MINGW_CC:-x86_64-w64-mingw32-gcc-posix}
src=$(dirname "$0")/windows_drop_target.c
args=(-O2 -Wall -Wextra -Werror -mwindows "$src" -lshell32 -luser32)
"$cc" "${args[@]}" -o "$1"
"$cc" "${args[@]}" -DTEST_OLE -lole32 -luuid -o "$2"
