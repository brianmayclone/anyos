#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
"${MINGW_CC:-x86_64-w64-mingw32-clang}" -Os -Wall -Wextra -Werror \
    -ffreestanding -fno-stack-protector -nostdlib -Wl,-e,mainCRTStartup \
    "$(dirname "$0")/windows_rtf64.c" -o "${1:-rtf64.exe}" -luser32 -lkernel32
